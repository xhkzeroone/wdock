//! Nền ảnh của Start screen: hình nền desktop đang dùng (Plasma: `plasma-org.kde.plasma.desktop-appletsrc`;
//! GNOME: `gsettings`), hoặc một ảnh tự chọn. Ảnh phủ kín màn hình (cắt, không méo), dưới một lớp
//! phủ mỏng để chữ và tile trên nó luôn đọc được.

use std::path::{Path, PathBuf};

use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

use egui::{pos2, Color32, Rect, TextureHandle, TextureId};

/// `file:///a%20b.jpg` → `/a b.jpg`; đường dẫn thường giữ nguyên.
fn from_uri(s: &str) -> PathBuf {
    let s = s.trim().trim_matches(|c| c == '\'' || c == '"');
    let Some(rest) = s.strip_prefix("file://") else { return PathBuf::from(s) };
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp" | "avif" | "tif" | "tiff" | "svg" | "gif")
    })
}

/// Số điểm ảnh theo tên `1920x1080.png` của gói hình nền (0 nếu tên không nói).
fn pixels(p: &Path) -> u64 {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    stem.split_once('x').and_then(|(w, h)| Some(w.parse::<u64>().ok()? * h.parse::<u64>().ok()?)).unwrap_or(0)
}

/// Ảnh dùng được: chính file, hoặc ảnh lớn nhất của một gói hình nền
/// (`<gói>/contents/images[_dark]/<W>x<H>.<ext>`).
pub fn resolve(p: &Path, dark: bool) -> Option<PathBuf> {
    if p.as_os_str().is_empty() {
        return None;
    }
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    if !p.is_dir() {
        return None;
    }
    let dirs: &[&str] = if dark { &["contents/images_dark", "contents/images"] } else { &["contents/images"] };
    for d in dirs {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p.join(d)).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| is_image(f)).collect();
        v.sort_by_key(|f| std::cmp::Reverse((pixels(f), std::fs::metadata(f).map_or(0, |m| m.len()))));
        if let Some(f) = v.into_iter().next() {
            return Some(f);
        }
    }
    None
}

/// `Image=` của containment desktop trong cấu hình Plasma; màn hình đầu (`lastScreen=0`) trước.
fn plasma_image(text: &str) -> Option<String> {
    let mut found: Vec<(bool, String)> = vec![];
    let mut cont = String::new();
    let mut in_image = false;
    let mut screens: Vec<(String, u32)> = vec![];
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            // [Containments][267] hay [Containments][267][Wallpaper][org.kde.image][General]
            let parts: Vec<&str> = l.trim_start_matches('[').trim_end_matches(']').split("][").collect();
            cont = if parts.first() == Some(&"Containments") { parts.get(1).unwrap_or(&"").to_string() } else { String::new() };
            in_image = parts.len() == 5 && parts[2] == "Wallpaper" && parts[3] == "org.kde.image" && parts[4] == "General";
            continue;
        }
        if let Some(v) = l.strip_prefix("lastScreen=") {
            if let Ok(n) = v.trim().parse() {
                screens.push((cont.clone(), n));
            }
        }
        if in_image {
            if let Some(v) = l.strip_prefix("Image=") {
                found.push((false, format!("{cont}\u{0}{v}")));
            }
        }
    }
    for f in &mut found {
        let c = f.1.split('\u{0}').next().unwrap_or("");
        f.0 = screens.iter().any(|(s, n)| s == c && *n == 0);
    }
    found.sort_by_key(|f| !f.0);
    found.into_iter().next().map(|(_, s)| s.split('\u{0}').nth(1).unwrap_or("").to_string())
}

fn gnome(dark: bool) -> Option<PathBuf> {
    let key = if dark { "picture-uri-dark" } else { "picture-uri" };
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.background", key]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let p = from_uri(&s);
    (out.status.success() && !p.as_os_str().is_empty()).then_some(p)
}

/// Hình nền desktop đang dùng.
pub fn current(dark: bool) -> Option<PathBuf> {
    let kde = std::fs::read_to_string(w11ui::xdg::config_home().join("plasma-org.kde.plasma.desktop-appletsrc")).ok().and_then(|t| plasma_image(&t));
    if let Some(p) = kde.and_then(|s| resolve(&from_uri(&s), dark)) {
        return Some(p);
    }
    let on_gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME") || d.contains("Unity") || d.contains("Cinnamon"));
    if on_gnome {
        return gnome(dark).or_else(|| gnome(false)).and_then(|p| resolve(&p, dark));
    }
    None
}

/// Phần `uv` của ảnh tỉ lệ `ta` (rộng / cao) phủ kín ô tỉ lệ `ra` (cắt ở giữa).
fn cover_uv(ta: f32, ra: f32) -> Rect {
    if ta > ra {
        let u = ra / ta;
        Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0))
    } else {
        let v = ta / ra;
        Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0))
    }
}

/// Bản nhỏ đã làm mờ của ảnh nền, cho tile kính mờ: tile vẽ đúng phần ảnh nằm sau nó.
struct FrostState {
    path: PathBuf,
    tex: Option<TextureHandle>,
    pending: Option<Receiver<Option<egui::ColorImage>>>,
}

static FROST: Mutex<Option<FrostState>> = Mutex::new(None);
/// Cạnh dài của bản mờ, và độ mờ (sigma, điểm ảnh của bản nhỏ): trên màn 1920 ≈ 30 điểm như Acrylic.
const FROST_SIDE: u32 = 320;
const FROST_SIGMA: f32 = 5.0;

fn make_frost(p: &Path) -> Option<egui::ColorImage> {
    let img = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = img.thumbnail(FROST_SIDE, FROST_SIDE).to_rgba8();
    let b = image::imageops::blur(&small, FROST_SIGMA);
    Some(egui::ColorImage::from_rgba_unmultiplied([b.width() as usize, b.height() as usize], b.as_raw()))
}

/// Bản mờ của ảnh `p` và phần `uv` của nó nằm sau ô `screen` (như ảnh nền phủ kín). Lần đầu
/// làm trên một luồng riêng (`None` cho tới khi xong).
pub fn frost(ctx: &egui::Context, p: &Path, screen: Rect) -> Option<(TextureId, Rect)> {
    let mut g = FROST.lock().ok()?;
    if g.as_ref().is_none_or(|f| f.path != p) {
        let (tx, rx) = channel();
        let (path, ctx2) = (p.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(make_frost(&path));
            ctx2.request_repaint();
        });
        *g = Some(FrostState { path: p.to_path_buf(), tex: None, pending: Some(rx) });
    }
    let f = g.as_mut()?;
    if let Some(rx) = &f.pending {
        if let Ok(img) = rx.try_recv() {
            f.tex = img.map(|i| ctx.load_texture("wdock-frost", i, egui::TextureOptions::LINEAR));
            f.pending = None;
        }
    }
    let t = f.tex.as_ref()?;
    let [w, h] = t.resolution();
    Some((t.id(), cover_uv(w as f32 / h.max(1) as f32, screen.width() / screen.height().max(1.0))))
}

/// Lớp phủ trên ảnh nền.
pub fn veil(dark: bool) -> Color32 {
    if dark { Color32::from_black_alpha(140) } else { Color32::from_white_alpha(150) }
}

pub fn uri(p: &Path) -> String {
    format!("file://{}", p.display())
}

/// Vẽ ảnh `p` phủ kín `r` với độ hiện `alpha`, rồi lớp phủ mỏng. `false` nếu ảnh chưa nạp xong
/// hoặc không đọc được (vẽ nền màu thay).
pub fn paint(ctx: &egui::Context, painter: &egui::Painter, r: Rect, p: &Path, alpha: f32, dark: bool) -> bool {
    let px = (r.width().max(r.height()) * ctx.pixels_per_point()).ceil() as u32;
    let hint = egui::SizeHint::Size { width: px, height: px, maintain_aspect_ratio: true };
    let Ok(egui::load::TexturePoll::Ready { texture }) = ctx.try_load_texture(&uri(p), egui::TextureOptions::LINEAR, hint) else {
        return false;
    };
    let uv = cover_uv(texture.size.x / texture.size.y.max(1.0), r.width() / r.height().max(1.0));
    painter.add(egui::epaint::RectShape::filled(r, 0, Color32::WHITE.gamma_multiply(alpha)).with_texture(texture.id, uv));
    // lớp phủ: chữ text-primary / secondary của theme vẫn đọc được trên ảnh sáng lẫn tối
    painter.rect_filled(r, 0, veil(dark).gamma_multiply(alpha));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasma_first_screen() {
        let t = "[Containments][5]\nlastScreen=1\n\n[Containments][5][Wallpaper][org.kde.image][General]\nImage=file:///b.jpg\n\n\
                 [Containments][7]\nlastScreen=0\n\n[Containments][7][Wallpaper][org.kde.image][General]\nImage=file:///a%20b.jpg\n";
        let s = plasma_image(t).unwrap();
        assert_eq!(from_uri(&s), PathBuf::from("/a b.jpg"));
    }

    #[test]
    fn package_sizes() {
        assert_eq!(pixels(Path::new("/x/3840x2160.png")), 3840 * 2160);
        assert_eq!(pixels(Path::new("/x/screenshot.png")), 0);
    }
}
