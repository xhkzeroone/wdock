//! Nội dung live của các tile trên Start screen (luật: `w11ui/docs/design/6-tiles.md`): đọc file
//! tile của từng app (`w11ui::tile`), đọc lại khi app ghi (inotify), chạy lệnh `X-W11-Tile` của
//! app theo chu kỳ, và dựng tile "Gần đây" (file mở gần đây bằng app đó) cho app không có tile riêng.

use std::collections::{HashMap, HashSet};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use w11ui::tile::{Frame, Size, Template, Tile, Updater};

use crate::apps::Apps;
use crate::config::{Config, StartStyle};

/// Lệnh cập nhật chạy lâu hơn thế này thì bị ngắt.
const RUN_LIMIT: Duration = Duration::from_secs(20);
/// Đọc lại danh sách file gần đây (nếu file đổi) không thường hơn thế này.
const RECENT_EVERY: Duration = Duration::from_secs(10);
/// Số file gần đây trên tile "Gần đây".
const RECENT_LINES: usize = 4;

/// Khoá của một app trong các bảng dưới đây: desktop file ID bỏ `.desktop` (như tên file tile).
pub fn key(id: &str) -> &str {
    id.trim_end_matches(".desktop")
}

/// Lệnh cập nhật của một app: chạy lúc nào, đang chạy không.
struct Run {
    up: Updater,
    next: Instant,
    child: Option<(Child, Instant)>,
}

pub struct Live {
    /// Tile app tự ghi (đã lọc, chưa hết hạn).
    own: HashMap<String, Tile>,
    /// Tile "Gần đây" dựng từ `recently-used.xbel`.
    recent: HashMap<String, Tile>,
    /// App có tile trong thư mục tile vừa đổi (luồng inotify điền vào).
    changed: Arc<Mutex<HashSet<String>>>,
    /// Các tile đang ghim và bật live (khoá), lần kiểm tra trước.
    wanted: Vec<String>,
    runs: HashMap<String, Run>,
    runner: bool,
    /// `Apps` đã đọc lại (cài / gỡ app): đọc lại lệnh cập nhật.
    apps_gen: u64,
    recent_at: Option<(Instant, Option<SystemTime>)>,
    /// Đã đổi từ lần [`Live::take_changed`] trước.
    dirty: bool,
}

impl Live {
    /// `wake` được gọi (ở luồng khác) mỗi khi một app ghi tile của nó. `runner`: dock này chạy
    /// lệnh cập nhật (dock con trên màn hình khác chỉ đọc, để mỗi lệnh chỉ chạy một lần).
    pub fn new(runner: bool, wake: impl Fn() + Send + 'static) -> Live {
        let changed = Arc::new(Mutex::new(HashSet::new()));
        let c = changed.clone();
        if let Err(e) = w11ui::tile::watch(move |id| {
            c.lock().unwrap().insert(id.to_string());
            wake();
        }) {
            eprintln!("wdock: không theo dõi được thư mục tile: {e}");
        }
        Live { own: HashMap::new(), recent: HashMap::new(), changed, wanted: vec![], runs: HashMap::new(), runner, apps_gen: 0, recent_at: None, dirty: false }
    }

    /// Nội dung live hiện tại của các tile, theo [`key`]: tile của app, không có thì "Gần đây".
    pub fn tiles(&self) -> HashMap<String, Tile> {
        let mut m = self.recent.clone();
        m.extend(self.own.iter().map(|(k, t)| (k.clone(), t.clone())));
        m
    }

    /// Có gì đổi từ lần gọi trước (để dock lấy lại [`Live::tiles`] và vẽ lại).
    pub fn take_changed(&mut self) -> bool {
        let set: Vec<String> = self.changed.lock().unwrap().drain().collect();
        for k in set {
            if self.wanted.contains(&k) {
                self.reload(&k);
            }
        }
        std::mem::take(&mut self.dirty)
    }

    fn reload(&mut self, k: &str) {
        let t = w11ui::tile::read(k);
        if self.own.get(k) != t.as_ref() {
            match t {
                Some(t) => self.own.insert(k.to_string(), t),
                None => self.own.remove(k),
            };
            self.dirty = true;
        }
    }

    /// Mỗi giây: theo các tile đang ghim, bỏ nội dung hết hạn, chạy / ngắt lệnh cập nhật, đọc
    /// lại file gần đây. `apps_gen` tăng mỗi lần danh sách app được đọc lại.
    pub fn tick(&mut self, cfg: &Config, apps: &Apps, apps_gen: u64) {
        let now = Instant::now();
        let wanted: Vec<String> = if cfg.start_style == StartStyle::Metro {
            cfg.tiles().iter().flat_map(|g| g.tiles.iter()).filter(|t| t.live).map(|t| key(&t.id).to_string()).collect()
        } else {
            vec![]
        };
        let reread = apps_gen != self.apps_gen;
        if wanted != self.wanted || reread {
            self.apps_gen = apps_gen;
            // tile mới ghim: đọc file tile; tile bỏ ghim / tắt live: quên nội dung và lệnh
            for k in &wanted {
                if !self.wanted.contains(k) {
                    self.reload(k);
                }
            }
            let before = self.own.len() + self.recent.len();
            self.own.retain(|k, _| wanted.contains(k));
            self.recent.retain(|k, _| wanted.contains(k));
            self.dirty |= self.own.len() + self.recent.len() != before;
            self.runs.retain(|k, r| {
                let keep = wanted.contains(k) && !reread;
                if !keep {
                    stop(r);
                }
                keep
            });
            for (i, k) in wanted.iter().enumerate() {
                if !self.runner || self.runs.contains_key(k) {
                    continue;
                }
                let Some(up) = updater_of(apps, k) else { continue };
                // chạy lại sau chu kỳ tính từ lần ghi tile trước (qua cả lần dock khởi động lại);
                // chưa có file thì chạy ngay, mỗi app cách nhau vài giây để không chạy cùng lúc
                let age = w11ui::tile::path(k).and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
                let wait = match age {
                    Some(a) => up.interval.saturating_sub(a),
                    None => Duration::ZERO,
                } + Duration::from_secs(2 * i as u64);
                self.runs.insert(k.clone(), Run { up, next: now + wait, child: None });
            }
            self.wanted = wanted;
            self.recent_at = None;
        }

        let unix = w11ui::tile::now();
        let before = self.own.len();
        self.own.retain(|_, t| !t.expired(unix));
        self.dirty |= self.own.len() != before;

        for (k, r) in &mut self.runs {
            if let Some((c, started)) = &mut r.child {
                match c.try_wait() {
                    Ok(Some(s)) => {
                        if !s.success() {
                            eprintln!("wdock: lệnh tile của {k} thoát với {s}");
                        }
                        r.child = None;
                    }
                    Ok(None) if now - *started > RUN_LIMIT => {
                        eprintln!("wdock: lệnh tile của {k} chạy quá {}s, ngắt", RUN_LIMIT.as_secs());
                        stop(r);
                    }
                    Ok(None) => {}
                    Err(_) => r.child = None,
                }
            } else if now >= r.next {
                r.next = now + r.up.interval;
                match spawn(&r.up.exec) {
                    Ok(c) => r.child = Some((c, now)),
                    Err(e) => eprintln!("wdock: không chạy được lệnh tile của {k}: {e}"),
                }
            }
        }

        let stamp = std::fs::metadata(crate::recent::path()).and_then(|m| m.modified()).ok();
        let due = self.recent_at.is_none_or(|(t, s)| s != stamp && now - t >= RECENT_EVERY);
        if due {
            self.recent_at = Some((now, stamp));
            let recent = recent_tiles(apps, &self.wanted);
            if recent != self.recent {
                self.recent = recent;
                self.dirty = true;
            }
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        for r in self.runs.values_mut() {
            stop(r);
        }
    }
}

/// Lệnh `X-W11-Tile` trong desktop entry của app có khoá `k`.
fn updater_of(apps: &Apps, k: &str) -> Option<Updater> {
    let app = apps.get(&format!("{k}.desktop")).or_else(|| apps.get(k))?;
    w11ui::tile::updater(&std::fs::read_to_string(&app.path).ok()?)
}

/// Chạy lệnh cập nhật: ưu tiên thấp, không vào / ra terminal, nhóm tiến trình riêng (để ngắt
/// được cả các tiến trình con của nó). Mã trường (`%f`, `%u`…) bị bỏ: lệnh không nhận file.
fn spawn(exec: &str) -> std::io::Result<Child> {
    let argv: Vec<String> = crate::apps::split_exec(exec).into_iter().filter(|a| !(a.len() == 2 && a.starts_with('%'))).collect();
    if argv.is_empty() {
        return Err(std::io::Error::other("lệnh rỗng"));
    }
    let mut cmd = if crate::apps::in_path("nice") {
        let mut c = Command::new("nice");
        c.args(["-n", "10"]).args(&argv);
        c
    } else {
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..]);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir(w11ui::xdg::home_dir()).process_group(0);
    cmd.spawn()
}

/// Ngắt lệnh đang chạy (cả nhóm tiến trình của nó) và chờ nó thoát.
fn stop(r: &mut Run) {
    if let Some((mut c, _)) = r.child.take() {
        // SAFETY: gửi tín hiệu tới nhóm tiến trình do ta tạo (process_group(0): pgid = pid).
        unsafe { libc::kill(-(c.id() as i32), libc::SIGKILL) };
        let _ = c.wait();
    }
}

/// Tile "Gần đây" cho các app trong `wanted`: những file mới nhất app đó đã mở. Chỉ từ cỡ medium
/// (tile small chỉ có icon), đứng chung vòng với frame icon để vẫn nhận ra app.
fn recent_tiles(apps: &Apps, wanted: &[String]) -> HashMap<String, Tile> {
    let mut lines: HashMap<String, Vec<String>> = HashMap::new();
    for u in crate::recent::load_used(200) {
        let mut seen = HashSet::new();
        for (name, exec) in &u.apps {
            let id = apps.find(name).or_else(|| crate::apps::exec_basename(exec).and_then(|b| apps.find(&b)));
            let Some(id) = id else { continue };
            let k = key(&id).to_string();
            if !wanted.contains(&k) || !seen.insert(k.clone()) {
                continue;
            }
            let v = lines.entry(k).or_default();
            if v.len() < RECENT_LINES {
                v.push(u.file.name.clone());
            }
        }
    }
    let sizes = vec![Size::Medium, Size::Wide, Size::Large];
    lines
        .into_iter()
        .map(|(k, lines)| {
            let frames = vec![
                Frame { template: Template::Icon, sizes: sizes.clone(), ..Default::default() },
                Frame { template: Template::List, sizes: sizes.clone(), title: rust_i18n::t!("start.recent").to_string(), lines, ..Default::default() },
            ];
            (k, Tile { frames, ..Default::default() })
        })
        .collect()
}

/// Hệ số thời lượng animation của KDE (`kdeglobals [KDE] AnimationDurationFactor`; 0 = tắt hiệu
/// ứng), đọc lại khi file đổi, không quá vài giây một lần.
pub fn anim_factor() -> f32 {
    static C: Mutex<Option<(Instant, Option<SystemTime>, f32)>> = Mutex::new(None);
    let mut c = C.lock().unwrap();
    let now = Instant::now();
    if let Some((t, _, f)) = *c
        && now - t < Duration::from_secs(3)
    {
        return f;
    }
    let p = w11ui::xdg::config_home().join("kdeglobals");
    let stamp = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
    let f = match *c {
        Some((_, s, f)) if s == stamp => f,
        _ => std::fs::read_to_string(&p).ok().and_then(|t| kde_factor(&t)).unwrap_or(1.0),
    };
    *c = Some((now, stamp, f));
    f
}

fn kde_factor(text: &str) -> Option<f32> {
    let mut group = "";
    for l in text.lines().map(str::trim) {
        if let Some(g) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = g;
        } else if group == "KDE"
            && let Some(v) = l.strip_prefix("AnimationDurationFactor=")
        {
            return v.trim().parse::<f32>().ok().map(|f| f.clamp(0.0, 10.0));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kde_animation_factor() {
        assert_eq!(kde_factor("[General]\nAnimationDurationFactor=3\n[KDE]\nLookAndFeelPackage=x\nAnimationDurationFactor=0\n"), Some(0.0));
        assert_eq!(kde_factor("[KDE]\nAnimationDurationFactor=0.5"), Some(0.5));
        assert_eq!(kde_factor("[KDE]\nSingleClick=false"), None);
    }
}
