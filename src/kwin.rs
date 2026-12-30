//! Hiệu ứng cửa sổ của KWin mà bảng cài đặt cho đổi:
//! - thu nhỏ: Magic Lamp (kiểu Genie của macOS, cửa sổ uốn cong rồi hút vào icon trên dock, nhờ
//!   dock báo vị trí icon qua `set_minimized_geometry`) hay Squash (mặc định của Plasma);
//! - mở/đóng app: Scale (mặc định), Glide, Fade hoặc tắt.
//!
//! Đổi ngay qua D-Bus (`org.kde.KWin /Effects`) và ghi vào `kwinrc` để lần đăng nhập sau vẫn giữ.

use zbus::blocking::Connection;

const GENIE: &str = "magiclamp";
const SQUASH: &str = "squash";
/// Các hiệu ứng mở/đóng cửa sổ; KWin chỉ nên bật một trong số này.
pub const OPEN_CLOSE: [&str; 3] = ["scale", "glide", "fade"];

fn call<R: serde::de::DeserializeOwned + zbus::zvariant::Type>(c: &Connection, method: &str, effect: &str) -> zbus::Result<R> {
    c.call_method(Some("org.kde.KWin"), "/Effects", Some("org.kde.kwin.Effects"), method, &(effect,))?.body().deserialize()
}

fn supported(c: &Connection, fx: &str) -> bool {
    call(c, "isEffectSupported", fx).unwrap_or(false)
}

/// `Some(bật Genie?)` khi đang chạy trên KWin có Magic Lamp; `None` ở compositor khác.
pub fn genie() -> Option<bool> {
    let c = Connection::session().ok()?;
    if !supported(&c, GENIE) {
        return None;
    }
    call(&c, "isEffectLoaded", GENIE).ok()
}

/// Bật Genie (tắt Squash) hoặc ngược lại.
pub fn set_genie(on: bool) {
    let (load, unload) = if on { (GENIE, SQUASH) } else { (SQUASH, GENIE) };
    apply(Some(load), &[unload]);
}

/// Hiệu ứng mở/đóng đang bật: `Some("scale" | "glide" | "fade")`, `Some("")` khi tắt hết,
/// `None` khi không chạy trên KWin.
pub fn open_close() -> Option<&'static str> {
    let c = Connection::session().ok()?;
    if !supported(&c, OPEN_CLOSE[0]) {
        return None;
    }
    Some(OPEN_CLOSE.into_iter().find(|fx| call(&c, "isEffectLoaded", fx).unwrap_or(false)).unwrap_or(""))
}

/// Bật một hiệu ứng mở/đóng (`""` là tắt) và tắt các hiệu ứng còn lại.
pub fn set_open_close(fx: &'static str) {
    let others: Vec<&str> = OPEN_CLOSE.into_iter().filter(|o| *o != fx).collect();
    apply((!fx.is_empty()).then_some(fx), &others);
}

/// Ghi kwinrc rồi nạp/gỡ hiệu ứng ngay; chạy nền để bảng cài đặt không khựng.
fn apply(load: Option<&'static str>, unload: &[&str]) {
    let unload: Vec<String> = unload.iter().map(|s| s.to_string()).collect();
    std::thread::spawn(move || {
        let set = |fx: &str, en: bool| {
            let _ = std::process::Command::new("kwriteconfig6")
                .args(["--file", "kwinrc", "--group", "Plugins", "--key", &format!("{fx}Enabled"), if en { "true" } else { "false" }])
                .status();
        };
        load.into_iter().for_each(|fx| set(fx, true));
        unload.iter().for_each(|fx| set(fx, false));
        if let Ok(c) = Connection::session() {
            // gỡ trước để không có lúc hai hiệu ứng mở/đóng cùng chạy
            for fx in &unload {
                let _ = call::<()>(&c, "unloadEffect", fx);
            }
            if let Some(fx) = load {
                let _ = call::<bool>(&c, "loadEffect", fx);
            }
        }
    });
}

/// Hệ số thời lượng animation chung của KDE (`kdeglobals [KDE] AnimationDurationFactor`):
/// 1 là mặc định, nhỏ hơn là nhanh hơn. `None` khi không có kreadconfig6 (không phải KDE).
pub fn anim_factor() -> Option<f32> {
    let out = std::process::Command::new("kreadconfig6")
        .args(["--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor", "--default", "1"])
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(1.0))
}

/// Ghi hệ số với `--notify`: KWin và các app Qt đổi ngay, không cần đăng nhập lại.
pub fn set_anim_factor(f: f32) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("kwriteconfig6")
            .args(["--notify", "--file", "kdeglobals", "--group", "KDE", "--key", "AnimationDurationFactor", &format!("{f}")])
            .status();
    });
}

/// Fall Apart: cửa sổ vỡ thành mảnh khi đóng; chạy cùng hiệu ứng mở/đóng (nó giữ phần đóng).
/// `None` khi không chạy trên KWin.
pub fn fall_apart() -> Option<bool> {
    let c = Connection::session().ok()?;
    if !supported(&c, "fallapart") {
        return None;
    }
    call(&c, "isEffectLoaded", "fallapart").ok()
}

pub fn set_fall_apart(on: bool) {
    if on { apply(Some("fallapart"), &[]) } else { apply(None, &["fallapart"]) }
}

/// Thời lượng mặc định của Magic Lamp khi kwinrc để 0.
pub const GENIE_DEFAULT_MS: u32 = 250;

/// Thời lượng gốc của Genie (ms, trước khi nhân hệ số tốc độ chung): `[Effect-magiclamp]
/// AnimationDuration`, 0 nghĩa là mặc định 250.
pub fn genie_ms() -> u32 {
    std::process::Command::new("kreadconfig6")
        .args(["--file", "kwinrc", "--group", "Effect-magiclamp", "--key", "AnimationDuration", "--default", "0"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(GENIE_DEFAULT_MS)
}

/// Ghi kwinrc rồi bảo KWin đọc lại cấu hình của Magic Lamp: đổi ngay.
pub fn set_genie_ms(ms: u32) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("kwriteconfig6")
            .args(["--file", "kwinrc", "--group", "Effect-magiclamp", "--key", "AnimationDuration", &ms.to_string()])
            .status();
        if let Ok(c) = Connection::session() {
            let _ = call::<()>(&c, "reconfigureEffect", GENIE);
        }
    });
}
