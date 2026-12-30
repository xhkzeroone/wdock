//! Danh sách cửa sổ đang mở và các lệnh lên chúng (kích hoạt, thu nhỏ, đóng), qua protocol Wayland
//! của compositor, không qua thư viện của desktop nào:
//!
//! - KWin (KDE Plasma): `org_kde_plasma_window_management`.
//! - wlroots và họ hàng (Sway, Hyprland, niri, Wayfire, labwc, river…): `zwlr_foreign_toplevel_manager_v1`.
//!
//! Compositor có cả hai thì dùng cái của KWin (có cờ "bỏ qua thanh tác vụ").

use wayland_client::globals::GlobalList;
use wayland_client::protocol::{wl_seat::WlSeat, wl_surface::WlSurface};
use smithay_client_toolkit::dispatch2::Dispatch2;
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_window::{self, OrgKdePlasmaWindow},
    org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement},
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

use std::time::{Duration, Instant};

use crate::{State, Ud};

/// Cửa sổ mới chờ chừng này rồi mới lên dock: KWin báo cửa sổ cha (của dialog) sau khi đã báo
/// cửa sổ, nên không chờ thì dialog hiện nút riêng một nhịp rồi mới ẩn.
const SETTLE: Duration = Duration::from_millis(200);

// cờ trạng thái của org_kde_plasma_window_management.state
const P_ACTIVE: u32 = 0x1;
const P_MINIMIZED: u32 = 0x2;
const P_ATTENTION: u32 = 0x80;
const P_SKIP_TASKBAR: u32 = 0x1000;

enum Handle {
    Plasma(OrgKdePlasmaWindow),
    Wlr(ZwlrForeignToplevelHandleV1),
}

impl Handle {
    fn id(&self) -> wayland_client::backend::ObjectId {
        match self {
            Handle::Plasma(h) => h.id(),
            Handle::Wlr(h) => h.id(),
        }
    }
}

pub struct Win {
    /// Khoá ổn định trong lần chạy (thứ tự mở cửa sổ).
    pub key: u64,
    handle: Handle,
    /// UUID của cửa sổ trong KWin (để xin luồng hình xem trước).
    pub uuid: Option<String>,
    pub title: String,
    pub app_id: String,
    pub active: bool,
    pub minimized: bool,
    pub attention: bool,
    skip: bool,
    /// Cửa sổ cha (dialog của một app, vd. hộp Open / Save): như Windows, dialog không có nút riêng
    /// trên dock mà thuộc về nút của app cha.
    parent: Option<wayland_client::backend::ObjectId>,
    /// Đã nhận đủ trạng thái ban đầu (trước đó app_id có thể còn rỗng).
    ready: bool,
    /// Lúc nhận đủ trạng thái ban đầu (để chờ `SETTLE`).
    ready_at: Option<Instant>,
    /// Ô của cửa sổ trên dock đã báo cho compositor (để thu nhỏ bay về đúng icon).
    rect_sent: Option<[i32; 4]>,
}

impl Win {
    pub fn visible(&self) -> bool {
        self.ready && !self.skip
    }
}

#[derive(Default)]
pub struct Windows {
    pub list: Vec<Win>,
    next_key: u64,
    /// Thứ tự được kích hoạt gần đây nhất (đầu = mới nhất).
    recent: Vec<u64>,
    /// Có thay đổi từ lần vẽ trước.
    pub changed: bool,
    /// Lần gọi `settled` trước.
    settle_checked: Option<Instant>,
    plasma: Option<OrgKdePlasmaWindowManagement>,
    wlr: Option<ZwlrForeignToplevelManagerV1>,
}

impl Windows {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<State>) -> Windows {
        let mut w = Windows::default();
        match globals.bind::<OrgKdePlasmaWindowManagement, _, _>(qh, 13..=18, Ud) {
            Ok(m) => w.plasma = Some(m),
            Err(_) => match globals.bind::<ZwlrForeignToplevelManagerV1, _, _>(qh, 1..=3, Ud) {
                Ok(m) => w.wlr = Some(m),
                Err(_) => eprintln!(
                    "wdock: compositor không cho biết danh sách cửa sổ \
                     (thiếu org_kde_plasma_window_management và zwlr_foreign_toplevel_manager_v1); \
                     dock chỉ mở được app đã ghim"
                ),
            },
        }
        w
    }

    pub fn backend(&self) -> &'static str {
        if self.plasma.is_some() {
            "org_kde_plasma_window_management"
        } else if self.wlr.is_some() {
            "zwlr_foreign_toplevel_manager_v1"
        } else {
            "none"
        }
    }

    /// Các cửa sổ có ô trên dock: đã sẵn sàng, không "bỏ qua thanh tác vụ", và không phải cửa sổ
    /// con của một cửa sổ đang có trên dock (cha đã đóng hay bị ẩn thì cửa sổ con tự hiện).
    pub fn on_dock(&self) -> impl Iterator<Item = &Win> {
        let now = Instant::now();
        self.list.iter().filter(move |w| w.visible() && w.ready_at.is_some_and(|t| now >= t + SETTLE) && !self.parent_shown(w))
    }

    /// Có cửa sổ vừa hết chờ `SETTLE` kể từ lần gọi trước (dock cần vẽ lại).
    pub fn settled(&mut self, now: Instant) -> bool {
        let since = self.settle_checked.replace(now);
        self.list.iter().filter_map(|w| w.ready_at.map(|t| t + SETTLE)).any(|t| t <= now && since.is_none_or(|s| t > s))
    }

    /// Lúc cửa sổ mới sớm nhất hết chờ `SETTLE` (để vẽ lại dock khi đó).
    pub fn settle_at(&self) -> Option<Instant> {
        let now = Instant::now();
        self.list.iter().filter_map(|w| w.ready_at.map(|t| t + SETTLE)).filter(|t| *t > now).min()
    }

    fn parent_shown(&self, w: &Win) -> bool {
        let Some(p) = &w.parent else { return false };
        self.list.iter().any(|x| &x.handle.id() == p && x.key != w.key && x.visible())
    }

    fn by_id(&mut self, id: &wayland_client::backend::ObjectId) -> Option<&mut Win> {
        self.list.iter_mut().find(|w| &w.handle.id() == id)
    }

    fn add(&mut self, handle: Handle, uuid: Option<String>) {
        self.next_key += 1;
        self.list.push(Win {
            key: self.next_key,
            handle,
            uuid,
            title: String::new(),
            app_id: String::new(),
            active: false,
            minimized: false,
            attention: false,
            skip: false,
            parent: None,
            ready: false,
            ready_at: None,
            rect_sent: None,
        });
    }

    fn remove(&mut self, id: &wayland_client::backend::ObjectId) {
        if let Some(i) = self.list.iter().position(|w| &w.handle.id() == id) {
            let w = self.list.remove(i);
            self.recent.retain(|k| *k != w.key);
            match w.handle {
                Handle::Plasma(h) => h.destroy(),
                Handle::Wlr(h) => h.destroy(),
            }
            self.changed = true;
        }
    }

    fn set_active(&mut self, id: &wayland_client::backend::ObjectId, active: bool) {
        let Some(w) = self.by_id(id) else { return };
        if w.active != active {
            w.active = active;
            if active {
                let k = w.key;
                self.recent.retain(|x| *x != k);
                self.recent.insert(0, k);
            }
        }
    }

    pub fn get(&self, key: u64) -> Option<&Win> {
        self.list.iter().find(|w| w.key == key)
    }

    /// Vị trí trong thứ tự kích hoạt gần đây (nhỏ = mới); cửa sổ chưa từng được kích hoạt xếp sau.
    pub fn recency(&self, key: u64) -> usize {
        self.recent.iter().position(|k| *k == key).unwrap_or(usize::MAX)
    }

    pub fn activate(&self, key: u64, seat: Option<&WlSeat>) {
        let Some(w) = self.get(key) else { return };
        match &w.handle {
            Handle::Plasma(h) => h.set_state(P_ACTIVE | P_MINIMIZED, P_ACTIVE),
            Handle::Wlr(h) => {
                if w.minimized {
                    h.unset_minimized();
                }
                if let Some(s) = seat {
                    h.activate(s);
                }
            }
        }
    }

    pub fn minimize(&self, key: u64) {
        let Some(w) = self.get(key) else { return };
        match &w.handle {
            Handle::Plasma(h) => h.set_state(P_MINIMIZED, P_MINIMIZED),
            Handle::Wlr(h) => h.set_minimized(),
        }
    }

    pub fn close(&self, key: u64) {
        let Some(w) = self.get(key) else { return };
        match &w.handle {
            Handle::Plasma(h) => h.close(),
            Handle::Wlr(h) => h.close(),
        }
    }

    /// Báo cho compositor ô của cửa sổ trên dock (toạ độ logic trong `surface`): hiệu ứng thu nhỏ
    /// bay về đó. Chỉ gửi khi ô đổi.
    pub fn set_rect(&mut self, key: u64, surface: &WlSurface, r: [i32; 4]) {
        let Some(w) = self.list.iter_mut().find(|w| w.key == key) else { return };
        if w.rect_sent == Some(r) {
            return;
        }
        w.rect_sent = Some(r);
        match &w.handle {
            Handle::Plasma(h) => h.set_minimized_geometry(surface, r[0].max(0) as u32, r[1].max(0) as u32, r[2] as u32, r[3] as u32),
            Handle::Wlr(h) => h.set_rectangle(surface, r[0], r[1], r[2], r[3]),
        }
    }

    /// Ô đã báo không còn đúng (vd. dock đổi cỡ): lần sau gửi lại.
    pub fn forget_rects(&mut self) {
        for w in &mut self.list {
            w.rect_sent = None;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// KWin

impl Dispatch2<OrgKdePlasmaWindowManagement, State> for Ud {
    fn event(&self, st: &mut State, mgr: &OrgKdePlasmaWindowManagement, ev: org_kde_plasma_window_management::Event, _: &Connection, qh: &QueueHandle<State>) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = ev {
            let h = mgr.get_window_by_uuid(uuid.clone(), qh, Ud);
            st.windows.add(Handle::Plasma(h), Some(uuid));
        }
    }
}

impl Dispatch2<OrgKdePlasmaWindow, State> for Ud {
    fn event(&self, st: &mut State, h: &OrgKdePlasmaWindow, ev: org_kde_plasma_window::Event, _: &Connection, _: &QueueHandle<State>) {
        use org_kde_plasma_window::Event as E;
        let id = h.id();
        let ws = &mut st.windows;
        match ev {
            E::TitleChanged { title } => {
                if let Some(w) = ws.by_id(&id) {
                    w.title = title;
                }
            }
            E::AppIdChanged { app_id } => {
                if let Some(w) = ws.by_id(&id) {
                    w.app_id = app_id;
                }
            }
            E::StateChanged { flags } => {
                ws.set_active(&id, flags & P_ACTIVE != 0);
                if let Some(w) = ws.by_id(&id) {
                    w.minimized = flags & P_MINIMIZED != 0;
                    w.attention = flags & P_ATTENTION != 0;
                    w.skip = flags & P_SKIP_TASKBAR != 0;
                }
            }
            E::ParentWindow { parent } => {
                if let Some(w) = ws.by_id(&id) {
                    w.parent = parent.map(|p| p.id());
                }
            }
            E::InitialState => {
                if let Some(w) = ws.by_id(&id) {
                    w.ready = true;
                    w.ready_at.get_or_insert_with(Instant::now);
                }
            }
            E::Unmapped => {
                ws.remove(&id);
                return;
            }
            _ => return,
        }
        ws.changed = true;
    }
}

// ---------------------------------------------------------------------------------------------
// wlroots

impl Dispatch2<ZwlrForeignToplevelManagerV1, State> for Ud {
    fn event(&self, st: &mut State, _: &ZwlrForeignToplevelManagerV1, ev: zwlr_foreign_toplevel_manager_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        match ev {
            zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } => st.windows.add(Handle::Wlr(toplevel), None),
            zwlr_foreign_toplevel_manager_v1::Event::Finished => st.windows.wlr = None,
            _ => {}
        }
    }

    fn event_created_child(opcode: u16, qh: &QueueHandle<State>) -> std::sync::Arc<dyn wayland_client::backend::ObjectData> {
        assert_eq!(opcode, zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE);
        qh.make_data::<ZwlrForeignToplevelHandleV1, Ud>(Ud)
    }
}

impl Dispatch2<ZwlrForeignToplevelHandleV1, State> for Ud {
    fn event(&self, st: &mut State, h: &ZwlrForeignToplevelHandleV1, ev: zwlr_foreign_toplevel_handle_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        use zwlr_foreign_toplevel_handle_v1::Event as E;
        let id = h.id();
        let ws = &mut st.windows;
        match ev {
            E::Title { title } => {
                if let Some(w) = ws.by_id(&id) {
                    w.title = title;
                }
            }
            E::AppId { app_id } => {
                if let Some(w) = ws.by_id(&id) {
                    w.app_id = app_id;
                }
            }
            E::State { state } => {
                let flags: Vec<u32> = state.chunks_exact(4).map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]])).collect();
                ws.set_active(&id, flags.contains(&2));
                if let Some(w) = ws.by_id(&id) {
                    w.minimized = flags.contains(&1);
                }
            }
            E::Parent { parent } => {
                if let Some(w) = ws.by_id(&id) {
                    w.parent = parent.map(|p| p.id());
                }
            }
            E::Done => {
                if let Some(w) = ws.by_id(&id) {
                    w.ready = true;
                    w.ready_at.get_or_insert_with(Instant::now);
                }
            }
            E::Closed => {
                ws.remove(&id);
                return;
            }
            _ => return,
        }
        ws.changed = true;
    }
}
