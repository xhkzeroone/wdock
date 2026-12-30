//! Ứng dụng đã cài (desktop entry) và việc tìm app của một cửa sổ theo `app_id` của nó.

use std::collections::HashMap;
use std::fs;
use std::os::unix::process::CommandExt;
use std::process::Command;

use w11ui::xdg::{AppDb, DesktopApp};

/// Danh sách app + bảng tra `app_id` của cửa sổ → desktop file ID.
pub struct Apps {
    db: AppDb,
    /// khoá đã viết thường → desktop file ID, theo thứ tự ưu tiên khi tra
    by_id: HashMap<String, String>,
    by_wmclass: HashMap<String, String>,
    by_last: HashMap<String, String>,
    by_exec: HashMap<String, String>,
}

fn startup_wm_class(app: &DesktopApp) -> Option<String> {
    let t = fs::read_to_string(&app.path).ok()?;
    let mut main = false;
    for l in t.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            main = l == "[Desktop Entry]";
        } else if main {
            if let Some(v) = l.strip_prefix("StartupWMClass=") {
                return Some(v.trim().to_lowercase());
            }
        }
    }
    None
}

fn exec_basename(exec: &str) -> Option<String> {
    // bỏ "env" và các gán biến "A=1" đứng trước chương trình
    let first = split_exec(exec).into_iter().find(|w| w != "env" && !(w.contains('=') && !w.starts_with('/')))?;
    let base = first.rsplit('/').next()?.to_lowercase();
    // "flatpak run …", "sh -c …": không nói lên app nào
    (!matches!(base.as_str(), "flatpak" | "sh" | "bash" | "snap")).then_some(base)
}

impl Apps {
    pub fn load() -> Apps {
        let db = AppDb::load();
        let mut by_id = HashMap::new();
        let mut by_wmclass = HashMap::new();
        let mut by_last = HashMap::new();
        let mut by_exec = HashMap::new();
        for app in db.all() {
            let stem = app.id.trim_end_matches(".desktop").to_lowercase();
            by_id.entry(stem.clone()).or_insert_with(|| app.id.clone());
            if let Some(w) = startup_wm_class(app) {
                by_wmclass.entry(w).or_insert_with(|| app.id.clone());
            }
            if let Some(last) = stem.rsplit('.').next() {
                by_last.entry(last.to_string()).or_insert_with(|| app.id.clone());
            }
            if let Some(b) = exec_basename(&app.exec) {
                by_exec.entry(b).or_insert_with(|| app.id.clone());
            }
        }
        Apps { db, by_id, by_wmclass, by_last, by_exec }
    }

    /// Mọi app hiện trong menu, cho menu Start.
    pub fn entries(&self, pinned: &[String]) -> Vec<crate::start::AppEntry> {
        self.db
            .all()
            .into_iter()
            .map(|a| crate::start::AppEntry {
                id: a.id.clone(),
                name: a.name.clone(),
                generic: a.generic_name.clone(),
                icon: a.icon.clone(),
                pinned: pinned.contains(&a.id),
            })
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<&DesktopApp> {
        self.db.get(id)
    }

    /// Desktop file ID của app mở cửa sổ có `app_id` này (Wayland app_id hoặc X11 WM_CLASS).
    pub fn find(&self, app_id: &str) -> Option<String> {
        let k = app_id.trim().trim_end_matches(".desktop").to_lowercase();
        if k.is_empty() {
            return None;
        }
        let last = k.rsplit('.').next().unwrap_or(&k);
        self.by_id
            .get(&k)
            .or_else(|| self.by_wmclass.get(&k))
            .or_else(|| self.by_last.get(&k))
            .or_else(|| self.by_id.get(last))
            .or_else(|| self.by_last.get(last))
            .or_else(|| self.by_exec.get(&k))
            .cloned()
    }
}

/// Tách dòng `Exec=` thành các từ (dấu nháy kép và `\` theo đặc tả desktop entry).
fn split_exec(exec: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut has = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                has = true;
            }
            '\\' if quoted => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Câu lệnh chạy app, không kèm file (bỏ các mã `%f %u …`).
fn argv(app: &DesktopApp) -> Vec<String> {
    let mut out = vec![];
    for w in split_exec(&app.exec) {
        match w.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%i" => {
                if let Some(i) = &app.icon {
                    out.push("--icon".into());
                    out.push(i.clone());
                }
            }
            "%c" => out.push(app.name.clone()),
            "%k" => out.push(app.path.display().to_string()),
            _ => out.push(w.replace("%%", "%")),
        }
    }
    out
}

fn terminal() -> String {
    if let Ok(t) = std::env::var("TERMINAL") {
        if !t.is_empty() {
            return t;
        }
    }
    for t in ["wterminal", "konsole", "kitty", "alacritty", "foot", "wezterm", "gnome-terminal", "xterm"] {
        if in_path(t) {
            return t.into();
        }
    }
    "xterm".into()
}

fn in_path(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
}

/// Chạy app (tách khỏi dock). `token`: XDG activation token để compositor cho cửa sổ mới nhận focus.
pub fn launch(app: &DesktopApp, token: Option<&str>) -> std::io::Result<()> {
    let mut a = argv(app);
    if a.is_empty() {
        return Err(std::io::Error::other("Exec rỗng"));
    }
    if app.terminal {
        let mut t = vec![terminal(), "-e".into()];
        t.append(&mut a);
        a = t;
    }
    let mut cmd = Command::new(&a[0]);
    cmd.args(&a[1..]).current_dir(w11ui::xdg::home_dir()).process_group(0);
    if let Some(t) = token {
        cmd.env("XDG_ACTIVATION_TOKEN", t).env("DESKTOP_STARTUP_ID", t);
    }
    cmd.spawn().map(reap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split() {
        assert_eq!(split_exec(r#"env A=1 "/opt/My App/app" --x %U"#), vec!["env", "A=1", "/opt/My App/app", "--x", "%U"]);
        assert_eq!(split_exec(r#"sh -c "echo \"hi\"""#), vec!["sh", "-c", r#"echo "hi""#]);
        assert_eq!(exec_basename("/usr/bin/dolphin %u").as_deref(), Some("dolphin"));
        assert_eq!(exec_basename("env FOO=1 firefox %u").as_deref(), Some("firefox"));
        assert_eq!(exec_basename("flatpak run org.x.App").as_deref(), None);
    }
}

/// Chờ tiến trình con thoát ở một luồng riêng (không để thành zombie). Không dùng SIGCHLD =
/// SIG_IGN: cài đặt đó làm hỏng `Command::output()` của chính dock (fc-match → mất font hệ thống)
/// và bị các app được mở thừa hưởng (Firefox báo waitpid ECHILD).
pub fn reap(mut child: std::process::Child) {
    let _ = std::thread::Builder::new().name("wdock-reap".into()).spawn(move || {
        let _ = child.wait();
    });
}
