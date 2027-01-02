//! wdock: dock kiểu Windows 11 cho Wayland. Là một layer surface (wlr-layer-shell) vẽ bằng egui
//! qua EGL, theo dõi cửa sổ qua protocol của compositor (xem [`windows`]): chạy trên KDE Plasma mà
//! không cần thư viện nào của KDE / Qt, và trên các compositor wlroots.

rust_i18n::i18n!("locales", fallback = "en");

/// Dịch theo khoá, trả `String` (`rust_i18n::t!` trả `Cow`).
#[macro_export]
macro_rules! t {
    ($($t:tt)*) => { rust_i18n::t!($($t)*).into_owned() };
}

mod apps;
mod config;
mod dock;
mod gl;
mod glass;
mod ime;
mod kwin;
mod live;
mod preview;
mod recent;
mod settings;
mod start;
mod trash;
mod wallpaper;
mod windows;

use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use smithay_client_toolkit::activation::{ActivationHandler, ActivationState, RequestData};
use smithay_client_toolkit::background_effect::{BackgroundEffectHandler, BackgroundEffectState};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_client::globals::{registry_queue_init, GlobalList};
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::Capability as EffectCap, ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};

use wayland_protocols_plasma::screencast::v1::client::{
    zkde_screencast_stream_unstable_v1::{self, ZkdeScreencastStreamUnstableV1},
    zkde_screencast_unstable_v1::ZkdeScreencastUnstableV1,
};

use crate::apps::Apps;
use crate::config::Config;
use crate::dock::{Action, Dock, Item, Metrics, Task, WinInfo};
use crate::windows::Windows;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

/// Đánh thức vòng lặp chính từ luồng khác (bộ nạp ảnh của egui xong việc…).
struct Waker {
    fd: OwnedFd,
    /// Lúc egui muốn vẽ lại sớm nhất.
    at: Mutex<Option<Instant>>,
}

impl Waker {
    fn new() -> std::io::Result<Waker> {
        // SAFETY: eventfd với cờ hằng; fd trả về ta sở hữu.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: fd hợp lệ, vừa tạo.
        Ok(Waker { fd: unsafe { OwnedFd::from_raw_fd(fd) }, at: Mutex::new(None) })
    }

    fn wake_at(&self, t: Instant) {
        let mut at = self.at.lock().unwrap();
        if at.is_none_or(|a| t < a) {
            *at = Some(t);
            let one: u64 = 1;
            // SAFETY: ghi 8 byte vào eventfd của ta.
            unsafe { libc::write(self.fd.as_raw_fd(), (&one as *const u64).cast(), 8) };
        }
    }

    fn drain(&self) {
        let mut v: u64 = 0;
        // SAFETY: đọc 8 byte từ eventfd không chặn.
        unsafe { libc::read(self.fd.as_raw_fd(), (&mut v as *mut u64).cast(), 8) };
    }

    fn take_due(&self, now: Instant) -> (bool, Option<Instant>) {
        let mut at = self.at.lock().unwrap();
        match *at {
            Some(t) if t <= now => {
                *at = None;
                (true, None)
            }
            other => (false, other),
        }
    }
}

/// Dữ liệu kèm các đối tượng Wayland không do SCTK quản lý (cách của SCTK 0.21: `Dispatch2`).
pub struct Ud;

/// Luồng hình của cửa sổ có khoá này.
struct StreamUd(u64);

pub struct State {
    registry: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    shm: Shm,
    _layer_shell: LayerShell,
    layer: LayerSurface,
    activation: Option<ActivationState>,
    viewport: Option<WpViewport>,
    _fractional: Option<WpFractionalScaleV1>,
    pointer: Option<ThemedPointer>,
    /// Con trỏ chuột đã đặt (chỉ gửi lại khi đổi).
    cursor: Option<CursorIcon>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    modifiers: egui::Modifiers,
    /// Đang xin bàn phím (menu Start mở).
    want_keyboard: bool,
    /// Làm mờ phía sau (ext-background-effect): trạng thái, đối tượng của surface, vùng đang đặt.
    effects: BackgroundEffectState,
    /// Bộ gõ cho ô tìm kiếm của menu Start.
    pub ime: Option<ime::Ime>,
    blur_surface: Option<ExtBackgroundEffectSurfaceV1>,
    blur_sent: Vec<(egui::Rect, f32)>,
    /// Khung trước có menu mở (vẽ ra ngoài dải dưới cùng): khung sau báo hỏng cả surface.
    tall: bool,
    /// Lệnh từ D-Bus (phím Super…).
    remote: std::sync::mpsc::Receiver<Remote>,
    _dbus: Option<zbus::blocking::Connection>,
    /// Màn hình đang chứa dock.
    output: Option<wl_output::WlOutput>,
    seat: Option<wl_seat::WlSeat>,
    /// Serial của lần bấm chuột gần nhất (để xin activation token).
    last_serial: Option<u32>,
    pub windows: Windows,
    /// Xem trước cửa sổ (KWin): protocol, luồng đang mở (khoá cửa sổ → luồng, lúc cần lần cuối),
    /// luồng phụ PipeWire, ảnh đã có.
    screencast: Option<ZkdeScreencastUnstableV1>,
    streams: HashMap<u64, (ZkdeScreencastStreamUnstableV1, Instant)>,
    capture: Option<preview::Capture>,
    thumbs: HashMap<u64, egui::TextureHandle>,

    scale: f64,
    /// Có wp_fractional_scale: bỏ qua scale nguyên của wl_surface.
    fractional: bool,
    size: (u32, u32),
    configured: bool,
    frame_pending: Option<Instant>,
    dirty: bool,

    gl: Option<gl::Gl>,
    egui: egui::Context,
    events: Vec<egui::Event>,
    start: Instant,
    waker: Arc<Waker>,

    cfg: Config,
    cfg_mtime: Option<SystemTime>,
    apps: Apps,
    /// Dấu thời gian các thư mục `applications`: đổi (cài / gỡ app) thì đọc lại danh sách app.
    apps_stamp: Vec<Option<SystemTime>>,
    /// Lần đọc lại danh sách app thứ mấy (để `live` đọc lại lệnh cập nhật tile).
    apps_gen: u64,
    /// Nội dung live của các tile trên Start screen.
    live: live::Live,
    /// Số mục trong thùng rác (đọc lại mỗi giây).
    trash: usize,
    app_of: HashMap<String, Option<String>>,
    dock: Dock,
    exit: bool,
    conn: Connection,
    /// WDOCK_TRACE=1: in số khung hình đã vẽ mỗi giây (chỉ khi có vẽ).
    trace: Option<(Instant, u32)>,
    /// `cfg.output` lúc khởi động: đổi thì dock khởi động lại trên màn hình mới.
    placement: String,
    /// Dock con trên một màn hình (chế độ "mọi màn hình"); không giữ D-Bus / phím Super.
    child: bool,
    children: Vec<std::process::Child>,
    /// Đã dựng xong (bỏ qua các sự kiện màn hình của lần dò đầu).
    ready: bool,
}

fn mtime(p: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl State {
    fn surface(&self) -> &wl_surface::WlSurface {
        self.layer.wl_surface()
    }

    /// Đặt cỡ / chỗ chừa của layer surface theo cấu hình.
    fn apply_layer(&mut self) {
        let m = Metrics::of(&self.cfg);
        // surface luôn cao hết màn hình, không đổi cỡ khi mở / đóng menu (đổi cỡ làm khung giật và
        // lệch vị trí chuột); phần trong suốt không nhận chuột (input region)
        self.layer.set_size(0, self.output_height());
        self.layer.set_exclusive_zone(if self.cfg.reserve_space && !self.cfg.autohide { m.exclusive() } else { 0 });
        self.layer.commit();
        self.windows.forget_rects();
        self.dirty = true;
    }

    /// Chiều cao (logic) của màn hình đang chứa dock.
    fn output_height(&self) -> u32 {
        let info = self.output.as_ref().and_then(|o| self.output_state.info(o)).or_else(|| self.output_state.outputs().next().and_then(|o| self.output_state.info(&o)));
        info.and_then(|i| i.logical_size).map_or(900, |(_, h)| h.max(1) as u32)
    }

    fn app_for(&mut self, app_id: &str) -> Option<String> {
        if let Some(v) = self.app_of.get(app_id) {
            return v.clone();
        }
        let v = self.apps.find(app_id);
        self.app_of.insert(app_id.to_string(), v.clone());
        v
    }

    /// Các ô của dock: app ghim theo thứ tự, rồi app đang chạy khác theo thứ tự mở.
    fn items(&mut self) -> Vec<Item> {
        let mut items: Vec<Item> = vec![];
        for id in self.cfg.pinned.clone() {
            let Some(app) = self.apps.get(&id) else { continue };
            items.push(Item { key: id.clone(), app: Some(id.clone()), name: app.name.clone(), icon: app.icon.clone(), pinned: true, actions: vec![], windows: vec![] });
        }
        let wins: Vec<(u64, String, String, bool, bool, bool)> = self
            .windows
            .on_dock()
            .map(|w| (w.key, w.app_id.clone(), w.title.clone(), w.active, w.minimized, w.attention))
            .collect();
        for (key, app_id, title, active, minimized, attention) in wins {
            let app = self.app_for(&app_id);
            let gkey = app.clone().unwrap_or_else(|| if app_id.is_empty() { format!("window:{key}") } else { app_id.to_lowercase() });
            let info = WinInfo { key, title: title.clone(), active, minimized, attention };
            if let Some(it) = items.iter_mut().find(|i| i.key == gkey) {
                it.windows.push(info);
                continue;
            }
            if !self.cfg.show_running && !attention {
                continue;
            }
            let (name, icon) = match app.as_deref().and_then(|a| self.apps.get(a)) {
                Some(a) => (a.name.clone(), a.icon.clone()),
                None => (if title.is_empty() { app_id.clone() } else { title.clone() }, (!app_id.is_empty()).then(|| app_id.clone())),
            };
            items.push(Item { key: gkey, app, name, icon, pinned: false, actions: vec![], windows: vec![info] });
        }
        // app vừa mở (từ menu Start) chưa ghim, chưa có cửa sổ: tạm có ô để icon nảy
        let pending: Vec<String> = self.dock.launching().map(str::to_string).collect();
        for id in pending {
            if items.iter().any(|i| i.app.as_deref() == Some(id.as_str())) {
                continue;
            }
            if let Some(a) = self.apps.get(&id) {
                items.push(Item { key: id.clone(), app: Some(id.clone()), name: a.name.clone(), icon: a.icon.clone(), pinned: false, actions: vec![], windows: vec![] });
            }
        }
        self.fill_actions(&mut items);
        if self.cfg.show_trash {
            let icon = if self.trash > 0 { "user-trash-full" } else { "user-trash" };
            items.push(Item { key: trash::KEY.into(), app: None, name: t!("dock.trash").into(), icon: Some(icon.into()), pinned: false, actions: vec![], windows: vec![] });
        }
        items
    }

    fn launch(&mut self, id: &str, qh: &QueueHandle<State>) {
        self.launch_action(id, None, qh)
    }

    /// Chạy app, hoặc một desktop action của nó (`action`: id trong `Actions=`).
    fn launch_action(&mut self, id: &str, action: Option<&str>, qh: &QueueHandle<State>) {
        if self.apps.get(id).is_none() {
            return;
        }
        self.apps.mark_opened(id);
        self.dock.launched(id);
        match (&self.activation, &self.seat, self.last_serial) {
            (Some(act), Some(seat), Some(serial)) => act.request_token(
                qh,
                RequestData {
                    app_id: Some(id.trim_end_matches(".desktop").to_string()),
                    seat_and_serial: Some((seat.clone(), serial)),
                    surface: Some(self.surface().clone()),
                    udata: match action {
                        Some(x) => format!("{id}\n{x}"),
                        None => id.to_string(),
                    },
                },
            ),
            _ => self.spawn(id, action, None),
        }
    }

    /// Mở file bằng app mặc định, như mở app: xin activation token trước để cửa sổ của app đó
    /// được đưa lên, kể cả khi nó chỉ thêm tab vào cửa sổ đang mở (xdg-open trên Plasma đi qua
    /// kde-open, làm rơi token). Không có app mặc định thì dùng xdg-open.
    fn open_file(&mut self, p: std::path::PathBuf, qh: &QueueHandle<State>) {
        let Some(id) = self.apps.default_for(&p) else {
            return self.act(Action::OpenFileXdg(p), qh);
        };
        match (&self.activation, &self.seat, self.last_serial) {
            (Some(act), Some(seat), Some(serial)) => act.request_token(
                qh,
                RequestData {
                    app_id: Some(id.trim_end_matches(".desktop").to_string()),
                    seat_and_serial: Some((seat.clone(), serial)),
                    surface: Some(self.surface().clone()),
                    udata: format!("{OPEN_FILE}{id}\n{}", p.display()),
                },
            ),
            _ => self.spawn_file(&id, &p, None),
        }
    }

    fn spawn_file(&self, id: &str, p: &std::path::Path, token: Option<&str>) {
        if let Some(app) = self.apps.get(id) {
            if let Err(e) = apps::launch_files(app, &[p.to_path_buf()], token) {
                eprintln!("wdock: không mở được {} bằng {id}: {e}", p.display());
            }
        }
    }

    fn spawn(&self, id: &str, action: Option<&str>, token: Option<&str>) {
        if let Some(app) = self.apps.get(id) {
            let act = action.and_then(|x| self.apps.actions(id).iter().find(|a| a.id == x));
            if let Err(e) = apps::launch(app, act, token) {
                eprintln!("wdock: không chạy được {id}: {e}");
            }
        }
    }

    /// Desktop action của các ô có app.
    fn fill_actions(&self, items: &mut [Item]) {
        for it in items {
            if let Some(a) = &it.app {
                it.actions = self.apps.actions(a).iter().map(|x| Task { id: x.id.clone(), name: x.name.clone(), icon: x.icon.clone() }).collect();
            }
        }
    }

    /// Mở app từ menu Start: có cửa sổ rồi thì chỉ đưa cửa sổ dùng gần nhất lên, không mở thêm.
    fn open_app(&mut self, id: &str, qh: &QueueHandle<State>) {
        let items = self.items();
        let recent = items
            .iter()
            .filter(|i| i.app.as_deref() == Some(id))
            .flat_map(|i| i.windows.iter())
            .min_by_key(|w| self.windows.recency(w.key))
            .map(|w| w.key);
        match recent {
            Some(w) => {
                self.apps.mark_opened(id);
                self.windows.activate(w, self.seat.as_ref());
            }
            None => self.launch(id, qh),
        }
    }

    /// Bấm chuột trái vào một ô.
    fn click(&mut self, key: &str, qh: &QueueHandle<State>) {
        if key == trash::KEY {
            trash::open();
            return;
        }
        let items = self.items();
        let Some(it) = items.iter().find(|i| i.key == key) else { return };
        // bấm vào ô của app (chạy hay đưa cửa sổ lên): nó thôi là app mới cài
        if let Some(a) = &it.app {
            self.apps.mark_opened(a);
        }
        match it.windows.as_slice() {
            [] => {
                if let Some(a) = &it.app {
                    self.launch(&a.clone(), qh);
                }
            }
            // một cửa sổ: đang chọn thì thu nhỏ, không thì đưa lên
            [w] => {
                if w.active && !w.minimized {
                    self.windows.minimize(w.key);
                } else {
                    self.windows.activate(w.key, self.seat.as_ref());
                }
            }
            // nhiều cửa sổ: đưa cửa sổ dùng gần nhất lên; nhóm đang được chọn thì sang cửa sổ kế
            ws => {
                let next = if let Some(i) = ws.iter().position(|w| w.active) {
                    ws[(i + 1) % ws.len()].key
                } else {
                    ws.iter().min_by_key(|w| self.windows.recency(w.key)).map(|w| w.key).unwrap_or(ws[0].key)
                };
                self.windows.activate(next, self.seat.as_ref());
            }
        }
    }

    fn act(&mut self, a: Action, qh: &QueueHandle<State>) {
        match a {
            Action::Launch(id) => self.launch(&id, qh),
            Action::Open(id) => self.open_app(&id, qh),
            Action::LaunchAction(id, x) => self.launch_action(&id, Some(&x), qh),
            Action::Click(key) => self.click(&key, qh),
            Action::Activate(w) => self.windows.activate(w, self.seat.as_ref()),
            Action::Close(w) => self.windows.close(w),
            Action::Pin(id) => {
                if !self.cfg.pinned.contains(&id) {
                    self.cfg.pinned.push(id);
                    self.save_cfg();
                }
            }
            Action::Unpin(id) => {
                self.cfg.pinned.retain(|p| p != &id);
                self.save_cfg();
            }
            Action::PinStart(id) => {
                self.cfg.pin_start(&id);
                self.save_cfg();
            }
            Action::UnpinStart(id) => {
                self.cfg.unpin_start(&id);
                self.save_cfg();
            }
            Action::TileResize(id, size) => {
                if let Some(t) = self.cfg.tile_mut(&id) {
                    t.size = size;
                    self.save_cfg();
                }
            }
            Action::TileLive(id, on) => {
                if let Some(t) = self.cfg.tile_mut(&id) {
                    t.live = on;
                    self.save_cfg();
                }
            }
            Action::TileMove(id, to) => {
                self.cfg.move_tile(&id, to);
                self.save_cfg();
            }
            Action::GroupRename(i, name) => {
                self.cfg.rename_group(i, &name);
                self.save_cfg();
            }
            Action::StartFront(id) => {
                let v = self.cfg.start_pins_mut();
                v.retain(|p| p != &id);
                v.insert(0, id);
                self.save_cfg();
            }
            Action::OpenFile(p) => self.open_file(p, qh),
            Action::OpenFileXdg(p) => {
                let argv = ["xdg-open".to_string(), p.display().to_string()];
                match apps::detached(&argv, "xdg-open").spawn() {
                    Ok(c) => apps::reap(c),
                    Err(e) => eprintln!("wdock: xdg-open {}: {e}", p.display()),
                }
            }
            Action::ShowInFolder(p) => w11ui::xdg::show_in_folder(&p),
            Action::Move { from, to } => {
                // chỉ số tính trên các app ghim đang hiện (app ghim đã gỡ cài thì không có ô)
                let shown: Vec<String> = self.cfg.pinned.iter().filter(|id| self.apps.get(id).is_some()).cloned().collect();
                if from < shown.len() && to < shown.len() {
                    let mut v = shown.clone();
                    let x = v.remove(from);
                    v.insert(to, x);
                    let hidden: Vec<String> = self.cfg.pinned.iter().filter(|id| !shown.contains(id)).cloned().collect();
                    v.extend(hidden);
                    self.cfg.pinned = v;
                    self.save_cfg();
                }
            }
            Action::Config => {
                self.save_cfg();
                self.apply_layer();
            }
            Action::EditConfig => {
                let argv = ["xdg-open".to_string(), config::path().display().to_string()];
                if let Ok(c) = apps::detached(&argv, "xdg-open").spawn() {
                    apps::reap(c);
                }
            }
            Action::Power(p) => start::power(p),
            Action::EmptyTrash => {
                trash::empty();
                self.trash = 0;
            }
            Action::Quit => self.exit = true,
        }
        self.dirty = true;
    }

    /// Chỗ hiện dock trong cấu hình đã đổi, hoặc màn hình được cắm / rút: dock con thì thoát
    /// (dock chính sẽ sinh lại nếu cần), dock chính thì chạy lại chính nó.
    fn replace_self(&mut self) {
        if self.child {
            self.exit = true;
            return;
        }
        for c in &mut self.children {
            let _ = c.kill();
        }
        self.children.clear();
        self.gl = None;
        let _ = self.conn.flush();
        let args: Vec<String> = std::env::args().collect();
        use std::os::unix::process::CommandExt;
        let e = std::process::Command::new(&args[0]).args(&args[1..]).exec();
        eprintln!("wdock: không khởi động lại được ({e})");
        self.exit = true;
    }

    fn placement_changed(&mut self) {
        if self.child && self.cfg.output != "all" || !self.child && self.cfg.output != self.placement {
            self.save_cfg();
            self.replace_self();
        }
    }

    fn save_cfg(&mut self) {
        self.cfg.save();
        self.cfg_mtime = mtime(&config::path());
    }

    /// File cấu hình bị sửa tay: đọc lại. App được cài / gỡ: đọc lại danh sách app.
    fn check_config(&mut self) {
        let n = trash::count();
        if n != self.trash {
            self.trash = n;
            self.dirty = true;
        }
        let stamp = apps::dirs_stamp();
        if stamp != self.apps_stamp {
            self.apps_stamp = stamp;
            self.apps = Apps::load();
            if self.cfg.pin_new_apps && !self.apps.just_added.is_empty() {
                for id in std::mem::take(&mut self.apps.just_added) {
                    self.cfg.pin_start(&id);
                }
                self.save_cfg();
            }
            self.apps_gen += 1;
            self.app_of.clear();
            self.dirty = true;
        }
        self.live.tick(&self.cfg, &self.apps, self.apps_gen);
        let t = mtime(&config::path());
        if t != self.cfg_mtime {
            self.cfg_mtime = t;
            let apps = &self.apps;
            self.cfg = Config::load(|id| apps.get(id).is_some());
            self.cfg.screens = self.dock_screens();
            apply_theme(&self.egui, &self.cfg);
            self.apply_layer();
            self.placement_changed();
        }
    }

    fn dock_screens(&self) -> Vec<(String, String)> {
        self.output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o))
            .filter_map(|i| Some((i.name.clone()?, i.description.clone().unwrap_or_default())))
            .collect()
    }

    /// Đặt vùng làm mờ phía sau (chỉ khi đổi). Vùng gồm các ô bo góc, ghép từ các dải chữ nhật
    /// (wl_region chỉ có hình chữ nhật).
    fn set_blur(&mut self, want: &[(egui::Rect, f32)], qh: &QueueHandle<State>) {
        let round = |v: &[(egui::Rect, f32)]| -> Vec<[i32; 5]> {
            v.iter().map(|(r, rad)| [r.left().round() as i32, r.top().round() as i32, r.right().round() as i32, r.bottom().round() as i32, rad.round() as i32]).collect()
        };
        if round(want) == round(&self.blur_sent) {
            return;
        }
        let can = self.effects.capabilities().is_some_and(|c| c.contains(EffectCap::Blur));
        if !can {
            return;
        }
        if self.blur_surface.is_none() {
            match self.effects.get_background_effect(self.layer.wl_surface(), qh) {
                Ok(b) => self.blur_surface = Some(b),
                Err(_) => return,
            }
        }
        self.blur_sent = want.to_vec();
        if self.trace.is_some() {
            eprintln!("wdock: vùng làm mờ: {} ô", want.len());
        }
        let bs = self.blur_surface.as_ref().unwrap();
        if want.is_empty() {
            bs.set_blur_region(None);
            return;
        }
        let Ok(region) = Region::new(&self.compositor) else { return };
        for [l, t, r, b, rad] in round(want) {
            let (w, h) = (r - l, b - t);
            let rad = rad.min(w / 2).min(h / 2).max(0);
            // phần giữa, rồi từng dòng của 4 góc bo
            region.add(l, t + rad, w, h - 2 * rad);
            for y in 0..rad {
                // lấy cạnh trên của dòng (chỗ đường cong lõm vào nhiều nhất trong dòng) và làm tròn lên:
                // vùng mờ luôn nằm trong đường cong, không lố ra ngoài mép đã làm mịn của dock
                let dy = rad as f32 - y as f32;
                let inset = (rad as f32 - (rad as f32 * rad as f32 - dy * dy).max(0.0).sqrt()).ceil() as i32;
                region.add(l + inset, t + y, w - 2 * inset, 1);
                region.add(l + inset, b - 1 - y, w - 2 * inset, 1);
            }
        }
        bs.set_blur_region(Some(region.wl_region()));
    }

    /// Ảnh xem trước mới từ luồng PipeWire → texture.
    fn take_thumbs(&mut self) {
        let Some(cap) = &self.capture else { return };
        while let Ok(f) = cap.rx.try_recv() {
            match self.thumbs.get_mut(&f.key) {
                Some(t) => t.set(f.image, egui::TextureOptions::LINEAR),
                None => {
                    let t = self.egui.load_texture(format!("thumb{}", f.key), f.image, egui::TextureOptions::LINEAR);
                    self.thumbs.insert(f.key, t);
                }
            }
        }
        // cửa sổ đã đóng: bỏ ảnh
        let alive: Vec<u64> = self.windows.list.iter().map(|w| w.key).collect();
        self.thumbs.retain(|k, _| alive.contains(k));
    }

    /// Mở luồng hình cho các cửa sổ cần xem trước, đóng luồng không còn cần (sau một lúc, để rê
    /// lại thì có ảnh ngay).
    fn sync_streams(&mut self, want: &[u64], qh: &QueueHandle<State>) {
        let now = Instant::now();
        if let Some(sc) = &self.screencast {
            for &k in want {
                if let Some((_, t)) = self.streams.get_mut(&k) {
                    *t = now;
                    continue;
                }
                let Some(uuid) = self.windows.get(k).and_then(|w| w.uuid.clone()) else { continue };
                if self.capture.is_none() {
                    let w = self.waker.clone();
                    self.capture = preview::Capture::start(move || w.wake_at(Instant::now()));
                    if self.capture.is_none() {
                        self.screencast = None;
                        return;
                    }
                }
                // 1 = không vẽ con trỏ chuột vào ảnh
                let stream = sc.stream_window(uuid, 1, qh, StreamUd(k));
                self.streams.insert(k, (stream, now));
            }
        }
        let alive: Vec<u64> = self.windows.list.iter().map(|w| w.key).collect();
        let stale: Vec<u64> = self
            .streams
            .iter()
            .filter(|(k, (_, t))| !alive.contains(k) || now - *t > Duration::from_secs(3))
            .map(|(k, _)| *k)
            .collect();
        for k in stale {
            self.stop_stream(k);
        }
        if !self.streams.is_empty() {
            self.waker.wake_at(now + Duration::from_secs(1));
        }
    }

    fn stop_stream(&mut self, k: u64) {
        if let Some((s, _)) = self.streams.remove(&k) {
            s.close();
        }
        if let Some(c) = &self.capture {
            c.detach(k);
        }
    }

    fn buffer_size(&self) -> [u32; 2] {
        [(self.size.0 as f64 * self.scale).round() as u32, (self.size.1 as f64 * self.scale).round() as u32]
    }

    fn draw(&mut self, qh: &QueueHandle<State>) {
        if !self.configured || self.size.0 == 0 {
            return;
        }
        if let Some((t0, n)) = &mut self.trace {
            *n += 1;
            if t0.elapsed() >= Duration::from_secs(1) {
                eprintln!("wdock: {n} khung/giây");
                *t0 = Instant::now();
                *n = 0;
            }
        }
        self.dirty = false;
        let bsize = self.buffer_size();
        if self.gl.is_none() {
            match gl::Gl::new(&self.conn, self.surface(), bsize) {
                Ok(g) => self.gl = Some(g),
                Err(e) => {
                    eprintln!("wdock: {e}");
                    self.exit = true;
                    return;
                }
            }
        }
        let ppp = self.scale as f32;
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(self.size.0 as f32, self.size.1 as f32))),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            focused: true,
            ..Default::default()
        };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);

        self.take_thumbs();
        let items = self.items();
        let entries = if self.dock.start.open { self.apps.entries(&self.cfg.pinned, &self.cfg.start_ids()) } else { vec![] };
        let mut cfg = self.cfg.clone();
        let mut frame = None;
        self.dock.trash = self.trash;
        let dock = &mut self.dock;
        let thumbs = &self.thumbs;
        let out = self.egui.run_ui(raw, |ui| {
            frame = Some(dock.ui(ui.ctx(), &mut cfg, &items, &entries, thumbs));
        });
        let frame = frame.unwrap();
        // bảng cài đặt sửa thẳng vào bản sao: áp dụng ngay, Action::Config (đóng bảng) sẽ lưu
        let old = std::mem::replace(&mut self.cfg, cfg);
        if old.dark != self.cfg.dark {
            apply_theme(&self.egui, &self.cfg);
            self.dirty = true;
        }
        let zone = |c: &Config| (Metrics::of(c).exclusive(), c.reserve_space, c.autohide);
        if zone(&old) != zone(&self.cfg) {
            self.apply_layer();
        }
        if old.output != self.cfg.output {
            self.placement_changed();
            if self.exit {
                return;
            }
        }

        // vùng nhận chuột, ô của từng cửa sổ
        if let Ok(region) = Region::new(&self.compositor) {
            let r = frame.input;
            if r.is_positive() {
                region.add(r.left().floor() as i32, r.top().floor() as i32, r.width().ceil() as i32, r.height().ceil() as i32);
            }
            self.layer.wl_surface().set_input_region(Some(region.wl_region()));
        }
        self.set_blur(&frame.blur, qh);
        let surface = self.surface().clone();
        for (k, r) in &frame.win_rects {
            self.windows.set_rect(*k, &surface, [r.left() as i32, r.top() as i32, r.width() as i32, r.height() as i32]);
        }

        let icon = match out.platform_output.cursor_icon {
            egui::CursorIcon::PointingHand => CursorIcon::Pointer,
            egui::CursorIcon::Grabbing => CursorIcon::Grabbing,
            egui::CursorIcon::Text => CursorIcon::Text,
            _ => CursorIcon::Default,
        };
        if self.cursor != Some(icon) {
            if let Some(p) = &self.pointer {
                if p.set_cursor(&self.conn, icon).is_ok() {
                    self.cursor = Some(icon);
                }
            }
        }

        let surrounding = w11ui::textinput::take_field(&self.egui);
        if let Some(ime) = &mut self.ime {
            ime.update(out.platform_output.ime, surrounding, &self.conn);
        }
        let prims = self.egui.tessellate(out.shapes, out.pixels_per_point);
        let mut tex = out.textures_delta;
        if let Some(vp) = &self.viewport {
            vp.set_destination(self.size.0 as i32, self.size.1 as i32);
        }
        // frame callback phải xin trước khi swap (swap = commit)
        surface.frame(qh, FrameCallbackData(surface.clone()));
        self.frame_pending = Some(Instant::now());
        let damage = (!frame.tall && !self.tall).then(|| (Metrics::of(&self.cfg).active_height(&self.cfg) * self.scale as f32).ceil() as u32);
        let gl = self.gl.as_mut().unwrap();
        gl.resize(bsize);
        gl.paint(ppp, &prims, &mut tex, damage);

        let mut want = frame.preview.clone();
        // WDOCK_PREVIEW_TEST=1: xin ảnh của mọi cửa sổ (để thử đường KWin → PipeWire)
        if std::env::var_os("WDOCK_PREVIEW_TEST").is_some() {
            want.extend(self.windows.on_dock().map(|w| w.key));
            if !self.thumbs.is_empty() {
                eprintln!("wdock: có {} ảnh xem trước", self.thumbs.len());
            }
        }
        self.sync_streams(&want, qh);
        // menu mở: surface cao hết màn hình (bấm ra ngoài là đóng); menu Start: xin bàn phím
        self.tall = frame.tall;
        if frame.keyboard != self.want_keyboard {
            self.want_keyboard = frame.keyboard;
            self.layer.set_keyboard_interactivity(if frame.keyboard { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None });
            self.layer.commit();
        }
        for a in frame.actions {
            self.act(a, qh);
        }
        if let Some(vo) = out.viewport_output.get(&egui::ViewportId::ROOT) {
            if vo.repaint_delay.is_zero() {
                self.dirty = true;
            } else if vo.repaint_delay < Duration::from_secs(3600) {
                self.waker.wake_at(Instant::now() + vo.repaint_delay);
            }
        }
    }
}

/// Lệnh từ tiến trình khác.
enum Remote {
    ToggleStart,
}

const DBUS_NAME: &str = "io.github.xhkzeroone.wdock";

struct DbusDock {
    tx: std::sync::mpsc::Sender<Remote>,
    wake: Box<dyn Fn() + Send + Sync>,
}

/// `io.github.xhkzeroone.wdock` /Dock: `ToggleStart` mở / đóng menu Start, qua `wdock --toggle-start`
/// (Plasma: phím tắt lệnh gán riêng phím Meta, do install.sh tạo; compositor khác: tự gán phím).
#[zbus::interface(name = "io.github.xhkzeroone.wdock.Dock")]
impl DbusDock {
    fn toggle_start(&self) {
        let _ = self.tx.send(Remote::ToggleStart);
        (self.wake)();
    }
}

fn dbus_service(tx: std::sync::mpsc::Sender<Remote>, wake: impl Fn() + Send + Sync + 'static) -> zbus::Result<zbus::blocking::Connection> {
    zbus::blocking::connection::Builder::session()?
        .name(DBUS_NAME)?
        .serve_at("/Dock", DbusDock { tx, wake: Box::new(wake) })?
        .build()
}

/// Đã có dock chính đang chạy (giữ tên D-Bus) chưa: chỉ chạy một bản.
fn already_running() -> bool {
    let Ok(c) = zbus::blocking::Connection::session() else { return false };
    let Ok(p) = zbus::blocking::fdo::DBusProxy::new(&c) else { return false };
    zbus::names::BusName::try_from(DBUS_NAME).ok().and_then(|n| p.name_has_owner(n).ok()).unwrap_or(false)
}

/// `wdock --toggle-start`: bảo dock đang chạy mở / đóng menu Start.
fn toggle_start_remote() -> zbus::Result<()> {
    let c = zbus::blocking::Connection::session()?;
    c.call_method(Some(DBUS_NAME), "/Dock", Some("io.github.xhkzeroone.wdock.Dock"), "ToggleStart", &())?;
    Ok(())
}

fn apply_theme(ctx: &egui::Context, cfg: &Config) {
    let dark = cfg.dark.or_else(w11ui::style::kde_is_dark).unwrap_or(true);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    w11ui::style::apply_accent(ctx, w11ui::style::kde_accent());
}

fn main() {
    w11ui::i18n::set(&w11ui::i18n::detect(&["en", "vi"]));

    if std::env::args().any(|a| a == "--toggle-start") {
        if let Err(e) = toggle_start_remote() {
            eprintln!("wdock: dock chưa chạy? ({e})");
            std::process::exit(1);
        }
        return;
    }
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!("wdock: Windows 11 style dock for Wayland\n\nConfig: {}\nEnvironment: APP_LANG=en|vi", config::path().display());
        return;
    }

    if !std::env::args().any(|a| a == "--child") && already_running() {
        eprintln!("wdock: dock đã chạy rồi");
        return;
    }

    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("wdock: cần phiên Wayland ({e})");
            std::process::exit(1);
        }
    };
    let (globals, mut queue) = registry_queue_init::<State>(&conn).expect("wayland registry");
    let qh = queue.handle();

    let args: Vec<String> = std::env::args().collect();
    let child = args.iter().any(|a| a == "--child");
    let forced = args.iter().position(|a| a == "--output").and_then(|i| args.get(i + 1)).cloned();
    let apps = Apps::load();
    let mut cfg = Config::load(|id| apps.get(id).is_some());
    // cài trong lúc dock không chạy: ghim lúc mở
    if cfg.pin_new_apps && !apps.just_added.is_empty() {
        for id in &apps.just_added {
            cfg.pin_start(id);
        }
        cfg.save();
    }
    let screens = probe_outputs(&conn, &globals);
    cfg.screens = screens.iter().map(|s| (s.name.clone(), s.desc.clone())).collect();
    // màn hình của dock này: --output, hoặc theo cấu hình ("all": dock chính ở màn hình đầu)
    let target = forced.clone().or_else(|| match cfg.output.as_str() {
        "" => None,
        "all" => screens.first().map(|s| s.name.clone()),
        n => Some(n.to_string()),
    });
    let on = target.as_ref().and_then(|n| screens.iter().find(|s| &s.name == n));
    if target.is_some() && on.is_none() {
        eprintln!("wdock: không có màn hình {}, để compositor chọn", target.as_deref().unwrap_or(""));
    }
    let mut children = vec![];
    if !child && cfg.output == "all" {
        for s in screens.iter().filter(|s| Some(&s.name) != on.map(|o| &o.name)) {
            match spawn_child(&args[0], &s.name) {
                Ok(c) => children.push(c),
                Err(e) => eprintln!("wdock: không mở được dock trên {}: {e}", s.name),
            }
        }
    }

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = match LayerShell::bind(&globals, &qh) {
        Ok(l) => l,
        Err(_) => {
            eprintln!("wdock: compositor không hỗ trợ wlr-layer-shell (zwlr_layer_shell_v1)");
            std::process::exit(1);
        }
    };
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(&qh, surface.clone(), Layer::Top, Some("wdock"), on.map(|s| &s.output));
    layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);

    let viewport = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, Ud).ok().map(|v| v.get_viewport(&surface, &qh, Ud));
    let fractional = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, Ud)
        .ok()
        .filter(|_| viewport.is_some())
        .map(|m| m.get_fractional_scale(&surface, &qh, Ud));


    let egui = egui::Context::default();
    w11ui::style::install(&egui, &w11ui::style::Options::default());
    apply_theme(&egui, &cfg);
    let waker = Arc::new(Waker::new().expect("eventfd"));
    {
        let w = waker.clone();
        egui.set_request_repaint_callback(move |info| w.wake_at(Instant::now() + info.delay));
    }

    let live = {
        let w = waker.clone();
        live::Live::new(!child, move || w.wake_at(Instant::now()))
    };
    let (remote_tx, remote) = std::sync::mpsc::channel();
    let dbus = {
        let w = waker.clone();
        match if child { Err(zbus::Error::Failure("child".into())) } else { dbus_service(remote_tx, move || w.wake_at(Instant::now())) } {
            Ok(c) => Some(c),
            // bản khác vừa giành tên (chạy cùng lúc): nhường nó, dọn dock con của mình
            Err(zbus::Error::NameTaken) => {
                eprintln!("wdock: dock đã chạy rồi");
                for c in &mut children {
                    let _ = c.kill();
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("wdock: D-Bus: {e}");
                None
            }
        }
    };
    let windows = Windows::bind(&globals, &qh);
    let screencast = globals.bind::<ZkdeScreencastUnstableV1, _, _>(&qh, 1..=4, Ud).ok();
    if screencast.is_none() {
        eprintln!("wdock: compositor không cho xem trước cửa sổ (zkde_screencast_unstable_v1)");
    }
    eprintln!("wdock: theo dõi cửa sổ qua {}", windows.backend());

    let mut st = State {
        registry: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        activation: ActivationState::bind(&globals, &qh).ok(),
        compositor,
        shm,
        _layer_shell: layer_shell,
        layer,
        viewport,
        fractional: fractional.is_some(),
        _fractional: fractional,
        pointer: None,
        cursor: None,
        keyboard: None,
        modifiers: egui::Modifiers::default(),
        want_keyboard: false,
        tall: true,
        effects: BackgroundEffectState::new(&globals, &qh),
        ime: ime::Ime::bind(&globals, &qh),
        blur_surface: None,
        blur_sent: vec![],
        remote,
        _dbus: dbus,
        output: None,
        seat: None,
        last_serial: None,
        windows,
        screencast,
        streams: HashMap::new(),
        capture: None,
        thumbs: HashMap::new(),
        scale: 1.0,
        size: (0, 0),
        configured: false,
        frame_pending: None,
        dirty: true,
        gl: None,
        egui,
        events: vec![],
        start: Instant::now(),
        waker,
        cfg_mtime: mtime(&config::path()),
        cfg,
        apps,
        apps_stamp: apps::dirs_stamp(),
        apps_gen: 0,
        live,
        trash: trash::count(),
        app_of: HashMap::new(),
        dock: Dock::new(),
        exit: false,
        conn: conn.clone(),
        trace: std::env::var_os("WDOCK_TRACE").map(|_| (Instant::now(), 0)),
        placement: String::new(),
        child,
        children,
        ready: false,
    };
    st.placement = st.cfg.output.clone();
    // WDOCK_OPEN=start|settings: mở sẵn menu Start / bảng cài đặt (để thử, chụp màn hình)
    match std::env::var("WDOCK_OPEN").as_deref() {
        Ok("start") => st.dock.start.toggle(&st.cfg),
        Ok("settings") => st.dock.open_settings(),
        _ => {}
    }
    // lấy cỡ các màn hình trước khi đặt chiều cao surface
    let _ = queue.roundtrip(&mut st);
    st.apply_layer();
    st.ready = true;

    let mut next_cfg_check = Instant::now() + Duration::from_secs(1);
    loop {
        if let Err(e) = queue.dispatch_pending(&mut st) {
            eprintln!("wdock: {e}");
            break;
        }
        if st.exit {
            break;
        }
        let now = Instant::now();
        if now >= next_cfg_check {
            next_cfg_check = now + Duration::from_secs(1);
            st.check_config();
        }
        while let Ok(r) = st.remote.try_recv() {
            match r {
                Remote::ToggleStart => st.dock.start.toggle(&st.cfg),
            }
            st.dirty = true;
        }
        let (due, mut next) = st.waker.take_due(now);
        // cửa sổ mới vừa hết chờ (xem windows::SETTLE): vẽ lại để nó lên dock
        if let Some(t) = st.windows.settle_at() {
            next = Some(next.map_or(t, |n| n.min(t)));
        }
        if st.windows.settled(now) {
            st.dirty = true;
        }
        if st.live.take_changed() {
            st.dock.start.live = st.live.tiles();
            st.dirty = true;
        }
        if due || std::mem::take(&mut st.windows.changed) {
            st.dirty = true;
        }
        // compositor không gửi frame callback (vd. màn hình tắt): không chờ mãi
        if st.frame_pending.is_some_and(|t| now - t > Duration::from_millis(500)) {
            st.frame_pending = None;
        }
        if st.dirty && st.frame_pending.is_none() {
            st.draw(&qh);
        }
        if let Err(e) = queue.flush() {
            eprintln!("wdock: {e}");
            break;
        }
        let mut timeout = next_cfg_check.saturating_duration_since(Instant::now());
        if let Some(t) = next {
            timeout = timeout.min(t.saturating_duration_since(Instant::now()));
        }
        if let Some(t) = st.frame_pending.filter(|_| st.dirty) {
            timeout = timeout.min((t + Duration::from_millis(500)).saturating_duration_since(Instant::now()));
        } else if st.dirty {
            timeout = Duration::ZERO;
        }
        let Some(guard) = queue.prepare_read() else { continue };
        let mut fds = [
            libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: st.waker.fd.as_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        // SAFETY: mảng pollfd hợp lệ trong lúc gọi.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
        if n > 0 && fds[0].revents & libc::POLLIN != 0 {
            if let Err(e) = guard.read() {
                if !matches!(e, wayland_client::backend::WaylandError::Io(ref io) if io.kind() == std::io::ErrorKind::WouldBlock) {
                    eprintln!("wdock: {e}");
                    break;
                }
            }
        } else {
            drop(guard);
        }
        if n > 0 && fds[1].revents & libc::POLLIN != 0 {
            st.waker.drain();
        }
    }
    // huỷ GL trước khi đóng kết nối Wayland
    st.gl = None;
    for c in &mut st.children {
        let _ = c.kill();
    }
}

/// Một màn hình lúc khởi động.
struct Screen {
    output: wl_output::WlOutput,
    name: String,
    desc: String,
}

/// Dò các màn hình (tên cổng, mô tả) trước khi tạo surface, trên một hàng đợi riêng.
fn probe_outputs(conn: &Connection, globals: &GlobalList) -> Vec<Screen> {
    struct Probe(Vec<Screen>);
    impl Dispatch<wl_output::WlOutput, usize> for Probe {
        fn event(p: &mut Self, _: &wl_output::WlOutput, ev: wl_output::Event, &i: &usize, _: &Connection, _: &QueueHandle<Self>) {
            match ev {
                wl_output::Event::Name { name } => p.0[i].name = name,
                wl_output::Event::Description { description } => p.0[i].desc = description,
                _ => {}
            }
        }
    }
    let mut q = conn.new_event_queue::<Probe>();
    let qh = q.handle();
    let mut p = Probe(vec![]);
    let list = globals.contents().clone_list();
    for g in list.iter().filter(|g| g.interface == "wl_output" && g.version >= 4) {
        let output = globals.registry().bind::<wl_output::WlOutput, _, _>(g.name, g.version.min(4), &qh, p.0.len());
        p.0.push(Screen { output, name: String::new(), desc: String::new() });
    }
    let _ = q.roundtrip(&mut p);
    p.0.retain(|s| !s.name.is_empty());
    p.0
}

/// Dock con trên màn hình `name`; tự thoát khi dock chính chết.
fn spawn_child(exe: &str, name: &str) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    let mut c = std::process::Command::new(exe);
    c.args(["--output", name, "--child"]);
    // SAFETY: chỉ gọi prctl (an toàn sau fork).
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    c.spawn()
}

// ---------------------------------------------------------------------------------------------
// Wayland handlers

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &wl_surface::WlSurface, f: i32) {
        if !self.fractional && self.scale != f as f64 {
            self.scale = f as f64;
            s.set_buffer_scale(f);
            self.dirty = true;
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        self.frame_pending = None;
        if self.dirty {
            self.draw(qh);
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, o: &wl_output::WlOutput) {
        let before = self.output_height();
        self.output = Some(o.clone());
        if self.output_height() != before {
            self.apply_layer();
        }
    }
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.cfg.screens = self.dock_screens();
        // cắm thêm màn hình: dock "mọi màn hình" / dock đặt riêng một màn hình dựng lại
        if self.ready && !self.child && !self.placement.is_empty() {
            self.replace_self();
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, o: wl_output::WlOutput) {
        // đổi độ phân giải / scale của màn hình đang chứa dock
        if self.output.as_ref() == Some(&o) {
            self.apply_layer();
        }
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, o: wl_output::WlOutput) {
        self.cfg.screens = self.dock_screens();
        if self.ready && (self.output.as_ref() == Some(&o) || !self.child && self.placement == "all") {
            self.replace_self();
        }
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        // màn hình chứa dock bị rút: dock chính chạy lại trên màn hình khác, dock con thoát
        self.replace_self();
    }
    fn configure(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        let (w, h) = c.new_size;
        if (w, h) != self.size {
            self.size = (w.max(1), h.max(1));
            self.windows.forget_rects();
        }
        self.configured = true;
        self.dirty = true;
        if self.frame_pending.is_none() {
            self.draw(qh);
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.seat.get_or_insert(seat);
    }
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard {
            if let Some(ime) = &mut self.ime {
                ime.set_seat(&seat, qh);
            }
        }
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            match self.seat_state.get_keyboard(qh, &seat, None) {
                Ok(k) => self.keyboard = Some(k),
                Err(e) => eprintln!("wdock: bàn phím: {e}"),
            }
        }
        if cap == Capability::Pointer && self.pointer.is_none() {
            let surf = self.compositor.create_surface(qh);
            match self.seat_state.get_pointer_with_theme::<_, ()>(qh, &seat, self.shm.wl_shm(), surf, ThemeSpec::default()) {
                Ok(p) => self.pointer = Some(p),
                Err(e) => eprintln!("wdock: chuột: {e}"),
            }
            self.seat = Some(seat);
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
        if cap == Capability::Pointer {
            if let Some(p) = self.pointer.take() {
                p.pointer().release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for ev in events {
            if &ev.surface != self.layer.wl_surface() {
                continue;
            }
            let pos = egui::pos2(ev.position.0 as f32, ev.position.1 as f32);
            match ev.kind {
                PointerEventKind::Enter { .. } => {
                    self.events.push(egui::Event::PointerMoved(pos));
                    if let Some(p) = &self.pointer {
                        let _ = p.set_cursor(&self.conn, CursorIcon::Default);
                    }
                }
                PointerEventKind::Leave { .. } => self.events.push(egui::Event::PointerGone),
                PointerEventKind::Motion { .. } => self.events.push(egui::Event::PointerMoved(pos)),
                PointerEventKind::Press { button, serial, .. } | PointerEventKind::Release { button, serial, .. } => {
                    let pressed = matches!(ev.kind, PointerEventKind::Press { .. });
                    if pressed {
                        self.last_serial = Some(serial);
                    }
                    let button = match button {
                        BTN_LEFT => egui::PointerButton::Primary,
                        BTN_RIGHT => egui::PointerButton::Secondary,
                        BTN_MIDDLE => egui::PointerButton::Middle,
                        _ => continue,
                    };
                    self.events.push(egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
                }
                PointerEventKind::Axis { horizontal, vertical, .. } => {
                    // con lăn: ưu tiên khoảng cách tính sẵn (điểm), không có thì theo nấc (dòng)
                    let (unit, d) = if vertical.absolute != 0.0 || horizontal.absolute != 0.0 {
                        (egui::MouseWheelUnit::Point, egui::vec2(-horizontal.absolute as f32, -vertical.absolute as f32))
                    } else {
                        (egui::MouseWheelUnit::Line, egui::vec2(-horizontal.discrete as f32, -vertical.discrete as f32))
                    };
                    if d != egui::Vec2::ZERO {
                        self.events.push(egui::Event::MouseWheel {
                            unit,
                            delta: d,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                            modifiers: self.modifiers,
                        });
                    }
                }
            }
        }
        self.dirty = true;
    }
}

/// Phím có nghĩa với ô tìm kiếm của menu Start.
fn egui_key(k: Keysym) -> Option<egui::Key> {
    use egui::Key as K;
    Some(match k {
        Keysym::Escape => K::Escape,
        Keysym::Return | Keysym::KP_Enter => K::Enter,
        Keysym::BackSpace => K::Backspace,
        Keysym::Delete | Keysym::KP_Delete => K::Delete,
        Keysym::Left | Keysym::KP_Left => K::ArrowLeft,
        Keysym::Right | Keysym::KP_Right => K::ArrowRight,
        Keysym::Up | Keysym::KP_Up => K::ArrowUp,
        Keysym::Down | Keysym::KP_Down => K::ArrowDown,
        Keysym::Home | Keysym::KP_Home => K::Home,
        Keysym::End | Keysym::KP_End => K::End,
        Keysym::Tab => K::Tab,
        Keysym::a | Keysym::A => K::A,
        Keysym::c | Keysym::C => K::C,
        Keysym::v | Keysym::V => K::V,
        Keysym::x | Keysym::X => K::X,
        Keysym::z | Keysym::Z => K::Z,
        _ => return None,
    })
}

impl State {
    fn key(&mut self, ev: &KeyEvent, pressed: bool, repeat: bool) {
        if let Some(key) = egui_key(ev.keysym) {
            self.events.push(egui::Event::Key { key, physical_key: None, pressed, repeat, modifiers: self.modifiers });
        }
        if pressed && !self.modifiers.ctrl && !self.modifiers.alt {
            if let Some(t) = ev.utf8.as_ref().filter(|t| t.chars().all(|c| !c.is_control())) {
                self.events.push(egui::Event::Text(t.clone()));
            }
        }
        self.dirty = true;
    }
}

impl KeyboardHandler for State {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) {}
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32) {}
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, ev: KeyEvent) {
        if ime::log_on() {
            eprintln!("wdock-ime: key {:?} utf8={:?}", ev.keysym, ev.utf8);
        }
        self.key(&ev, true, false);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, ev: KeyEvent) {
        self.key(&ev, true, true);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, ev: KeyEvent) {
        self.key(&ev, false, false);
    }
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) {
        self.modifiers = egui::Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: false, command: m.ctrl };
    }
}

/// Đầu `udata` của token xin để mở file: `{OPEN_FILE}{app id}\n{đường dẫn}`.
const OPEN_FILE: &str = "\u{1}open-file:";

impl ActivationHandler for State {
    type RequestUdata = String;
    fn new_token(&mut self, token: String, data: &RequestData<String>) {
        if let Some((id, path)) = data.udata.strip_prefix(OPEN_FILE).and_then(|r| r.split_once('\n')) {
            self.spawn_file(id, std::path::Path::new(path), Some(&token));
            return;
        }
        let (id, action) = match data.udata.split_once('\n') {
            Some((id, a)) => (id, Some(a)),
            None => (data.udata.as_str(), None),
        };
        self.spawn(id, action, Some(&token));
    }
}

impl BackgroundEffectHandler for State {
    fn background_effect_state(&mut self) -> &mut BackgroundEffectState {
        &mut self.effects
    }
    fn update_capabilities(&mut self) {
        // vừa biết compositor làm mờ được: đặt lại vùng ở khung sau
        self.blur_sent.clear();
        self.blur_sent.push((egui::Rect::NOTHING, -1.0));
        self.dirty = true;
    }
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl Dispatch2<WpViewporter, State> for Ud {
    fn event(&self, _: &mut State, _: &WpViewporter, _: <WpViewporter as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}
impl Dispatch2<WpViewport, State> for Ud {
    fn event(&self, _: &mut State, _: &WpViewport, _: <WpViewport as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}
impl Dispatch2<WpFractionalScaleManagerV1, State> for Ud {
    fn event(&self, _: &mut State, _: &WpFractionalScaleManagerV1, _: <WpFractionalScaleManagerV1 as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}
impl Dispatch2<WpFractionalScaleV1, State> for Ud {
    fn event(&self, st: &mut State, _: &WpFractionalScaleV1, ev: wp_fractional_scale_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = ev {
            let s = scale as f64 / 120.0;
            if s != st.scale {
                st.scale = s;
                st.dirty = true;
            }
        }
    }
}

impl Dispatch2<ZkdeScreencastUnstableV1, State> for Ud {
    fn event(&self, _: &mut State, _: &ZkdeScreencastUnstableV1, _: <ZkdeScreencastUnstableV1 as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}
impl Dispatch2<ZkdeScreencastStreamUnstableV1, State> for StreamUd {
    fn event(&self, st: &mut State, _: &ZkdeScreencastStreamUnstableV1, ev: zkde_screencast_stream_unstable_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        use zkde_screencast_stream_unstable_v1::Event as E;
        match ev {
            E::Created { node } => {
                if let Some(c) = &st.capture {
                    c.attach(self.0, node);
                }
            }
            E::Failed { error } => {
                eprintln!("wdock: không xem trước được cửa sổ: {error}");
                st.stop_stream(self.0);
            }
            E::Closed => st.stop_stream(self.0),
            _ => {}
        }
    }
}

delegate_dispatch2!(State);
delegate_registry!(State);
