//! Ảnh xem trước của cửa sổ: KWin đưa hình của một cửa sổ thành một luồng PipeWire
//! (`zkde_screencast_unstable_v1.stream_window`); luồng phụ ở đây đọc luồng đó, thu nhỏ thành ảnh
//! preview và gửi về vòng lặp chính. Không cần thư viện KDE: chỉ protocol Wayland và libpipewire.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::spa;
use pw::spa::param::video::VideoFormat;

/// Cạnh dài nhất của ảnh preview (điểm ảnh thật).
pub const MAX_SIDE: u32 = 480;
/// Không thu nhỏ khung hình mới hơn mức này (cửa sổ đang phát video thì đỡ tốn CPU).
const MIN_INTERVAL: Duration = Duration::from_millis(250);

pub struct Frame {
    pub key: u64,
    pub image: egui::ColorImage,
}

enum Cmd {
    Attach { key: u64, node: u32 },
    Detach { key: u64 },
}

/// Luồng phụ chạy vòng lặp PipeWire.
pub struct Capture {
    tx: pw::channel::Sender<Cmd>,
    pub rx: Receiver<Frame>,
}

struct StreamData {
    key: u64,
    format: spa::param::video::VideoInfoRaw,
    last: Option<Instant>,
    tx: mpsc::Sender<Frame>,
    wake: Box<dyn Fn() + Send>,
}

impl Capture {
    /// `wake`: gọi sau mỗi ảnh mới (đánh thức vòng lặp chính).
    pub fn start(wake: impl Fn() + Send + Sync + Clone + 'static) -> Option<Capture> {
        let (tx, crx) = pw::channel::channel::<Cmd>();
        let (ftx, rx) = mpsc::channel();
        let (ok_tx, ok_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("wdock-pipewire".into())
            .spawn(move || {
                pw::init();
                let setup = || -> Result<_, pw::Error> {
                    let ml = pw::main_loop::MainLoopRc::new(None)?;
                    let ctx = pw::context::ContextRc::new(&ml, None)?;
                    let core = ctx.connect_rc(None)?;
                    Ok((ml, ctx, core))
                };
                let (ml, _ctx, core) = match setup() {
                    Ok(v) => {
                        let _ = ok_tx.send(true);
                        v
                    }
                    Err(e) => {
                        eprintln!("wdock: PipeWire: {e}; không có ảnh xem trước");
                        let _ = ok_tx.send(false);
                        return;
                    }
                };
                type Entry = (pw::stream::StreamRc, pw::stream::StreamListener<StreamData>);
                let streams: Rc<RefCell<HashMap<u64, Entry>>> = Rc::default();
                let _recv = crx.attach(ml.loop_(), move |cmd| match cmd {
                    Cmd::Attach { key, node } => {
                        if let Some((s, _)) = streams.borrow_mut().remove(&key) {
                            let _ = s.disconnect();
                        }
                        match open(&core, key, node, ftx.clone(), Box::new(wake.clone())) {
                            Ok(e) => {
                                streams.borrow_mut().insert(key, e);
                            }
                            Err(e) => eprintln!("wdock: PipeWire node {node}: {e}"),
                        }
                    }
                    Cmd::Detach { key } => {
                        if let Some((s, _)) = streams.borrow_mut().remove(&key) {
                            let _ = s.disconnect();
                        }
                    }
                });
                ml.run();
            })
            .ok()?;
        ok_rx.recv().ok().filter(|ok| *ok)?;
        Some(Capture { tx, rx })
    }

    pub fn attach(&self, key: u64, node: u32) {
        let _ = self.tx.send(Cmd::Attach { key, node });
    }

    pub fn detach(&self, key: u64) {
        let _ = self.tx.send(Cmd::Detach { key });
    }
}

fn open(
    core: &pw::core::CoreRc,
    key: u64,
    node: u32,
    tx: mpsc::Sender<Frame>,
    wake: Box<dyn Fn() + Send>,
) -> Result<(pw::stream::StreamRc, pw::stream::StreamListener<StreamData>), pw::Error> {
    let stream = pw::stream::StreamRc::new(
        core.clone(),
        "wdock-preview",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )?;
    let data = StreamData { key, format: Default::default(), last: None, tx, wake };
    let listener = stream
        .add_local_listener_with_user_data(data)
        .param_changed(|_, d, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let _ = d.format.parse(param);
        })
        .process(|stream, d| {
            // lấy khung hình mới nhất, bỏ các khung cũ hơn
            let mut buf = None;
            while let Some(b) = stream.dequeue_buffer() {
                buf = Some(b);
            }
            let Some(mut buffer) = buf else { return };
            if d.last.is_some_and(|t| t.elapsed() < MIN_INTERVAL) {
                return;
            }
            let size = d.format.size();
            let fmt = d.format.format();
            let datas = buffer.datas_mut();
            let Some(data) = datas.first_mut() else { return };
            let stride = data.chunk().stride().unsigned_abs() as usize;
            let offset = data.chunk().offset() as usize;
            let Some(bytes) = data.data() else { return };
            if size.width == 0 || size.height == 0 || stride < size.width as usize * 4 || bytes.len() < offset + stride * size.height as usize {
                return;
            }
            let Some(image) = shrink(&bytes[offset..], size.width, size.height, stride, fmt) else { return };
            d.last = Some(Instant::now());
            if d.tx.send(Frame { key: d.key, image }).is_ok() {
                (d.wake)();
            }
        })
        .register()?;

    let obj = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(spa::param::format::FormatProperties::MediaType, Id, spa::param::format::MediaType::Video),
        spa::pod::property!(spa::param::format::FormatProperties::MediaSubtype, Id, spa::param::format::MediaSubtype::Raw),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBx,
            VideoFormat::RGBA,
            VideoFormat::xRGB,
            VideoFormat::ARGB,
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            spa::utils::Rectangle { width: 640, height: 400 },
            spa::utils::Rectangle { width: 1, height: 1 },
            spa::utils::Rectangle { width: 8192, height: 8192 }
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            spa::utils::Fraction { num: 10, denom: 1 },
            spa::utils::Fraction { num: 0, denom: 1 },
            spa::utils::Fraction { num: 240, denom: 1 }
        ),
    );
    let values: Vec<u8> = spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &spa::pod::Value::Object(obj))
        .map_err(|_| pw::Error::CreationFailed)?
        .0
        .into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&values).ok_or(pw::Error::CreationFailed)?];
    stream.connect(
        spa::utils::Direction::Input,
        Some(node),
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut params,
    )?;
    Ok((stream, listener))
}

/// Thu nhỏ một khung hình 4 byte / điểm thành ảnh RGBA có cạnh dài nhất ≤ [`MAX_SIDE`]
/// (lấy trung bình từng khối điểm, không bị răng cưa).
fn shrink(src: &[u8], w: u32, h: u32, stride: usize, fmt: VideoFormat) -> Option<egui::ColorImage> {
    // vị trí R, G, B, A trong 4 byte; None = không có alpha (coi như đục)
    let (ri, gi, bi, ai) = match fmt {
        VideoFormat::BGRx => (2, 1, 0, None),
        VideoFormat::BGRA => (2, 1, 0, Some(3)),
        VideoFormat::RGBx => (0, 1, 2, None),
        VideoFormat::RGBA => (0, 1, 2, Some(3)),
        VideoFormat::xRGB => (1, 2, 3, None),
        VideoFormat::ARGB => (1, 2, 3, Some(0)),
        _ => return None,
    };
    let k = (w.max(h) as f32 / MAX_SIDE as f32).max(1.0);
    let ow = ((w as f32 / k).round() as usize).max(1);
    let oh = ((h as f32 / k).round() as usize).max(1);
    let mut out = Vec::with_capacity(ow * oh);
    for oy in 0..oh {
        let y0 = oy * h as usize / oh;
        let y1 = ((oy + 1) * h as usize / oh).max(y0 + 1);
        for ox in 0..ow {
            let x0 = ox * w as usize / ow;
            let x1 = ((ox + 1) * w as usize / ow).max(x0 + 1);
            // tối đa 4 × 4 mẫu mỗi khối: đủ mịn cho ảnh nhỏ, nhẹ CPU
            let sy = ((y1 - y0) / 4).max(1);
            let sx = ((x1 - x0) / 4).max(1);
            let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            let mut y = y0;
            while y < y1 {
                let row = &src[y * stride..];
                let mut x = x0;
                while x < x1 {
                    let p = &row[x * 4..x * 4 + 4];
                    r += p[ri] as u32;
                    g += p[gi] as u32;
                    b += p[bi] as u32;
                    a += ai.map_or(255, |i| p[i] as u32);
                    n += 1;
                    x += sx;
                }
                y += sy;
            }
            out.push(egui::Color32::from_rgba_premultiplied((r / n) as u8, (g / n) as u8, (b / n) as u8, (a / n) as u8));
        }
    }
    Some(egui::ColorImage::new([ow, oh], out))
}
