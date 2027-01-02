//! Ứng dụng đã cài (desktop entry) và việc tìm app của một cửa sổ theo `app_id` của nó.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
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
    /// desktop file ID → các mục `[Desktop Action …]` (cửa sổ riêng tư mới, soạn thư…)
    actions: HashMap<String, Vec<AppAction>>,
    /// desktop file ID → lúc dock thấy app lần đầu (giây Unix); chỉ app mới cài sau lần chạy đầu.
    added: HashMap<String, u64>,
    /// App vừa cài, thấy lần đầu ở lần đọc này (để tự ghim vào Start nếu bật).
    pub just_added: Vec<String>,
}

/// Giây Unix hiện tại.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `~/.local/state/wdock/seen.json`: desktop file ID → lúc thấy lần đầu (0 = có sẵn từ trước).
fn seen_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| w11ui::xdg::home_dir().join(".local/state"));
    base.join("wdock/seen.json")
}

/// Ghi nhận các app chưa thấy bao giờ (lúc thấy = `now`); lần đầu (chưa có file) thì mọi app đều
/// tính là có sẵn. Trả các app thấy lần đầu khác 0.
/// Trả (app mới cài còn trong hạn → lúc thấy lần đầu, app vừa thấy lần đầu ở lần đọc này).
fn track_seen(ids: &[&str], now: u64) -> (HashMap<String, u64>, Vec<String>) {
    let p = seen_path();
    let old: Option<HashMap<String, u64>> = fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok());
    let first = old.is_none();
    let mut seen = old.unwrap_or_default();
    let mut changed = first;
    let mut just = vec![];
    for id in ids {
        if !seen.contains_key(*id) {
            seen.insert(id.to_string(), if first { 0 } else { now });
            changed = true;
            if !first {
                just.push(id.to_string());
            }
        }
    }
    if changed {
        save_seen(&p, &seen);
    }
    seen.retain(|_, t| *t > 0);
    (seen, just)
}

fn save_seen(p: &std::path::Path, seen: &HashMap<String, u64>) {
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = p.with_extension("json.tmp");
    if let Ok(t) = serde_json::to_string(seen) {
        let _ = fs::write(&tmp, t).and_then(|_| fs::rename(&tmp, p));
    }
}

/// Dấu thời gian của các thư mục `applications` (đổi khi cài / gỡ app): khác thì đọc lại danh sách app.
pub fn dirs_stamp() -> Vec<Option<SystemTime>> {
    w11ui::xdg::data_dirs().iter().map(|d| fs::metadata(d.join("applications")).and_then(|m| m.modified()).ok()).collect()
}

/// Một mục của `Actions=` trong desktop entry: việc riêng của app, hiện trong menu chuột phải
/// (như jump list của Windows).
#[derive(Clone, Debug, PartialEq)]
pub struct AppAction {
    pub id: String,
    pub name: String,
    pub exec: String,
    /// `Icon=` của action (tên trong icon theme hoặc đường dẫn), không có thì dùng icon của app.
    pub icon: Option<String>,
}

/// Đọc `StartupWMClass` và các desktop action từ file của app (một lần đọc file).
fn parse_extra(text: &str, lang: &str) -> (Option<String>, Vec<AppAction>) {
    let mut group = String::new();
    let mut wm_class = None;
    let mut order: Vec<String> = vec![];
    let mut kv: HashMap<String, HashMap<String, String>> = HashMap::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            group = l.trim_matches(|c| c == '[' || c == ']').to_string();
            continue;
        }
        if l.starts_with('#') {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if group == "Desktop Entry" {
            match k {
                "StartupWMClass" => wm_class = Some(v.to_lowercase()),
                "Actions" => order = v.split(';').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect(),
                _ => {}
            }
        } else if let Some(a) = group.strip_prefix("Desktop Action ") {
            kv.entry(a.to_string()).or_default().insert(k.to_string(), v.to_string());
        }
    }
    let short = lang.split(['_', '.', '@']).next().unwrap_or(lang);
    let actions = order
        .into_iter()
        .filter_map(|id| {
            let g = kv.get(&id)?;
            let name = g.get(&format!("Name[{lang}]")).or_else(|| g.get(&format!("Name[{short}]"))).or_else(|| g.get("Name"))?.clone();
            // không có Exec (chỉ chạy qua D-Bus): bỏ qua
            let exec = g.get("Exec").filter(|e| !e.is_empty())?.clone();
            let icon = g.get("Icon").filter(|i| !i.is_empty()).cloned();
            Some(AppAction { id, name, exec, icon })
        })
        .collect();
    (wm_class, actions)
}

pub(crate) fn exec_basename(exec: &str) -> Option<String> {
    // bỏ "env" và các gán biến "A=1" đứng trước chương trình
    let first = split_exec(exec).into_iter().find(|w| w != "env" && !(w.contains('=') && !w.starts_with('/')))?;
    let base = first.rsplit('/').next()?.to_lowercase();
    // "flatpak run …", "sh -c …": không nói lên app nào
    (!matches!(base.as_str(), "flatpak" | "sh" | "bash" | "snap")).then_some(base)
}

impl Apps {
    /// Đã mở app từ menu Start hay dock: nó thôi là app mới cài (ra khỏi Recently installed và
    /// Đề xuất), ghi lại để lần chạy sau cũng vậy.
    pub fn mark_opened(&mut self, id: &str) {
        if self.added.remove(id).is_none() {
            return;
        }
        let p = seen_path();
        let mut seen: HashMap<String, u64> = fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        seen.insert(id.to_string(), 0);
        save_seen(&p, &seen);
    }

    pub fn load() -> Apps {
        let db = AppDb::load();
        let mut by_id = HashMap::new();
        let mut by_wmclass = HashMap::new();
        let mut by_last = HashMap::new();
        let mut by_exec = HashMap::new();
        let mut actions = HashMap::new();
        let lang = rust_i18n::locale().to_string();
        for app in db.all() {
            let stem = app.id.trim_end_matches(".desktop").to_lowercase();
            by_id.entry(stem.clone()).or_insert_with(|| app.id.clone());
            let (wm_class, acts) = fs::read_to_string(&app.path).map(|t| parse_extra(&t, &lang)).unwrap_or_default();
            if let Some(w) = wm_class {
                by_wmclass.entry(w).or_insert_with(|| app.id.clone());
            }
            if !acts.is_empty() {
                actions.insert(app.id.clone(), acts);
            }
            if let Some(last) = stem.rsplit('.').next() {
                by_last.entry(last.to_string()).or_insert_with(|| app.id.clone());
            }
            if let Some(b) = exec_basename(&app.exec) {
                by_exec.entry(b).or_insert_with(|| app.id.clone());
            }
        }
        let ids: Vec<&str> = db.all().iter().map(|a| a.id.as_str()).collect();
        let (added, just_added) = track_seen(&ids, now());
        Apps { db, by_id, by_wmclass, by_last, by_exec, actions, added, just_added }
    }

    /// Desktop action của app (rỗng nếu không có).
    pub fn actions(&self, id: &str) -> &[AppAction] {
        self.actions.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Mọi app hiện trong menu, cho menu Start.
    pub fn entries(&self, pinned: &[String], start_pins: &[String]) -> Vec<crate::start::AppEntry> {
        self.db
            .all()
            .into_iter()
            .map(|a| crate::start::AppEntry {
                id: a.id.clone(),
                name: a.name.clone(),
                generic: a.generic_name.clone(),
                icon: a.icon.clone(),
                pinned: pinned.contains(&a.id),
                start_pinned: start_pins.contains(&a.id),
                added: self.added.get(&a.id).copied().unwrap_or(0),
            })
            .collect()
    }

    /// Desktop file ID của app mặc định mở `path` (theo MIME, mimeapps.list).
    pub fn default_for(&self, path: &Path) -> Option<String> {
        self.db.default_for(&w11ui::xdg::mime_of(path)).map(|a| a.id.clone())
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
pub(crate) fn split_exec(exec: &str) -> Vec<String> {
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

/// Câu lệnh chạy app (`exec`: dòng Exec của app hoặc của một action), không kèm file (bỏ các mã `%f %u …`).
fn argv(app: &DesktopApp, exec: &str) -> Vec<String> {
    let mut out = vec![];
    for w in split_exec(exec) {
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

pub(crate) fn in_path(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
}

/// Chạy app (tách khỏi dock), hoặc một desktop action của nó (`action`: id trong `Actions=`).
/// `token`: XDG activation token để compositor cho cửa sổ mới nhận focus.
pub fn launch(app: &DesktopApp, action: Option<&AppAction>, token: Option<&str>) -> std::io::Result<()> {
    launch_with(app, action, &[], token)
}

/// Như [`launch`], kèm các file (nối vào cuối câu lệnh).
pub fn launch_files(app: &DesktopApp, files: &[PathBuf], token: Option<&str>) -> std::io::Result<()> {
    launch_with(app, None, files, token)
}

fn launch_with(app: &DesktopApp, action: Option<&AppAction>, files: &[PathBuf], token: Option<&str>) -> std::io::Result<()> {
    let mut a = argv(app, action.map_or(&app.exec, |x| &x.exec));
    if a.is_empty() {
        return Err(std::io::Error::other("Exec rỗng"));
    }
    a.extend(files.iter().map(|f| f.display().to_string()));
    if app.terminal {
        let mut t = vec![terminal(), "-e".into()];
        t.append(&mut a);
        a = t;
    }
    let mut cmd = detached(&a, &app.id);
    cmd.current_dir(w11ui::xdg::home_dir());
    if let Some(t) = token {
        cmd.env("XDG_ACTIVATION_TOKEN", t).env("DESKTOP_STARTUP_ID", t);
    }
    cmd.spawn().map(reap)
}

/// Câu lệnh chạy `argv` tách khỏi dock: trong scope systemd riêng (`app-wdock-<name>-….scope`,
/// như KDE mở app), để dừng dock (cài bản mới, đăng xuất dock) không dừng theo các app nó đã mở.
/// Không có systemd user thì chạy thẳng. Luôn ở nhóm tiến trình riêng.
pub fn detached(argv: &[String], name: &str) -> Command {
    let mut cmd = if systemd_user() {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--scope", "--collect", "--quiet", "--slice=app.slice"])
            .arg(format!("--unit={}", scope_name(name)))
            .arg("--")
            .args(argv);
        c
    } else {
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        c
    };
    cmd.process_group(0);
    cmd
}

/// Có systemd user (và `systemd-run`) để đặt app vào scope riêng không.
fn systemd_user() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let sock = std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("systemd/private"));
        in_path("systemd-run") && sock.is_some_and(|s| s.exists())
    })
}

/// Tên unit không trùng: `app-wdock-<name đã lọc ký tự>-<pid dock>-<số thứ tự>.scope`.
fn scope_name(name: &str) -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let clean: String = name
        .trim_end_matches(".desktop")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' })
        .collect();
    format!("app-wdock-{clean}-{}-{n}.scope", std::process::id())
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

    #[test]
    fn desktop_actions() {
        let t = "[Desktop Entry]\nName=Firefox\nExec=firefox %u\nStartupWMClass=Firefox\nActions=new-window;new-private-window;dbus-only;missing;\n\n\
                 [Desktop Action new-window]\nName=New Window\nName[vi]=Cửa sổ mới\nExec=firefox --new-window %u\n\n\
                 [Desktop Action new-private-window]\nName=New Private Window\nIcon=private\nExec=firefox --private-window %u\n\n\
                 [Desktop Action dbus-only]\nName=Only D-Bus\n\n\
                 [Desktop Action unlisted]\nName=Unlisted\nExec=x\n";
        let (wm, acts) = parse_extra(t, "vi_VN");
        assert_eq!(wm.as_deref(), Some("firefox"));
        let names: Vec<&str> = acts.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Cửa sổ mới", "New Private Window"]);
        assert_eq!(acts[1].id, "new-private-window");
        assert_eq!(acts[1].exec, "firefox --private-window %u");
        assert_eq!(acts[0].icon, None);
        assert_eq!(acts[1].icon.as_deref(), Some("private"));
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
