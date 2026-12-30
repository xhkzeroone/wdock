//! Hiệu ứng thu nhỏ cửa sổ của KWin: Magic Lamp (kiểu Genie của macOS, cửa sổ uốn cong rồi hút
//! vào icon trên dock, nhờ dock báo vị trí icon qua `set_minimized_geometry`) hay Squash (mặc
//! định của Plasma). Đổi ngay qua D-Bus (`org.kde.KWin /Effects`) và ghi vào `kwinrc` để lần đăng
//! nhập sau vẫn giữ.

use zbus::blocking::Connection;

const GENIE: &str = "magiclamp";
const SQUASH: &str = "squash";

fn call<R: serde::de::DeserializeOwned + zbus::zvariant::Type>(c: &Connection, method: &str, effect: &str) -> zbus::Result<R> {
    c.call_method(Some("org.kde.KWin"), "/Effects", Some("org.kde.kwin.Effects"), method, &(effect,))?.body().deserialize()
}

/// `Some(bật Genie?)` khi đang chạy trên KWin có Magic Lamp; `None` ở compositor khác.
pub fn genie() -> Option<bool> {
    let c = Connection::session().ok()?;
    let supported: bool = call(&c, "isEffectSupported", GENIE).ok()?;
    if !supported {
        return None;
    }
    call(&c, "isEffectLoaded", GENIE).ok()
}

/// Bật Genie (tắt Squash) hoặc ngược lại; chạy nền để bảng cài đặt không khựng.
pub fn set_genie(on: bool) {
    std::thread::spawn(move || {
        let (load, unload) = if on { (GENIE, SQUASH) } else { (SQUASH, GENIE) };
        for (fx, en) in [(load, true), (unload, false)] {
            let _ = std::process::Command::new("kwriteconfig6")
                .args(["--file", "kwinrc", "--group", "Plugins", "--key", &format!("{fx}Enabled"), if en { "true" } else { "false" }])
                .status();
        }
        if let Ok(c) = Connection::session() {
            let _ = call::<bool>(&c, "loadEffect", load);
            let _ = call::<()>(&c, "unloadEffect", unload);
        }
    });
}
