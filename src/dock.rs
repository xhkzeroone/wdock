//! Giao diện của dock: thanh icon ở giữa cạnh dưới, phóng to dưới con trỏ, vạch báo app đang chạy,
//! tooltip, menu chuột phải, kéo để đổi thứ tự app đã ghim. Chỉ vẽ và trả về [`Action`]; mọi việc
//! với cửa sổ / app do `main` làm.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind};
use w11ui::icons::{self, Icon};
use w11ui::{ctxmenu, tokens};

use crate::config::{Config, Style};
use crate::glass::{self, Glass};
use crate::start::{self, AppEntry, Power, Start};

/// Một ô trên dock: một app (ghim hoặc đang chạy) cùng các cửa sổ của nó.
pub struct Item {
    /// Khoá nhóm: desktop file ID nếu tìm được app, không thì `app_id` của cửa sổ.
    pub key: String,
    /// Desktop file ID (chạy được, ghim được).
    pub app: Option<String>,
    pub name: String,
    /// Tên icon trong icon theme hoặc đường dẫn tuyệt đối.
    pub icon: Option<String>,
    pub pinned: bool,
    /// Desktop action của app, cho menu chuột phải.
    pub actions: Vec<Task>,
    /// Cửa sổ, theo thứ tự mở.
    pub windows: Vec<WinInfo>,
}

pub struct WinInfo {
    pub key: u64,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
    pub attention: bool,
}

impl Item {
    fn active(&self) -> bool {
        self.windows.iter().any(|w| w.active)
    }
    fn attention(&self) -> bool {
        self.windows.iter().any(|w| w.attention)
    }
}

/// Một desktop action của app trong menu chuột phải (như mục "Tasks" của jump list).
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: String,
    pub name: String,
    /// Icon riêng của action; không có thì vẽ icon của app.
    pub icon: Option<String>,
}

/// Id quen dùng của desktop action "mở cửa sổ mới" (Firefox, Chromium, Edge, các app w*).
pub const NEW_WINDOW_ACTION: &str = "new-window";

#[derive(Clone)]
pub enum Action {
    /// Chạy app (desktop file ID).
    Launch(String),
    /// Mở app từ menu Start: đã có cửa sổ thì đưa cửa sổ dùng gần nhất lên (bung ra nếu đang
    /// thu nhỏ), chưa có thì chạy app.
    Open(String),
    /// Chạy một desktop action của app: (desktop file ID, id của action).
    LaunchAction(String, String),
    /// Bấm vào ô có cửa sổ: kích hoạt / thu nhỏ / xoay vòng (xem `main`).
    Click(String),
    Activate(u64),
    Close(u64),
    Pin(String),
    Unpin(String),
    /// Ghim / bỏ ghim app ở trang đầu của menu Start.
    PinStart(String),
    UnpinStart(String),
    /// Đưa app ghim trong menu Start lên đầu.
    StartFront(String),
    /// Đổi cỡ một tile của Start screen.
    TileResize(String, crate::config::Size),
    /// Bật / tắt nội dung live của một tile.
    TileLive(String, bool),
    /// Kéo thả một tile của Start screen.
    TileMove(String, crate::config::TileDrop),
    /// Đổi tên nhóm tile thứ i.
    GroupRename(usize, String),
    /// Mở file (gần đây) bằng app mặc định của nó.
    OpenFile(std::path::PathBuf),
    /// Mở bằng xdg-open (không có app mặc định trong danh sách app).
    OpenFileXdg(std::path::PathBuf),
    /// Mở thư mục chứa file, chọn sẵn file.
    ShowInFolder(std::path::PathBuf),
    /// Đưa app ghim `from` tới vị trí `to` trong danh sách ghim.
    Move { from: usize, to: usize },
    /// Đổi cấu hình (đã sửa trong `Config` truyền vào); `main` lưu và dựng lại layer surface.
    Config,
    EditConfig,
    Power(Power),
    /// Xoá hẳn mọi thứ trong thùng rác.
    EmptyTrash,
    Quit,
}

enum Menu {
    Item(String),
    Dock(Pos2),
    Settings,
    /// Hộp thoại hỏi lại trước khi dọn sạch thùng rác.
    ConfirmTrash,
}

/// Kết quả của một khung hình.
pub struct Frame {
    pub actions: Vec<Action>,
    /// Vùng nhận chuột (toạ độ logic trên surface); ngoài vùng này click đi xuyên xuống dưới.
    pub input: Rect,
    /// Ô của từng cửa sổ (để hiệu ứng thu nhỏ bay về icon).
    pub win_rects: Vec<(u64, Rect)>,
    /// Menu Start đang mở: cần bàn phím.
    pub keyboard: bool,
    /// Có menu đang mở: surface cao hết màn hình để bấm ra ngoài thì đóng menu.
    pub tall: bool,
    /// Vùng cần làm mờ phía sau (ô, bán kính bo góc): thanh, menu, khung xem trước.
    pub blur: Vec<(Rect, f32)>,
    /// Cửa sổ cần ảnh xem trước (đang hoặc sắp hiện khung preview).
    pub preview: Vec<u64>,
    #[cfg(test)]
    pub debug_cells: Vec<Rect>,
}

pub struct Dock {
    menu: Option<Menu>,
    menu_opened: Option<Instant>,
    /// Lúc bấm chạy app, để icon nhún tới khi cửa sổ hiện (hoặc hết giờ).
    launching: HashMap<String, Launch>,
    /// Lúc con trỏ rời dock (cho tự ẩn).
    left_at: Option<Instant>,
    /// Ô app ghim đang được kéo.
    drag: Option<usize>,
    pub start: Start,
    /// Lò xo của độ to từng icon (giá trị, vận tốc), ô 0 = Start.
    springs: Vec<Spring>,
    /// Chỗ con trỏ vừa ở trên thanh (để sóng lan ra từ đó cả khi con trỏ đã rời đi).
    last_px: f32,
    /// Khung xem trước đang mở cho ô này; lúc con trỏ còn ở trên ô / khung lần cuối.
    preview: Option<(String, Instant)>,
    /// Vừa bấm vào ô này: không hiện khung xem trước cho nó tới khi con trỏ rời ô.
    no_preview: Option<String>,
    /// Số mục trong thùng rác (`main` đặt trước mỗi khung hình), cho tooltip và menu của ô thùng rác.
    pub trash: usize,
}

/// Độ cứng và giảm chấn của lò xo phóng to (hơi dưới mức tắt dao động: nảy rất nhẹ).
const SPRING_K: f32 = 420.0;
const SPRING_D: f32 = 34.0;
/// Độ trễ của sóng cho mỗi ô tính từ con trỏ, và mức trễ tối đa.
const WAVE_DELAY_PER_CELL: f32 = 0.022;
const WAVE_DELAY_MAX: f32 = 0.12;

/// Lò xo của độ to một icon. Đích mới không áp ngay: nó chờ một chút theo khoảng cách tới con trỏ
/// (ô gần đi trước, ô xa đi sau: sóng lan từ con trỏ ra). Trong lúc chờ mà đích lại đổi thì chỉ
/// cập nhật đích chờ, giữ nguyên giờ đi, nên chuột chạy liên tục vẫn không làm sóng bị hoãn mãi.
#[derive(Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
    goal: f32,
    pending: Option<(f32, f64)>,
}

impl Spring {
    const REST: Spring = Spring { x: 1.0, v: 0.0, goal: 1.0, pending: None };

    /// `dist`: khoảng cách tới con trỏ, tính bằng số ô. Trả `true` khi còn đang chuyển động.
    fn step(&mut self, target: f32, dist: f32, now: f64, dt: f32) -> bool {
        let aim = self.pending.map_or(self.goal, |(g, _)| g);
        if (target - aim).abs() > 0.001 {
            let at = self.pending.map_or(now + (dist * WAVE_DELAY_PER_CELL).min(WAVE_DELAY_MAX) as f64, |(_, t)| t);
            self.pending = Some((target, at));
        }
        if let Some((g, at)) = self.pending {
            if now >= at {
                self.goal = g;
                self.pending = None;
            }
        }
        // ô gần con trỏ ít giảm chấn hơn: nảy rộng hơn một chút
        let damp = SPRING_D * (0.72 + 0.28 * (dist / 2.0).min(1.0));
        // tích phân nhỏ bước cho ổn định ở mọi tốc độ khung hình
        let steps = (dt / 0.004).ceil() as usize;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let a = SPRING_K * (self.goal - self.x) - damp * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        if self.pending.is_none() && (self.goal - self.x).abs() < 0.0005 && self.v.abs() < 0.005 {
            self.x = self.goal;
            self.v = 0.0;
            return false;
        }
        true
    }
}
/// Nảy tối đa chừng này nếu app không mở cửa sổ nào.
const LAUNCH_ANIM: Duration = Duration::from_secs(6);
/// Một lần nảy (giây).
const HOP: f32 = 0.62;

/// App đang mở: icon nảy (kiểu macOS) tới khi app có thêm cửa sổ.
struct Launch {
    at: Instant,
    /// Số cửa sổ của app lúc bấm mở (None = chưa biết, ghi ở khung đầu).
    base: Option<usize>,
    /// Đã xong (có cửa sổ / hết giờ): nảy nốt lần đang dở rồi dừng, tại thời điểm này (giây).
    end: Option<f32>,
}

impl Launch {
    /// Độ cao nảy (0..1) và độ bẹp khi chạm đất (0..1) tại `t` giây.
    fn hop(t: f32) -> (f32, f32) {
        let u = (t / HOP).fract();
        // parabol: lên nhanh chậm dần, rơi nhanh dần (như có trọng lực)
        let h = 4.0 * u * (1.0 - u);
        // chạm đất: bẹp nhẹ trong 8% đầu / cuối mỗi lần nảy
        let squash = if u < 0.08 { 1.0 - u / 0.08 } else if u > 0.92 { (u - 0.92) / 0.08 } else { 0.0 };
        (h, squash)
    }
}
const HIDE_DELAY: Duration = Duration::from_millis(600);

/// Số đo suy ra từ cấu hình.
pub struct Metrics {
    pub icon: f32,
    pub cell: f32,
    pub gap: f32,
    pub pad: f32,
    pub bar_h: f32,
    pub margin: f32,
    pub window_gap: f32,
}

impl Metrics {
    pub fn of(c: &Config) -> Metrics {
        let icon = c.icon_size.round();
        // ô bấm = icon + 5 mỗi bên; icon phóng to (tới ×1.3) vẫn nằm gọn trong bề ngang ô
        let cell = (icon * 1.3).round().max(icon + 8.0);
        let pad = 4.0;
        Metrics { icon, cell, gap: 2.0, pad, bar_h: cell + 2.0 * pad, margin: c.margin, window_gap: c.window_gap }
    }

    /// Dải dưới cùng có thể đổi khi không có menu: thanh, icon phóng to, tooltip, khung xem trước.
    pub fn active_height(&self, c: &Config) -> f32 {
        // khung xem trước (~200 điểm) nằm trên icon phóng to hết cỡ
        self.margin + self.bar_h + self.lift(c) + 230.0 + 24.0
    }

    /// Icon phóng to hết cỡ tràn lên trên thanh bao nhiêu: tooltip và khung xem trước đặt trên
    /// mức này để không bị icon đè (cố định theo cấu hình, không nhảy theo độ to lúc này).
    pub fn lift(&self, c: &Config) -> f32 {
        // icon nằm giữa ô theo chiều dọc, đáy giữ nguyên khi to lên: đỉnh icon to hết cỡ cách đỉnh
        // thanh (đỉnh ô − pad) = icon × magnify − icon/2 − ô/2 − pad
        let mag = if c.hover.grows() { c.magnify.max(1.0) } else { 1.0 };
        (self.icon * mag - self.icon / 2.0 - self.cell / 2.0 - self.pad).max(0.0)
    }

    /// Phần dock chiếm chỗ ở cạnh dưới màn hình.
    pub fn exclusive(&self) -> i32 {
        (self.margin + self.bar_h + self.window_gap).ceil() as i32
    }
}

impl Dock {
    pub fn new() -> Dock {
        Dock { menu: None, menu_opened: None, launching: HashMap::new(), left_at: None, drag: None, start: Start::new(), springs: vec![], last_px: 0.0, preview: None, no_preview: None, trash: 0 }
    }

    pub fn open_settings(&mut self) {
        self.menu = Some(Menu::Settings);
        self.menu_opened = Some(Instant::now());
    }

    pub fn launched(&mut self, app: &str) {
        self.launching.insert(app.to_string(), Launch { at: Instant::now(), base: None, end: None });
    }

    /// Các app đang mở (để dock có ô cho app chưa ghim, mở từ menu Start).
    pub fn launching(&self) -> impl Iterator<Item = &str> {
        self.launching.keys().map(|s| s.as_str())
    }

    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        cfg: &mut Config,
        items: &[Item],
        apps: &[AppEntry],
        thumbs: &HashMap<u64, egui::TextureHandle>,
    ) -> Frame {
        let mut out = Frame {
            actions: vec![],
            input: Rect::NOTHING,
            win_rects: vec![],
            keyboard: false,
            tall: false,
            preview: vec![],
            blur: vec![],
            #[cfg(test)]
            debug_cells: vec![],
        };
        let m = Metrics::of(cfg);
        let screen = ctx.content_rect();
        let dark = ctx.global_style().visuals.dark_mode;
        let col = tokens::colors(&ctx.global_style().visuals);
        let now = Instant::now();
        for (app, l) in self.launching.iter_mut() {
            let n = items.iter().find(|i| i.app.as_deref() == Some(app)).map_or(0, |i| i.windows.len());
            let base = *l.base.get_or_insert(n);
            let t = (now - l.at).as_secs_f32();
            // có cửa sổ mới (hoặc hết giờ): nảy nốt lần đang dở, ít nhất 2 lần. App đã có cửa sổ
            // thì chỉ nảy 2 lần: nó hay mở tab mới trong cửa sổ cũ, không có cửa sổ mới để chờ
            if l.end.is_none() && (n > base || base > 0 || now - l.at >= LAUNCH_ANIM) {
                l.end = Some(((t / HOP).ceil().max(2.0)) * HOP);
            }
        }
        self.launching.retain(|_, l| l.end.is_none_or(|e| (now - l.at).as_secs_f32() < e));
        if !self.launching.is_empty() {
            ctx.request_repaint();
        }

        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let bar_bottom = screen.bottom() - m.margin;

        // tự ẩn: thanh trượt xuống dưới cạnh màn hình
        let inside_bar_zone = pointer.is_some_and(|p| p.y >= bar_bottom - m.bar_h - m.icon * (cfg.magnify - 1.0) - 4.0);
        let hovering = pointer.is_some() && (inside_bar_zone || self.menu.is_some() || self.preview.is_some()) || self.start.open;
        if hovering {
            self.left_at = None;
        } else if self.left_at.is_none() {
            self.left_at = Some(now);
        }
        let want_hidden = cfg.autohide && self.menu.is_none() && !self.start.open && self.drag.is_none() && self.left_at.is_some_and(|t| now - t >= HIDE_DELAY);
        if cfg.autohide && !hovering && !want_hidden {
            ctx.request_repaint_after(HIDE_DELAY);
        }
        let hide = ctx.animate_bool_with_time(Id::unique("hide"), want_hidden, 0.18);
        let shift = hide * (m.bar_h + m.margin + 12.0);

        // ---- bố cục: ô 0 là nút Start, rồi các app; cỡ từng ô theo khoảng cách tới con trỏ
        let n = items.len() + 1;
        let n_pinned = items.iter().filter(|i| i.pinned).count();
        // thùng rác (nếu có) là ô cuối, sau một vạch ngăn riêng như macOS
        let has_trash = items.last().is_some_and(|i| i.key == crate::trash::KEY);
        let n_main = items.len() - has_trash as usize;
        let sep = n_pinned > 0 && n_pinned < n_main;
        let sep_w = if sep { 13.0 } else { 0.0 };
        let sep_t = has_trash && n_main > 0;
        let sep_t_w = if sep_t { 13.0 } else { 0.0 };
        // vạch ngăn sau nút Start (tuỳ chọn)
        let sep0 = cfg.start_divider && !items.is_empty();
        let sep0_w = if sep0 { 13.0 } else { 0.0 };
        let base_w = n as f32 * m.cell + (n - 1) as f32 * m.gap + sep_w + sep0_w + sep_t_w;
        let base_left = screen.center().x - base_w / 2.0;
        // ô thứ c (0 = Start) có tách vạch ngăn trước nó không
        let after_sep = |c: usize| sep && c > n_pinned;
        let base_x = |c: usize| {
            base_left
                + c as f32 * (m.cell + m.gap)
                + if after_sep(c) { sep_w } else { 0.0 }
                + if sep0 && c >= 1 { sep0_w } else { 0.0 }
                + if sep_t && c == n - 1 { sep_t_w } else { 0.0 }
                + m.cell / 2.0
        };
        let magnify_on = cfg.hover.grows() && cfg.magnify > 1.01 && self.menu.is_none() && !self.start.open && self.drag.is_none();
        let near = pointer.filter(|p| magnify_on && p.y >= bar_bottom - m.bar_h - m.icon * (cfg.magnify - 1.0) && hide < 0.01);
        // vị trí gốc của các ô (chưa phóng to); phóng to thì các ô dạt ra hai bên (dưới đây)
        let mut all_cells = Vec::with_capacity(n);
        let mut x = base_left;
        for c in 0..n {
            if sep0 && c == 1 {
                x += sep0_w;
            }
            if sep && c == n_pinned + 1 {
                x += sep_w;
            }
            if sep_t && c == n - 1 {
                x += sep_t_w;
            }
            all_cells.push(Rect::from_min_size(pos2(x, bar_bottom - m.pad - m.cell + shift), vec2(m.cell, m.cell)));
            x += m.cell + m.gap;
        }
        // độ to đích của từng icon: icon dưới con trỏ to hết cỡ, icon kề to dần theo sóng rộng ~1.3 ô (như macOS);
        // phần to thêm mọc lên trên thanh, các ô bên cạnh dạt ra nhường chỗ
        let sigma = m.cell * 1.3;
        let target: Vec<f32> = (0..n)
            .map(|c| match near {
                Some(p) => {
                    let d = (all_cells[c].center().x - p.x) / sigma;
                    1.0 + (cfg.magnify - 1.0) * (-0.5 * d * d).exp()
                }
                None => 1.0,
            })
            .collect();
        // icon đuổi theo cỡ đích bằng lò xo (như dock của macOS); đích mới lan từ con trỏ ra
        if let Some(p) = near {
            self.last_px = p.x;
        }
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 1.0 / 30.0);
        let now_s = ctx.input(|i| i.time);
        self.springs.resize(n, Spring::REST);
        let step = m.cell + m.gap;
        let mut moving = false;
        for (c, sp) in self.springs.iter_mut().enumerate() {
            let dist = (all_cells[c].center().x - self.last_px).abs() / step;
            moving |= sp.step(target[c], dist, now_s, dt);
        }
        if moving {
            ctx.request_repaint();
        }
        let scale: Vec<f32> = self.springs.iter().map(|s| s.x).collect();
        // icon to lên thì đẩy hàng ra hai bên: chỉ khoảng cách nới ra (phần icon to thêm), cỡ ô và
        // chiều cao thanh giữ nguyên. Như Dock của macOS: dock luôn ở giữa màn hình, giãn đều hai
        // bên; con trỏ ở khoảng giữa thì tổng phần to thêm gần như không đổi nên thanh đứng yên,
        // chỉ co lại chút khi rê ra hai đầu. Cỡ đích tính theo vị trí gốc (ở trên) nên ô xê dịch
        // không làm sóng phóng to đổi theo.
        if cfg.hover.grows() {
            let extra: Vec<f32> = scale.iter().map(|s| m.icon * (s - 1.0).max(0.0)).collect();
            let left_of_anchor: f32 = extra.iter().sum::<f32>() / 2.0;
            let mut acc = 0.0;
            for (r, e) in all_cells.iter_mut().zip(&extra) {
                let off = acc + e / 2.0 - left_of_anchor;
                *r = Rect::from_center_size(pos2(r.center().x + off, r.center().y), vec2(m.cell + e, m.cell));
                acc += e;
            }
        }
        let start_cell = all_cells[0];
        let cells: Vec<Rect> = all_cells[1..].to_vec();
        let start_scale = scale[0];
        // vùng nhận chuột của một ô: cả ô, và phần icon phóng to tràn lên trên thanh (đáy icon giữ
        // nguyên, nên đỉnh nó ở tâm ô + icon/2 − icon × độ to)
        let hit = |r: Rect, s: f32| r.with_min_y(r.top().min(r.center().y + m.icon / 2.0 - m.icon * s));
        let scale: Vec<f32> = scale[1..].to_vec();
        #[cfg(test)]
        {
            out.debug_cells = cells.clone();
        }
        let content_l = start_cell.left();
        let content_r = cells.last().map_or(start_cell.right(), |r| r.right());
        let bar = Rect::from_min_max(pos2(content_l - m.pad, bar_bottom - m.bar_h + shift), pos2(content_r + m.pad, bar_bottom + shift));

        // vùng nhận chuột
        out.tall = self.menu.is_some() || self.start.open;
        out.keyboard = self.start.open || matches!(self.menu, Some(Menu::ConfirmTrash));
        out.input = if out.tall {
            screen
        } else if hide > 0.5 {
            // dải 2 điểm ở cạnh dưới để gọi dock lên
            Rect::from_min_max(pos2(bar.left(), screen.bottom() - 2.0), pos2(bar.right(), screen.bottom()))
        } else if near.is_some() || self.drag.is_some() {
            bar.with_min_y(bar.top() - m.icon * (cfg.magnify - 1.0))
        } else {
            bar
        };

        let layer = egui::LayerId::new(egui::Order::Background, Id::unique("dock"));
        let painter = ctx.layer_painter(layer);

        // ---- Start screen: nền phủ cả màn hình, nằm dưới thanh (thanh vẫn thấy và bấm được)
        let metro = self.start.open && cfg.start_style == crate::config::StartStyle::Metro;
        if metro {
            let a = self.start.fade_in(ctx) * self.start.launch_out();
            // ảnh nền (hình nền desktop hay ảnh tự chọn); chưa nạp xong / không có thì nền màu
            let pic = self.start.background(ctx, cfg, dark);
            let drawn = pic.as_ref().is_some_and(|p| crate::wallpaper::paint(ctx, &painter, screen, p, a, dark));
            // bản mờ của ảnh cho tile kính mờ
            self.start.frost = pic.filter(|_| drawn).and_then(|p| crate::wallpaper::frost(ctx, &p, screen)).map(|(t, uv)| (t, uv, screen));
            if !drawn {
                // có blur thì trong hơn; không thì gần đặc để chữ trên nền luôn đọc được
                let alpha = if cfg.blur { 190 } else { 238 };
                let fill = if dark { Color32::from_rgba_unmultiplied(32, 32, 32, alpha) } else { Color32::from_rgba_unmultiplied(243, 243, 243, alpha) };
                painter.rect_filled(screen, 0, fill.gamma_multiply(a));
                if cfg.blur {
                    out.blur.push((screen, 0.0));
                }
            }
        }

        // ---- thanh nền: acrylic giả (nền mờ + viền mảnh + bóng)
        // bo góc vừa phải
        let rad = cfg.radius.min(m.bar_h / 2.0);
        let radius = CornerRadius::same(rad.round() as u8);
        if hide < 0.999 {
            // bóng mềm, chỉ ở trên và hai bên: phần bóng dưới đáy thanh rơi vào khe vài điểm sát mép
            // màn hình, bị cắt thành một vạch tối chạy dọc mép
            let shadow = egui::Shadow { offset: [0, 0], blur: (m.margin.min(10.0) * 1.6) as u8, spread: 0, color: Color32::from_black_alpha(if dark { 70 } else { 28 }) };
            painter.with_clip_rect(painter.clip_rect().intersect(Rect::everything_above(bar.bottom() - 1.0))).add(shadow.as_shape(bar, radius));
            paint_glass(&painter, bar, rad, dark, &col, cfg);
            let divider = |sx: f32| {
                let sx = sx.round() + 0.5;
                painter.line_segment([pos2(sx, bar.top() + m.pad + 8.0), pos2(sx, bar.bottom() - m.pad - 8.0)], Stroke::new(1.0, col.stroke_divider));
            };
            if sep0 {
                divider(cells[0].left() - m.gap / 2.0 - sep0_w / 2.0);
            }
            if sep {
                divider(cells[n_pinned].left() - m.gap / 2.0 - sep_w / 2.0);
            }
            if sep_t {
                divider(cells[n_main].left() - m.gap / 2.0 - sep_t_w / 2.0);
            }
        }

        if cfg.blur && hide < 0.5 {
            out.blur.push((bar, rad));
        }

        // ---- các ô
        let ui = egui::Ui::new(ctx.clone(), Id::unique("dock_ui"), egui::UiBuilder::new().layer_id(layer).max_rect(screen));
        let tex_px = (m.icon * cfg.magnify * ctx.pixels_per_point()).ceil() as u32;
        // nền của thanh đăng ký trước các ô: trong egui, widget đăng ký sau nằm trên và nhận click,
        // nên các ô phải đến sau, không thì nền nuốt mất click vào icon
        let bar_resp = self.menu.is_none().then(|| ui.interact(bar, Id::unique("bar"), Sense::click()));
        let mut hovered_item = None;
        // nút Start
        let sresp = ui.interact(hit(start_cell, start_scale), Id::unique("start_btn"), Sense::click());
        let spressed = sresp.is_pointer_button_down_on();
        let shl = ctx.animate_bool_with_time(Id::unique("hl_start"), sresp.hovered() || spressed || self.start.open, 0.12);
        let sz = m.icon * start_scale * if spressed { 0.92 } else { 1.0 };
        let sc = pos2(start_cell.center().x, start_cell.center().y + m.icon / 2.0 - sz / 2.0);
        let sir = Rect::from_center_size(sc, vec2(sz, sz));
        if shl > 0.0 {
            // như nền tô của icon app: theo khung icon, lớn theo icon khi phóng to
            let c = if spressed { col.subtle_pressed } else { col.subtle_hover };
            painter.add(highlight_shape(ctx, sir, tex_px, c.gamma_multiply(shl)));
        }
        painter.add(plate_tile(ctx, sir, tex_px, &col, cfg));
        start::paint_start(ctx, &painter, sir, tex_px, spressed);
        if sresp.clicked() {
            self.menu = None;
            self.start.toggle(cfg);
        } else if sresp.secondary_clicked() {
            // chuột phải lên nút Start: menu của dock (cài đặt…)
            self.start.close(cfg);
            self.preview = None;
            self.menu = Some(Menu::Dock(start_cell.center_top()));
            self.menu_opened = Some(now);
        }
        let start_hovered = sresp.hovered() && self.menu.is_none() && !self.start.open;
        let drag_target = |px: f32| -> usize {
            (0..n_pinned).find(|&j| px < cells[j].center().x).unwrap_or(n_pinned.saturating_sub(1))
        };
        // chỗ cho nền tô của từng ô, đặt trước mọi icon: nền tô (lớn theo icon khi vừa tô vừa
        // phóng to) không đè lên icon đã phóng to của ô bên cạnh
        let hl_slots: Vec<egui::layers::ShapeIdx> = items.iter().map(|_| painter.add(egui::Shape::Noop)).collect();
        for (i, it) in items.iter().enumerate() {
            let r = cells[i];
            let resp = ui.interact(hit(r, scale[i]), Id::unique(("cell", &it.key)), if it.pinned { Sense::click_and_drag() } else { Sense::click() });
            let pressed = resp.is_pointer_button_down_on();
            if resp.hovered() && self.menu.is_none() {
                hovered_item = Some(i);
            }
            // tô nền khi trỏ (kiểu Windows 11, nếu bật): mờ dần vào / ra, không nhảy cục
            // icon
            let isz = m.icon * scale[i] * if pressed { 0.92 } else { 1.0 };
            let hl = ctx.animate_bool_with_time(Id::unique(("hl", &it.key)), (resp.hovered() || pressed) && self.drag.is_none(), 0.12);
            if hl > 0.0 {
                let c = if pressed { col.subtle_pressed } else { col.subtle_hover };
                // theo khung icon (chỗ icon đứng yên: không nảy theo khi app đang mở), lớn theo icon
                let hir = Rect::from_center_size(pos2(r.center().x, r.center().y + m.icon / 2.0 - isz / 2.0), vec2(isz, isz));
                painter.set(hl_slots[i], highlight_shape(ctx, hir, tex_px, c.gamma_multiply(hl)));
            }
            // đáy icon giữ nguyên, phần to thêm mọc lên trên
            // icon ở đúng giữa thanh (gạch báo nằm trong khoảng trống bên dưới, không đẩy icon lên)
            let mut c = pos2(r.center().x, r.center().y + m.icon / 2.0 - isz / 2.0);
            let mut squash = 0.0;
            if let Some(l) = it.app.as_ref().and_then(|a| self.launching.get(a)) {
                let (h, s) = Launch::hop((now - l.at).as_secs_f32());
                c.y -= h * m.icon * 0.5;
                squash = s;
            }
            if self.drag == Some(i) {
                if let Some(p) = pointer {
                    c.x = p.x;
                }
            }
            // chạm đất: bẹp xuống, bè ra một chút, đáy giữ nguyên
            let (sw, sh) = (isz * (1.0 + 0.08 * squash), isz * (1.0 - 0.1 * squash));
            let ir = Rect::from_min_size(pos2(c.x - sw / 2.0, c.y + isz / 2.0 - sh), vec2(sw, sh));
            painter.add(plate_tile(ctx, ir, tex_px, &col, cfg));
            paint_icon(ctx, &painter, ir, it.icon.as_deref(), &it.key, tex_px, dark);
            if pressed {
                // bấm giữ: icon tối đi một chút
                let (fr, frad) = plate_frame(ctx, ir, tex_px);
                painter.rect_filled(fr, CornerRadius::same(frad.round() as u8), Color32::from_black_alpha(50));
            }
            // vạch báo: có cửa sổ = gạch ngắn xám, đang chọn = gạch dài màu nhấn, cần chú ý = cam
            if !it.windows.is_empty() && self.drag != Some(i) {
                let w = if it.active() { 16.0 } else { 6.0 };
                let color = if it.attention() { col.warning } else if it.active() { col.accent } else { col.text_secondary };
                // giữa đáy icon và đáy thanh, không sát mép thanh quá 2 điểm
                let icon_bottom = r.center().y + m.icon / 2.0;
                let y = ((icon_bottom + bar.bottom()) / 2.0).min(bar.bottom() - 3.5).max(icon_bottom + 1.5);
                let pill = Rect::from_center_size(pos2(r.center().x, y), vec2(w, 3.0));
                painter.rect_filled(pill, CornerRadius::same(2), color);
            }
            for w in &it.windows {
                out.win_rects.push((w.key, r));
            }

            // chuột
            if resp.clicked() || resp.middle_clicked() {
                self.no_preview = Some(it.key.clone());
            }
            if resp.clicked() {
                self.menu = None;
                self.preview = None;
                out.actions.push(Action::Click(it.key.clone()));
            } else if resp.middle_clicked() {
                if let Some(a) = &it.app {
                    out.actions.push(Action::Launch(a.clone()));
                }
            } else if resp.secondary_clicked() {
                self.preview = None;
                self.menu = Some(Menu::Item(it.key.clone()));
                self.menu_opened = Some(now);
            }
            if it.pinned && resp.drag_started() && resp.drag_delta().x.abs() > 0.0 {
                self.drag = Some(i);
                self.menu = None;
            }
            if self.drag == Some(i) && resp.drag_stopped() {
                if let Some(p) = resp.interact_pointer_pos().or(pointer) {
                    let to = drag_target(p.x);
                    if to != i {
                        out.actions.push(Action::Move { from: i, to });
                    }
                }
                self.drag = None;
            }
        }
        if self.drag.is_some_and(|d| d >= items.len()) || (self.drag.is_some() && !ctx.input(|i| i.pointer.any_down())) {
            self.drag = None;
        }
        // chỗ sẽ thả khi đang kéo
        if let (Some(d), Some(p)) = (self.drag, pointer) {
            let to = drag_target(p.x);
            if to != d {
                let x = if to > d { cells[to].right() + m.gap / 2.0 } else { cells[to].left() - m.gap / 2.0 };
                painter.line_segment([pos2(x, bar.top() + m.pad + 4.0), pos2(x, bar.bottom() - m.pad - 4.0)], Stroke::new(2.0, col.accent));
            }
        }

        // chuột phải lên chỗ trống của thanh: menu của dock
        if let Some(bresp) = bar_resp {
            if bresp.secondary_clicked() && hovered_item.is_none() && !self.start.open {
                self.menu = Some(Menu::Dock(bresp.interact_pointer_pos().unwrap_or(bar.center_top())));
                self.menu_opened = Some(now);
            }
        }

        if self.no_preview.as_ref().is_some_and(|k| hovered_item.is_none_or(|i| &items[i].key != k)) {
            self.no_preview = None;
        }

        // ---- tooltip
        if let Some(i) = hovered_item.filter(|_| self.drag.is_none()) {
            let it = &items[i];
            let since = ctx.data_mut(|d| {
                let e = d.get_temp_mut_or_insert_with(Id::unique(("tip", &it.key)), || now);
                *e
            });
            ctx.data_mut(|d| {
                for (j, o) in items.iter().enumerate() {
                    if j != i {
                        d.remove::<Instant>(Id::unique(("tip", &o.key)));
                    }
                }
            });
            let wait = Duration::from_secs_f32(tokens::TOOLTIP_DELAY_S);
            let suppressed = self.no_preview.as_deref() == Some(it.key.as_str());
            if !it.windows.is_empty() && cfg.previews && !suppressed {
                // app có cửa sổ: khung xem trước thay cho tooltip; xin ảnh sớm để kịp hiện
                if now - since >= Duration::from_millis(120) {
                    out.preview.extend(it.windows.iter().map(|w| w.key));
                }
                if now - since >= Duration::from_millis(380) {
                    self.preview = Some((it.key.clone(), now));
                } else {
                    ctx.request_repaint_after(Duration::from_millis(30));
                }
            } else if suppressed {
                // vừa bấm: không preview, cũng không tooltip
            } else if now - since >= wait {
                let text = match it.windows.as_slice() {
                    _ if it.key == crate::trash::KEY => {
                        let state = if self.trash > 0 { t!("dock.trash_items", n = self.trash) } else { t!("dock.trash_empty") };
                        format!("{}\n{state}", it.name)
                    }
                    [w] if !w.title.is_empty() && w.title != it.name => format!("{}\n{}", it.name, w.title),
                    _ => it.name.clone(),
                };
                tooltip(&painter, cells[i], bar.top() - m.lift(cfg), &text, dark, &col, cfg);
            } else {
                ctx.request_repaint_after(wait - (now - since));
            }
        } else {
            ctx.data_mut(|d| {
                for o in items {
                    d.remove::<Instant>(Id::unique(("tip", &o.key)));
                }
            });
        }
        if start_hovered && self.drag.is_none() {
            let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique("tip_start"), || now));
            let wait = Duration::from_secs_f32(tokens::TOOLTIP_DELAY_S);
            if now - since >= wait {
                tooltip(&painter, start_cell, bar.top() - m.lift(cfg), &t!("start.button"), dark, &col, cfg);
            } else {
                ctx.request_repaint_after(wait - (now - since));
            }
        } else {
            ctx.data_mut(|d| d.remove::<Instant>(Id::unique("tip_start")));
        }

        // ---- khung xem trước
        if let Some((key, _)) = self.preview.clone() {
            let idx = items.iter().position(|i| i.key == key).filter(|&i| !items[i].windows.is_empty());
            match idx {
                Some(i) if self.menu.is_none() && !self.start.open && self.drag.is_none() => {
                    let it = &items[i];
                    // neo theo vị trí gốc của ô: không trôi khi hiệu ứng phóng to tắt dần
                    let ax = base_x(i + 1);
                    let (panel, acts) = preview_panel(ctx, pos2(ax, bar.top() - m.lift(cfg) - 10.0), screen, it, thumbs, dark, &col, cfg);
                    out.actions.extend(acts);
                    out.preview.extend(it.windows.iter().map(|w| w.key));
                    // vùng nối khung với ô (chỉ rộng bằng ô) để rê từ icon lên khung không bị đóng
                    let bridge = Rect::from_min_max(pos2(cells[i].left(), panel.bottom()), pos2(cells[i].right(), cells[i].top()));
                    let keep = pointer.is_some_and(|p| panel.expand(6.0).contains(p) || bridge.contains(p) || cells[i].contains(p));
                    out.input = out.input.union(panel).union(bridge);
                    if cfg.blur {
                        out.blur.push((panel, 12.0));
                    }
                    // con trỏ sang ô khác: app đó có cửa sổ thì chuyển khung sang ngay, không thì đóng
                    let other = hovered_item.filter(|&j| j != i && !pointer.is_some_and(|p| panel.contains(p)));
                    if let Some(j) = other {
                        self.preview = (!items[j].windows.is_empty()).then(|| (items[j].key.clone(), now));
                        ctx.request_repaint();
                    } else if keep {
                        self.preview = Some((key, now));
                    } else if self.preview.as_ref().is_some_and(|(_, t)| now - *t > Duration::from_millis(280)) {
                        self.preview = None;
                        ctx.request_repaint();
                    } else {
                        ctx.request_repaint_after(Duration::from_millis(50));
                    }
                    if out.actions.iter().any(|a| matches!(a, Action::Activate(_))) {
                        self.preview = None;
                    }
                }
                _ => self.preview = None,
            }
        }

        // ---- menu Start
        if self.start.open {
            let was_open = self.start.just_opened();
            let free = Rect::from_min_max(screen.min, pos2(screen.right(), bar.top() - 8.0));
            let rect = self.start.ui(ctx, pos2(start_cell.left() - m.pad, bar.top() - 10.0), free, screen, apps, cfg, &mut out.actions);
            if cfg.blur && !metro && !self.start.moving() {
                out.blur.push((rect, 12.0));
            }
            let outside = ctx.input(|i| i.pointer.any_pressed())
                && pointer.is_some_and(|p| !rect.contains(p) && !start_cell.contains(p))
                && !egui::Popup::is_any_open(ctx);
            if outside && !was_open {
                self.start.close(cfg);
            }
            if !self.start.open {
                ctx.request_repaint();
            }
        }

        // ---- menu
        let target = match &self.menu {
            Some(Menu::Item(key)) => match items.iter().position(|i| &i.key == key) {
                Some(idx) => Some((pos2(cells[idx].center().x, bar.top() - 8.0), Some(idx))),
                // app đã đóng hết cửa sổ và không ghim: ô biến mất
                None => None,
            },
            Some(Menu::Dock(p)) => Some((pos2(p.x, bar.top() - 8.0), None)),
            Some(Menu::Settings) | Some(Menu::ConfirmTrash) => None,
            None => None,
        };
        if matches!(self.menu, Some(Menu::Settings)) && crate::settings::picking() {
            // hộp thoại chọn ảnh là cửa sổ thường, nằm dưới dock: ẩn bảng (và chỉ nhận chuột ở
            // thanh) cho tới khi chọn xong, rồi bảng hiện lại với ảnh đã chọn
            out.input = bar;
            crate::settings::poll_pick(ctx, cfg);
        } else if matches!(self.menu, Some(Menu::Settings)) {
            let before = cfg.clone();
            let r = egui::Area::new(Id::unique("settings"))
                .order(egui::Order::Foreground)
                .pivot(Align2::CENTER_BOTTOM)
                .fixed_pos(pos2(bar.center().x, bar.top() - 10.0))
                .constrain_to(screen.shrink(8.0))
                .show(ctx, |ui| crate::settings::panel(ui, cfg));
            let rect = r.response.rect;
            if cfg.blur {
                out.blur.push((rect, 12.0));
            }
            let outside = ctx.input(|i| i.pointer.any_pressed())
                && pointer.is_some_and(|p| !rect.contains(p))
                && self.menu_opened.is_some_and(|t| now - t > Duration::from_millis(150));
            let close = r.inner || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if format!("{before:?}") != format!("{cfg:?}") {
                ctx.request_repaint();
            }
            if close {
                self.menu = None;
                crate::settings::forget(ctx);
                out.actions.push(Action::Config);
                ctx.request_repaint();
            }
        } else if matches!(self.menu, Some(Menu::ConfirmTrash)) {
            let r = egui::Area::new(Id::unique("trash_confirm"))
                .order(egui::Order::Foreground)
                .pivot(Align2::CENTER_CENTER)
                .fixed_pos(screen.center())
                .constrain_to(screen.shrink(8.0))
                .show(ctx, |ui| confirm_trash(ui, self.trash, dark, &col, cfg));
            let rect = r.response.rect;
            if cfg.blur {
                out.blur.push((rect, 8.0));
            }
            let outside = ctx.input(|i| i.pointer.any_pressed())
                && pointer.is_some_and(|p| !rect.contains(p))
                && self.menu_opened.is_some_and(|t| now - t > Duration::from_millis(150));
            let answer = r.inner.or_else(|| (outside || ctx.input(|i| i.key_pressed(egui::Key::Escape))).then_some(false));
            if let Some(yes) = answer {
                if yes {
                    out.actions.push(Action::EmptyTrash);
                }
                self.menu = None;
                ctx.request_repaint();
            }
        } else if target.is_none() {
            self.menu = None;
        }
        if let Some((anchor, idx)) = target {
            let area = egui::Area::new(Id::unique("menu"))
                .order(egui::Order::Foreground)
                .pivot(Align2::CENTER_BOTTOM)
                .fixed_pos(anchor)
                .constrain_to(screen.shrink(4.0))
                .show(ctx, |ui| {
                    ctxmenu::panel(ui, |ui| match idx {
                        Some(i) if items[i].key == crate::trash::KEY => trash_menu(ui, self.trash, &mut out.actions),
                        Some(i) => with_no_confirm(item_menu(ui, &items[i], &mut out.actions)),
                        None => with_no_confirm(dock_menu(ui, &mut out.actions)),
                    })
                });
            let (done, open_settings, confirm) = area.inner;
            let menu_rect = area.response.rect;
            if cfg.blur {
                out.blur.push((menu_rect, 8.0));
            }
            // bấm ra ngoài menu (trong phần trong suốt của surface) thì đóng
            let clicked_outside = ctx.input(|i| i.pointer.any_pressed())
                && pointer.is_some_and(|p| !menu_rect.contains(p) && !egui::Popup::is_any_open(ctx) || pointer.is_none())
                && self.menu_opened.is_some_and(|t| now - t > Duration::from_millis(150));
            let sub_open = egui::Popup::is_any_open(ctx);
            let outside_hover = pointer.is_none_or(|p| !menu_rect.expand(24.0).contains(p)) && !sub_open;
            if done || clicked_outside {
                self.menu = None;
            } else if outside_hover {
                // con trỏ rời surface (không còn sự kiện chuột): đóng sau một lúc
                let t = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::unique("menu_away"), || now));
                if pointer.is_none() && now - t > Duration::from_millis(1200) {
                    self.menu = None;
                } else {
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
            } else {
                ctx.data_mut(|d| d.remove::<Instant>(Id::unique("menu_away")));
            }
            if open_settings {
                self.menu = Some(Menu::Settings);
                self.menu_opened = Some(now);
            }
            if confirm {
                self.menu = Some(Menu::ConfirmTrash);
                self.menu_opened = Some(now);
            }
            if self.menu.is_none() {
                ctx.data_mut(|d| d.remove::<Instant>(Id::unique("menu_away")));
                ctx.request_repaint();
            }
        }
        out
    }
}

/// Icon của app: `icon` (tên trong icon theme hoặc đường dẫn), rồi `key` (desktop ID / app_id),
/// không có thì icon chung của w11ui.
pub fn paint_icon(ctx: &egui::Context, painter: &egui::Painter, r: Rect, icon: Option<&str>, key: &str, tex_px: u32, dark: bool) {
    let names = icon.into_iter().chain(std::iter::once(key.trim_end_matches(".desktop")));
    for name in names {
        let lower = name.to_lowercase();
        let Some(uri) = w11ui::xdg::icon_uri_ready(name).or_else(|| w11ui::xdg::icon_uri_ready(&lower)) else { continue };
        match paint_uri(ctx, painter, r, &uri, tex_px, Color32::WHITE) {
            Some(true) => return,
            Some(false) => continue,
            None => return,
        }
    }
    // icon chung: ô bo góc màu xanh với hình "ứng dụng"
    let bg = icons::tone_blue(dark);
    let rr = r.shrink(r.width() * 0.08);
    painter.rect_filled(rr, CornerRadius::same((rr.width() * 0.22) as u8), bg);
    icons::paint(painter, rr.shrink(rr.width() * 0.25), Icon::Apps, Color32::WHITE);
}

/// Khung sau mỗi icon (cả nút Start): nền mờ, viền mảnh, đúng hình tấm nền của icon Start (vuông
/// bo góc r40/208) và to hơn nó 1 điểm mỗi bên. Icon có tấm nền như vậy che kín, chỉ lộ viền 1
/// điểm; icon khác kiểu (tròn, hình tự do) đứng trên nền này nên vẫn cùng một bộ. Cỡ tấm nền lấy
/// đúng như icon Start được vẽ (bỏ viền trong suốt, cân theo diện tích) nên theo sát mọi cỡ icon.
pub fn plate_tile(ctx: &egui::Context, ir: Rect, tex_px: u32, col: &tokens::Colors, cfg: &Config) -> egui::Shape {
    let (r, radius) = plate_frame(ctx, ir, tex_px);
    if cfg.style == Style::Glass {
        let dark = ctx.global_style().visuals.dark_mode;
        return glass::shape(r, radius, &Glass { dark, tint: if dark { 0.18 } else { 0.30 }, pointer: None, strength: 0.7 });
    }
    egui::Shape::Rect(egui::epaint::RectShape::new(r, CornerRadius::same(radius.round() as u8), col.subtle_hover, Stroke::new(1.0, col.stroke_hairline), StrokeKind::Inside))
}

/// Khung của icon trong ô `ir`: hình chữ nhật và bán kính bo góc (như tấm nền icon Start, to hơn
/// nó 1 điểm mỗi bên).
pub fn plate_frame(ctx: &egui::Context, ir: Rect, tex_px: u32) -> (Rect, f32) {
    let plate = Rect::from_center_size(ir.center(), ir.size() * plate_scale(ctx, tex_px));
    (plate.expand(1.0), plate.width().min(plate.height()) * 40.0 / 208.0 + 1.0)
}

/// Nền tô khi trỏ vào icon: đúng hình khung icon, rộng hơn `HL_PAD` mỗi bên, bo góc đồng tâm.
const HL_PAD: f32 = 4.0;
fn highlight_shape(ctx: &egui::Context, ir: Rect, tex_px: u32, fill: Color32) -> egui::epaint::RectShape {
    let (r, radius) = plate_frame(ctx, ir, tex_px);
    egui::epaint::RectShape::filled(r.expand(HL_PAD), CornerRadius::same((radius + HL_PAD).round() as u8), fill)
}

/// Cỡ tấm nền icon Start so với ô icon (như `paint_uri` cân nó). Không icon nào vẽ to hơn cỡ này,
/// để icon hình tròn hay hình tự do (độ phủ thấp, được phóng to) không lẹm ra ngoài khung.
fn plate_scale(ctx: &egui::Context, tex_px: u32) -> f32 {
    (0.80 / plate_coverage(ctx, tex_px).max(0.05)).sqrt().clamp(0.90, 1.06)
}

/// Độ phủ của tấm nền icon Start (vuông bo góc r40/208 ≈ 0.97).
fn plate_coverage(ctx: &egui::Context, tex_px: u32) -> f32 {
    ctx.include_bytes(start::URI, include_bytes!("../assets/start.svg"));
    let hint = egui::SizeHint::Size { width: tex_px, height: tex_px, maintain_aspect_ratio: true };
    trim_of(ctx, start::URI, hint).1
}

/// Khe giữa khung và icon khác kiểu tấm nền (tròn, hình tự do, vuông góc nhọn…), mỗi bên.
const PLATE_GAP: f32 = 2.0;

/// Vẽ ảnh `uri` vào `r` như icon app (bỏ viền trong suốt, cân cỡ theo diện tích nhìn thấy).
/// `Some(true)`: đã vẽ; `None`: đang nạp; `Some(false)`: không nạp được.
pub fn paint_uri(ctx: &egui::Context, painter: &egui::Painter, r: Rect, uri: &str, tex_px: u32, tint: Color32) -> Option<bool> {
    let hint = egui::SizeHint::Size { width: tex_px, height: tex_px, maintain_aspect_ratio: true };
    let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    match ctx.try_load_texture(uri, opts, hint) {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            // bỏ viền trong suốt của ảnh, rồi cân cỡ theo diện tích nhìn thấy: icon nào trông
            // cũng to bằng nhau (như macOS chuẩn hoá icon), giữ tỉ lệ ảnh
            let (uv, coverage) = trim_of(ctx, uri, hint);
            let s = texture.size * uv.size();
            // không to hơn tấm nền icon Start: icon nào cũng nằm gọn trong khung
            let ps = plate_scale(ctx, tex_px);
            let mut f = (0.80 / coverage.max(0.05)).sqrt().clamp(0.90, 1.06).min(ps);
            // ô vuông thì giữ tỉ lệ ảnh; ô bị bẹp (icon nảy chạm đất) thì ảnh bẹp theo
            let m = s.x.max(s.y);
            // icon cùng kiểu tấm nền (vuông, bo góc như nó) phủ kín khung; icon khác kiểu thì
            // chừa khe PLATE_GAP tới khung, không sát mép mà cũng không lẹm ra
            let same_shape = (s.x - s.y).abs() <= 0.04 * m && (coverage - plate_coverage(ctx, tex_px)).abs() <= 0.02;
            if !same_shape {
                let side = r.width().min(r.height()).max(1.0);
                f = f.min((ps - 2.0 * PLATE_GAP / side).max(0.5));
            }
            let ir = Rect::from_center_size(r.center(), vec2(s.x * r.width() * f / m, s.y * r.height() * f / m));
            painter.image(texture.id, ir, uv, tint);
            Some(true)
        }
        Ok(egui::load::TexturePoll::Pending { .. }) => None,
        Err(_) => Some(false),
    }
}

/// Phần có hình của icon (toạ độ uv, bỏ viền trong suốt) và độ phủ của nó (tỉ lệ điểm ảnh không
/// trong suốt trong phần đó: ô vuông kín ≈ 1, hình tròn ≈ 0.79). Tính một lần cho mỗi ảnh.
fn trim_of(ctx: &egui::Context, uri: &str, hint: egui::SizeHint) -> (Rect, f32) {
    let id = Id::unique(("wdock-trim", uri));
    if let Some(v) = ctx.data(|d| d.get_temp::<(Rect, f32)>(id)) {
        return v;
    }
    let full = (Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), 0.80);
    let Ok(egui::load::ImagePoll::Ready { image }) = ctx.try_load_image(uri, hint) else { return full };
    let [w, h] = image.resolution();
    let px = image.pixels();
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
    for y in 0..h {
        for x in 0..w {
            if px[y * w + x].a() > 24 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                n += 1;
            }
        }
    }
    let v = if n == 0 {
        full
    } else {
        let (bw, bh) = (x1 + 1 - x0, y1 + 1 - y0);
        let uv = Rect::from_min_max(pos2(x0 as f32 / w as f32, y0 as f32 / h as f32), pos2((x1 + 1) as f32 / w as f32, (y1 + 1) as f32 / h as f32));
        (uv, n as f32 / (bw * bh) as f32)
    };
    ctx.data_mut(|d| d.insert_temp(id, v));
    v
}

/// Khung xem trước các cửa sổ của một app, neo ở giữa-dưới tại `anchor`. Trả ô của khung và việc
/// người dùng chọn (kích hoạt / đóng cửa sổ).
fn preview_panel(
    ctx: &egui::Context,
    anchor: Pos2,
    screen: Rect,
    it: &Item,
    thumbs: &HashMap<u64, egui::TextureHandle>,
    dark: bool,
    col: &tokens::Colors,
    cfg: &Config,
) -> (Rect, Vec<Action>) {
    const THUMB: egui::Vec2 = egui::Vec2::new(216.0, 132.0);
    const PAD: f32 = 8.0;
    const TITLE_H: f32 = 30.0;
    let wins: Vec<&WinInfo> = it.windows.iter().take(6).collect();
    let card = vec2(THUMB.x + 2.0 * PAD, TITLE_H + THUMB.y + PAD);
    let gap = 4.0;
    let size = vec2(wins.len() as f32 * card.x + (wins.len() as f32 - 1.0) * gap + 2.0 * PAD, card.y + 2.0 * PAD);
    let mut rect = Rect::from_min_size(pos2(anchor.x - size.x / 2.0, anchor.y - size.y), size);
    let clip = screen.shrink(8.0);
    if rect.left() < clip.left() {
        rect = rect.translate(vec2(clip.left() - rect.left(), 0.0));
    }
    if rect.right() > clip.right() {
        rect = rect.translate(vec2(clip.right() - rect.right(), 0.0));
    }
    let mut acts = vec![];
    let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("preview"));
    let painter = ctx.layer_painter(layer);
    let ui = egui::Ui::new(ctx.clone(), Id::unique("preview_ui"), egui::UiBuilder::new().layer_id(layer).max_rect(rect));
    // cùng nền / độ trong / kiểu làm mờ với thanh dock (không đặc và nặng hơn thanh), bóng nhẹ
    let shadow = egui::Shadow { offset: [0, 2], blur: 14, spread: 0, color: Color32::from_black_alpha(if dark { 60 } else { 24 }) };
    painter.add(shadow.as_shape(rect, CornerRadius::same(12)));
    paint_glass(&painter, rect, 12.0, dark, col, cfg);
    let font = FontId::proportional(tokens::TEXT_SMALL);
    let tex_px = (16.0 * ctx.pixels_per_point()).ceil() as u32;
    for (n, w) in wins.iter().enumerate() {
        let c = Rect::from_min_size(rect.min + vec2(PAD + n as f32 * (card.x + gap), PAD), card);
        let resp = ui.interact(c, Id::unique(("pv", w.key)), Sense::click());
        if resp.hovered() || w.active {
            painter.rect_filled(c, CornerRadius::same(8), if resp.hovered() { col.subtle_hover } else { col.subtle_pressed });
        }
        // hàng tiêu đề: icon app, tên cửa sổ, nút đóng
        let ir = Rect::from_center_size(pos2(c.left() + PAD + 8.0, c.top() + TITLE_H / 2.0), vec2(16.0, 16.0));
        paint_icon(ctx, &painter, ir, it.icon.as_deref(), &it.key, tex_px, dark);
        let xb = Rect::from_center_size(pos2(c.right() - PAD - 10.0, c.top() + TITLE_H / 2.0), vec2(24.0, 24.0));
        let title = if w.title.is_empty() { it.name.as_str() } else { w.title.as_str() };
        let tw = xb.left() - ir.right() - 12.0;
        let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), font.clone(), col.text_primary);
        job.wrap.max_width = tw;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let g = ctx.fonts_mut(|f| f.layout_job(job));
        painter.galley(pos2(ir.right() + 8.0, c.top() + (TITLE_H - g.size().y) / 2.0), g, col.text_primary);
        let xresp = ui.interact(xb, Id::unique(("pvx", w.key)), Sense::click());
        if resp.hovered() || xresp.hovered() {
            if xresp.hovered() {
                painter.rect_filled(xb, CornerRadius::same(4), col.danger);
            }
            icons::paint(&painter, xb.shrink(7.0), Icon::Close, if xresp.hovered() { Color32::WHITE } else { col.text_primary });
        }
        // ảnh
        let tb = Rect::from_min_size(pos2(c.left() + PAD, c.top() + TITLE_H), THUMB);
        match thumbs.get(&w.key) {
            Some(t) => {
                let s = t.resolution_vec2();
                let k = (tb.width() / s.x).min(tb.height() / s.y);
                let r = Rect::from_center_size(tb.center(), s * k);
                painter.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                // chưa có ảnh (hoặc compositor không cho): icon lớn của app
                painter.rect_filled(tb, CornerRadius::same(6), col.subtle_hover);
                let big = Rect::from_center_size(tb.center(), vec2(48.0, 48.0));
                paint_icon(ctx, &painter, big, it.icon.as_deref(), &it.key, (48.0 * ctx.pixels_per_point()).ceil() as u32, dark);
                if w.minimized {
                    painter.text(pos2(tb.center().x, tb.bottom() - 12.0), Align2::CENTER_CENTER, "—", font.clone(), col.text_secondary);
                }
            }
        }
        if xresp.clicked() {
            acts.push(Action::Close(w.key));
        } else if resp.clicked() {
            acts.push(Action::Activate(w.key));
        } else if resp.middle_clicked() {
            acts.push(Action::Close(w.key));
        }
    }
    (rect, acts)
}

/// Nền "kính" của thanh và các khung nổi: màu nền theo độ đục trong cấu hình, viền mảnh, và một
/// viền trong đậm hơn khi có làm mờ: nó phủ dải sát mép, nơi ranh giới vùng làm mờ (ghép từ các
/// hình chữ nhật nên thành bậc thang) lộ ra qua nền trong suốt.
pub fn paint_glass(painter: &egui::Painter, r: Rect, rad: f32, dark: bool, col: &tokens::Colors, cfg: &Config) {
    let tone = |a: f32| {
        let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        if dark { Color32::from_rgba_unmultiplied(30, 30, 30, a) } else { Color32::from_rgba_unmultiplied(243, 243, 243, a) }
    };
    if cfg.style == Style::Glass {
        let pointer = painter.ctx().input(|i| i.pointer.hover_pos());
        painter.add(glass::shape(r, rad, &Glass { dark, tint: cfg.opacity * 0.45, pointer, strength: 1.0 }));
        return;
    }
    let radius = CornerRadius::same(rad.round() as u8);
    painter.rect_filled(r, radius, tone(cfg.opacity));
    if cfg.blur && cfg.opacity < 0.98 {
        painter.rect_stroke(r.shrink(1.0), CornerRadius::same((rad - 1.0).max(0.0).round() as u8), Stroke::new(2.0, tone(cfg.opacity + 0.22)), StrokeKind::Middle);
    }
    painter.rect_stroke(r, radius, Stroke::new(1.0, col.stroke_hairline), StrokeKind::Inside);
}

/// Tooltip trên ô `cell`, đáy cách mức `top` (đỉnh icon phóng to hết cỡ, hay đỉnh ô) 10 điểm.
fn tooltip(painter: &egui::Painter, cell: Rect, top: f32, text: &str, dark: bool, col: &tokens::Colors, cfg: &Config) {
    let font = FontId::proportional(tokens::TEXT_SMALL);
    let galley = painter.layout(text.to_string(), font, col.text_primary, 420.0);
    let size = galley.size() + vec2(16.0, 10.0);
    let mut r = Rect::from_center_size(pos2(cell.center().x, top.min(cell.top()) - 10.0 - size.y / 2.0), size);
    let clip = painter.clip_rect().shrink(4.0);
    if r.left() < clip.left() {
        r = r.translate(vec2(clip.left() - r.left(), 0.0));
    }
    if r.right() > clip.right() {
        r = r.translate(vec2(clip.right() - r.right(), 0.0));
    }
    let radius = CornerRadius::same(tokens::RADIUS_MD as u8);
    painter.add(tokens::shadow_tooltip(dark).as_shape(r, radius));
    if cfg.style == Style::Glass {
        painter.add(glass::shape(r, tokens::RADIUS_MD, &Glass { dark, tint: popup_tint(cfg), pointer: None, strength: 0.8 }));
    } else {
        let fill = if dark { Color32::from_gray(44) } else { Color32::from_gray(249) };
        painter.rect(r, radius, fill, Stroke::new(1.0, col.stroke_hairline), StrokeKind::Inside);
    }
    painter.galley(r.min + vec2(8.0, 5.0), galley, col.text_primary);
}

/// Menu của một ô. Trả (đã chọn một mục, mở bảng cài đặt).
fn item_menu(ui: &mut egui::Ui, it: &Item, acts: &mut Vec<Action>) -> (bool, bool) {
    let mut done = false;
    if !it.windows.is_empty() {
        for w in it.windows.iter().take(12) {
            let title = if w.title.is_empty() { it.name.as_str() } else { w.title.as_str() };
            let title: String = if title.chars().count() > 48 { title.chars().take(46).chain("…".chars()).collect() } else { title.to_string() };
            let icon = if w.active { Some(Icon::Check) } else if w.minimized { Some(Icon::Minimize) } else { None };
            if ctxmenu::item(ui, icon, &title, "", true).clicked() {
                acts.push(Action::Activate(w.key));
                done = true;
            }
        }
        ctxmenu::separator(ui);
    }
    if let Some(app) = &it.app {
        // việc riêng của app (Actions= trong desktop file), như mục "Tasks" của jump list
        // trừ "new-window": mục "Cửa sổ mới" của dock bên dưới đã làm việc đó (và dùng nó)
        let tasks: Vec<&Task> = it.actions.iter().filter(|t| t.id != NEW_WINDOW_ACTION).take(12).collect();
        for t in &tasks {
            // icon theo màu thật (của action, không có thì của app), không phải icon nét của menu
            let icon = t.icon.as_deref().or(it.icon.as_deref());
            let paint = |ui: &egui::Ui, r: Rect, _: Color32| {
                let px = (r.width() * ui.ctx().pixels_per_point()).ceil() as u32;
                paint_icon(ui.ctx(), ui.painter(), r, icon, &it.key, px, ui.visuals().dark_mode);
            };
            if ctxmenu::row(ui, Some(&paint), &t.name, "", true, false, false).clicked() {
                acts.push(Action::LaunchAction(app.clone(), t.id.clone()));
                done = true;
            }
        }
        if !tasks.is_empty() {
            ctxmenu::separator(ui);
        }
        let label = if it.windows.is_empty() { t!("dock.open") } else { t!("dock.new_window") };
        if ctxmenu::item(ui, Some(Icon::Open), &format!("{label}: {}", it.name), "", true).clicked() {
            // app có cửa sổ mà chạy lại không kèm gì thì nhiều app chỉ mở tab / gọi cửa sổ cũ lên
            let new_window = !it.windows.is_empty() && it.actions.iter().any(|t| t.id == NEW_WINDOW_ACTION);
            acts.push(if new_window { Action::LaunchAction(app.clone(), NEW_WINDOW_ACTION.into()) } else { Action::Launch(app.clone()) });
            done = true;
        }
        let (text, a) = if it.pinned { (t!("dock.unpin"), Action::Unpin(app.clone())) } else { (t!("dock.pin"), Action::Pin(app.clone())) };
        if ctxmenu::item(ui, Some(Icon::Pin), &text, "", true).clicked() {
            acts.push(a);
            done = true;
        }
    }
    match it.windows.as_slice() {
        [] => {}
        [w] => {
            if ctxmenu::item(ui, Some(Icon::Close), &t!("dock.close"), "", true).clicked() {
                acts.push(Action::Close(w.key));
                done = true;
            }
        }
        ws => {
            if ctxmenu::item(ui, Some(Icon::Close), &t!("dock.close_all"), "", true).clicked() {
                acts.extend(ws.iter().map(|w| Action::Close(w.key)));
                done = true;
            }
        }
    }
    ctxmenu::separator(ui);
    if ctxmenu::item(ui, Some(Icon::Settings), &t!("dock.settings"), "", true).clicked() {
        return (true, true);
    }
    (done, false)
}

fn with_no_confirm((done, settings): (bool, bool)) -> (bool, bool, bool) {
    (done, settings, false)
}

/// Menu của ô thùng rác. Trả (đã chọn một mục, mở bảng cài đặt, hỏi lại trước khi dọn sạch).
fn trash_menu(ui: &mut egui::Ui, count: usize, acts: &mut Vec<Action>) -> (bool, bool, bool) {
    if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.open_trash"), "", true).clicked() {
        acts.push(Action::Click(crate::trash::KEY.into()));
        return (true, false, false);
    }
    if ctxmenu::item(ui, Some(Icon::Trash), &t!("dock.empty_trash"), "", count > 0).clicked() {
        return (true, false, true);
    }
    ctxmenu::separator(ui);
    if ctxmenu::item(ui, Some(Icon::Settings), &t!("dock.settings"), "", true).clicked() {
        return (true, true, false);
    }
    (false, false, false)
}

/// Hộp thoại hỏi lại trước khi dọn sạch thùng rác: xoá hẳn, không lấy lại được. Nút mặc định
/// (được chọn sẵn) là Huỷ. Trả `Some(true)` = xoá, `Some(false)` = huỷ.
fn confirm_trash(ui: &mut egui::Ui, count: usize, dark: bool, col: &tokens::Colors, cfg: &Config) -> Option<bool> {
    let glass = cfg.style == crate::config::Style::Glass;
    let slot = ui.painter().add(egui::Shape::Noop);
    let fill = if dark { Color32::from_rgba_unmultiplied(32, 32, 32, 245) } else { Color32::from_rgba_unmultiplied(243, 243, 243, 248) };
    let mut frame = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, col.stroke_hairline))
        .corner_radius(CornerRadius::same(8))
        .shadow(tokens::shadow_flyout(dark))
        .inner_margin(egui::Margin::same(24));
    if glass {
        frame = frame.fill(Color32::TRANSPARENT).stroke(Stroke::NONE).shadow(egui::Shadow::NONE);
    }
    let mut answer = None;
    let fr = frame.show(ui, |ui| {
        ui.set_width(380.0);
        ui.label(egui::RichText::new(t!("dock.empty_trash_title")).font(FontId::new(tokens::TEXT_SUBTITLE, w11ui::style::bold())).color(col.text_primary));
        ui.add_space(12.0);
        ui.label(egui::RichText::new(t!("dock.empty_trash_body", n = count)).color(col.text_primary));
        ui.add_space(24.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let cancel = ui.add(w11ui::button::standard(t!("dock.cancel")).dialog());
            if cancel.clicked() {
                answer = Some(false);
            }
            ui.add_space(8.0);
            if ui.add(w11ui::button::danger(t!("dock.empty_trash_yes")).dialog()).clicked() {
                answer = Some(true);
            }
            // nút Huỷ được chọn sẵn: Enter / Space không lỡ tay xoá
            if ui.ctx().memory(|m| m.focused().is_none()) {
                cancel.request_focus();
            }
        });
    });
    if glass {
        popup_glass(ui.painter(), slot, fr.response.rect, 8.0, dark, cfg);
    }
    answer
}

/// Menu của dock (chuột phải lên chỗ trống). Trả (đã chọn một mục, mở bảng cài đặt).
fn dock_menu(ui: &mut egui::Ui, acts: &mut Vec<Action>) -> (bool, bool) {
    if ctxmenu::item(ui, Some(Icon::Settings), &t!("dock.settings"), "", true).clicked() {
        return (true, true);
    }
    ctxmenu::separator(ui);
    if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.edit_config"), "", true).clicked() {
        acts.push(Action::EditConfig);
        return (true, false);
    }
    if ctxmenu::item(ui, Some(Icon::Close), &t!("dock.quit"), "", true).clicked() {
        acts.push(Action::Quit);
        return (true, false);
    }
    (false, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(k: &str) -> Item {
        Item { key: k.into(), app: None, name: k.into(), icon: None, pinned: true, actions: vec![], windows: vec![] }
    }

    /// Rê chuột ngang qua dock từng điểm một, ghi lại vị trí các ô mỗi khung hình.
    #[test]
    fn hover_is_smooth() {
        let ctx = egui::Context::default();
        let mut dock = Dock::new();
        let mut cfg = Config::default();
        let items: Vec<Item> = (0..8).map(|i| item(&format!("a{i}"))).collect();
        let (w, h) = (1600.0, 500.0);
        let mut t = 0.0;
        let mut prev: Option<Vec<f32>> = None;
        let mut worst = (0.0f32, 0.0f32);
        let y = h - cfg.margin - 20.0;
        for step in 0..900 {
            let x = 400.0 + step as f32;
            t += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
                time: Some(t),
                events: vec![egui::Event::PointerMoved(pos2(x, y))],
                ..Default::default()
            };
            let mut cells = vec![];
            let mut o = ctx.run_ui(raw, |ui| {
                let f = dock.ui(ui.ctx(), &mut cfg, &items, &[], &HashMap::new());
                cells = f.debug_cells.clone();
            });
            o.textures_delta.clear();
            let xs: Vec<f32> = cells.iter().map(|r| r.center().x).collect();
            if let Some(p) = &prev {
                if step > 20 {
                    for (a, b) in p.iter().zip(&xs) {
                        if (a - b).abs() > worst.0 {
                            worst = ((a - b).abs(), x);
                        }
                    }
                }
            }
            prev = Some(xs);
        }
        eprintln!("bước nhảy lớn nhất của tâm một ô khi chuột đi 1 điểm: {:.2} (tại x = {})", worst.0, worst.1);
        // các ô dạt ra theo icon phóng to nhưng trôi mượt: chuột đi 1 điểm thì không ô nào nhảy cóc
        assert!(worst.0 < 3.0, "ô nhảy cóc: {worst:?}");
    }
}

/// Độ đục nền của khung nổi có chữ (menu Start, cài đặt, tooltip) kiểu kính: trong hơn khi có làm
/// mờ phía sau, không thì gần đặc để chữ đọc được.
pub fn popup_tint(cfg: &Config) -> f32 {
    if cfg.blur { 0.72 } else { 0.90 }
}

/// Nền kính cho một khung nổi (bóng + mặt kính), đặt vào chỗ `slot` đã giữ trước nội dung.
pub fn popup_glass(painter: &egui::Painter, slot: egui::layers::ShapeIdx, r: Rect, rad: f32, dark: bool, cfg: &Config) {
    let shadow = tokens::shadow_flyout(dark).as_shape(r, CornerRadius::same(rad.round() as u8));
    let pointer = painter.ctx().input(|i| i.pointer.hover_pos());
    let g = glass::shape(r, rad, &Glass { dark, tint: popup_tint(cfg), pointer, strength: 0.8 });
    painter.set(slot, egui::Shape::Vec(vec![shadow.into(), g]));
}
