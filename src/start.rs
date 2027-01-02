//! Nút Start và menu Start kiểu Windows 11: ô tìm kiếm (gõ ngay khi mở); trang đầu có các app
//! ghim và mục Đề xuất (app mới cài, file mở gần đây), trang "Mọi ứng dụng" có nhóm app mới cài
//! rồi lưới A–Z; tên người dùng và nút nguồn ở dưới.

use std::collections::HashMap;
use std::time::Instant;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke};
use w11ui::icons::Icon;
use w11ui::{ctxmenu, tokens};

use crate::config::{Config, StartStyle, Style};
use crate::dock::{paint_icon, plate_tile, popup_glass, Action};
use crate::recent::RecentFile;

/// Một app trong menu Start.
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub generic: Option<String>,
    pub icon: Option<String>,
    /// Ghim trên dock.
    pub pinned: bool,
    /// Ghim ở trang đầu của menu Start.
    pub start_pinned: bool,
    /// Lúc được cài (dock thấy lần đầu), giây Unix; 0 = có từ trước.
    pub added: u64,
}

#[derive(Clone, Copy, Debug)]
pub enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// Đã ghim + Đề xuất.
    Home,
    /// Mọi ứng dụng.
    All,
}

/// Lưới app đang vẽ ở đâu (để menu chuột phải và đánh dấu "vừa nhảy tới" đúng chỗ).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Sect {
    Pinned,
    New,
    All,
    Results,
}

/// Giây trượt xuống và mờ đi khi đóng Start.
const CLOSE_S: f32 = 0.15;

pub struct Start {
    pub open: bool,
    query: String,
    opened_at: Option<Instant>,
    power_menu: bool,
    /// Chữ cái vừa chọn trên thanh chữ cái: app được nhảy tới, lúc chọn, còn phải cuộn tới không.
    jump: Option<(String, Instant, bool)>,
    /// Chữ đang được trỏ trên thanh chữ cái (để chỉ nhảy khi đổi chữ).
    hover_letter: Option<char>,
    page: Page,
    /// Lúc đổi trang và chiều trượt (1 = sang phải, -1 = quay lại).
    page_at: Option<(Instant, f32)>,
    /// File mở gần đây, đọc mỗi lần mở menu.
    recent: Vec<RecentFile>,
    /// Start screen: vị trí cuộn ngang của các nhóm tile.
    scroll: f32,
    /// Start screen: tile đang được kéo.
    drag: Option<metro::Drag>,
    /// Start screen: nhóm đang đổi tên (chỉ số, chữ đang gõ).
    rename: Option<(usize, String)>,
    /// Start screen: nội dung live của các tile (khoá `live::key`), do dock đặt khi đổi.
    pub live: HashMap<String, w11ui::tile::Tile>,
    /// Start screen: frame đang hiện của từng tile (chỉ số, lúc lên, đã lật lần nào chưa).
    flips: HashMap<String, (usize, f64, bool)>,
    /// Start screen: ảnh nền đã tìm cho lần mở này (lúc mở, kiểu nền, ảnh tự chọn → ảnh).
    bg: Option<((Option<Instant>, crate::config::StartBg, String), Option<std::path::PathBuf>)>,
    /// Start screen trên ảnh nền: bản mờ của ảnh, phần uv phủ màn hình, ô màn hình (dock đặt mỗi khung).
    pub frost: Option<(egui::TextureId, Rect, Rect)>,
    /// Start screen, trang Ứng dụng: vị trí cuộn ngang.
    apps_scroll: f32,
    /// Trang Ứng dụng (Start screen) / Mọi ứng dụng (menu Start): đang thu nhỏ thành lưới chữ
    /// cái (Start screen: bấm một chữ đầu nhóm; menu Start: bấm thanh chữ cái).
    zoom: bool,
    /// Start screen, trang Ứng dụng: nhóm cần cuộn tới (chọn trong lưới chữ cái).
    apps_jump: Option<char>,
    /// Start screen: tile vừa bấm đang phóng lên phủ màn hình trước khi Start screen tắt.
    launch: Option<metro::LaunchFx>,
    /// Đang đóng (lúc bắt đầu, hệ số hoạt ảnh của KDE): trượt xuống và mờ đi rồi mới tắt.
    closing: Option<(Instant, f32)>,
    /// Start screen: lúc các tile bắt đầu lật vào (Turnstile): lúc mở, hay lúc mở lại giữa chừng
    /// khi chúng đang lật ra.
    turn_in_at: Option<Instant>,
}

#[path = "metro.rs"]
mod metro;

/// Nhóm chữ cái của một app: chữ đầu của tên đã bỏ dấu (A–Z), còn lại là '#'.
fn letter(name: &str) -> char {
    match fold(name).chars().next() {
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase(),
        _ => '#',
    }
}

const W: f32 = 640.0;
const H: f32 = 660.0;
const COLS: usize = 6;
const TILE_H: f32 = 88.0;
/// Số hàng app ghim thấy cùng lúc (nhiều hơn thì cuộn).
const PIN_ROWS: usize = 3;
/// Hàng của mục Đề xuất.
const REC_ROWS: usize = 3;
const REC_H: f32 = 54.0;
/// App cài trong khoảng này được tính là mới (giây).
const NEW_SECS: u64 = 30 * 86400;
/// Số app mới hiện ở đầu trang Mọi ứng dụng (và tối đa ở Đề xuất).
const NEW_MAX: usize = 3;

/// Bỏ dấu tiếng Việt (và hoa / thường) để "trinh duyet" tìm ra "Trình duyệt".
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            c => c,
        })
        .collect()
}

/// Điểm khớp của app với chuỗi tìm (càng nhỏ càng khớp), `None` = không khớp.
fn score(a: &AppEntry, q: &str) -> Option<u8> {
    let name = fold(&a.name);
    if name.starts_with(q) {
        return Some(0);
    }
    if name.split_whitespace().any(|w| w.starts_with(q)) {
        return Some(1);
    }
    if name.contains(q) {
        return Some(2);
    }
    if a.generic.as_deref().is_some_and(|g| fold(g).contains(q)) {
        return Some(3);
    }
    fold(&a.id).contains(q).then_some(4)
}

/// Tên hiển thị của người dùng: trường GECOS trong /etc/passwd, không có thì tên đăng nhập.
fn user_name() -> String {
    let login = std::env::var("USER").unwrap_or_default();
    if let Ok(t) = std::fs::read_to_string("/etc/passwd") {
        for l in t.lines() {
            let f: Vec<&str> = l.split(':').collect();
            if f.len() > 4 && f[0] == login {
                let full = f[4].split(',').next().unwrap_or("").trim();
                if !full.is_empty() {
                    return full.to_string();
                }
            }
        }
    }
    login
}

/// "Vừa xong", "5 phút trước", "Hôm qua"… cho thời điểm `when` (giây Unix).
fn ago(now: u64, when: u64) -> String {
    let s = now.saturating_sub(when);
    match s {
        0..60 => t!("start.just_now"),
        60..3600 => t!("start.min_ago", n = s / 60),
        3600..86400 => t!("start.hours_ago", n = s / 3600),
        86400..172800 => t!("start.yesterday"),
        _ => t!("start.days_ago", n = s / 86400),
    }
}

/// Mục của phần Đề xuất.
enum Rec<'a> {
    App(&'a AppEntry),
    File(&'a RecentFile),
}

/// Những thứ cần để vẽ một ô.
struct Look<'a> {
    ctx: &'a egui::Context,
    col: &'a tokens::Colors,
    cfg: &'a Config,
    dark: bool,
    tex_px: u32,
    now: u64,
    /// Số cột của lưới app.
    cols: usize,
    /// Start screen đang nằm trên ảnh nền: tile có thêm lớp nền để chữ trên tile đọc được.
    picture: bool,
    /// Bản mờ của ảnh nền (xem `Start::frost`), cho tile kính mờ.
    frost: Option<(egui::TextureId, Rect, Rect)>,
}

impl Look<'_> {
    fn is_new(&self, a: &AppEntry) -> bool {
        a.added > 0 && self.now.saturating_sub(a.added) < NEW_SECS
    }
}

impl Start {
    pub fn new() -> Start {
        Start {
            open: false,
            query: String::new(),
            opened_at: None,
            power_menu: false,
            jump: None,
            hover_letter: None,
            page: Page::Home,
            page_at: None,
            recent: vec![],
            scroll: 0.0,
            drag: None,
            rename: None,
            live: HashMap::new(),
            flips: HashMap::new(),
            bg: None,
            frost: None,
            apps_scroll: 0.0,
            zoom: false,
            apps_jump: None,
            launch: None,
            closing: None,
            turn_in_at: None,
        }
    }

    /// Nút Start / phím Meta: mở, hay đóng (có hoạt ảnh). Bấm lúc đang đóng thì mở lại.
    pub fn toggle(&mut self, cfg: &Config) {
        if self.open && self.closing.take().is_some() {
            return;
        }
        // đang lật ra (đóng, hay mở app): lật vào lại ngay, nền không tắt đi rồi hiện lại
        if self.open && self.launch.take().is_some() {
            self.turn_in_at = Some(Instant::now());
            return;
        }
        if self.open {
            return self.close(cfg);
        }
        self.open = true;
        self.query.clear();
        // WDOCK_QUERY: điền sẵn ô tìm kiếm (để thử hiển thị chữ)
        if let Ok(q) = std::env::var("WDOCK_QUERY") {
            self.query = q;
        }
        self.opened_at = Some(Instant::now());
        self.turn_in_at = self.opened_at;
        self.power_menu = false;
        self.jump = None;
        // WDOCK_PAGE=all: mở thẳng trang Mọi ứng dụng; =letters: trang đó đã thu nhỏ (để thử)
        let test_page = std::env::var("WDOCK_PAGE").unwrap_or_default();
        self.page = if test_page == "all" || test_page == "letters" { Page::All } else { Page::Home };
        self.page_at = None;
        self.recent = crate::recent::load(REC_ROWS * 2);
        self.drag = None;
        self.rename = None;
        self.apps_scroll = 0.0;
        self.zoom = test_page == "letters";
        self.apps_jump = None;
    }

    /// Ảnh nền của Start screen theo cấu hình (`None`: nền màu). Tìm lại mỗi lần mở: hình nền
    /// desktop có thể đã đổi (vd. WSlides).
    pub fn background(&mut self, ctx: &egui::Context, cfg: &Config, dark: bool) -> Option<std::path::PathBuf> {
        use crate::config::StartBg;
        let key = (self.opened_at, cfg.start_background, cfg.start_picture.clone());
        if self.bg.as_ref().is_none_or(|(k, _)| *k != key) {
            let p = match cfg.start_background {
                StartBg::Color => None,
                StartBg::Wallpaper => crate::wallpaper::current(dark),
                StartBg::Picture => crate::wallpaper::resolve(std::path::Path::new(&cfg.start_picture), dark),
            };
            // ảnh cũ không dùng nữa: bỏ khỏi bộ nhớ (ảnh nền cỡ màn hình, vài chục MB)
            if let Some((_, Some(old))) = &self.bg {
                if p.as_ref() != Some(old) {
                    ctx.forget_image(&crate::wallpaper::uri(old));
                }
            }
            self.bg = Some((key, p));
        }
        self.bg.as_ref().and_then(|(_, p)| p.clone())
    }

    /// Mới mở (bỏ qua cú bấm vừa mở menu khi xét "bấm ra ngoài").
    pub fn just_opened(&self) -> bool {
        self.opened_at.is_some_and(|t| t.elapsed().as_millis() < 150)
    }

    /// Trang Mọi ứng dụng: nhóm app mới cài, lưới A–Z, thanh chữ cái bên phải. Trả (đã mở app,
    /// bấm Quay lại).
    fn all_page(&mut self, ui: &mut egui::Ui, look: &Look, list: &[(u8, &AppEntry)], fresh: &[&AppEntry], acts: &mut Vec<Action>) -> (bool, bool) {
        let col = look.col;
        let mut close = false;
        let back = header(ui, look, &t!("start.all_apps"), Some((&t!("start.back"), true)));
        // thanh chữ cái bên phải
        let strip_w = 22.0;
        let grid_rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width() - strip_w, ui.available_height()));
        let strip = Rect::from_min_max(pos2(grid_rect.right() + 4.0, grid_rect.top()), pos2(grid_rect.right() + strip_w, grid_rect.bottom()));
        let (clicked, hovered) = alphabet(ui, strip, list, col);
        // bấm thanh chữ cái: lưới chữ to bằng cả vùng app, chữ dễ chọn (như Windows)
        if clicked {
            self.zoom = !self.zoom;
        }
        if self.zoom {
            self.all_letters(ui, look, grid_rect, list);
            return (false, back);
        }
        if hovered.is_none() {
            self.hover_letter = None;
        }
        // rê tới chữ nào nhảy tới đó (chỉ khi đổi chữ, không cuộn lại mỗi khung)
        if let Some((id, c)) = hovered.filter(|(_, c)| self.hover_letter != Some(*c)) {
            self.hover_letter = Some(c);
            if self.jump.as_ref().is_none_or(|(j, _, _)| *j != id) {
                self.jump = Some((id, Instant::now(), true));
            }
        }
        let all: Vec<&AppEntry> = list.iter().map(|(_, a)| *a).collect();
        let mut grid_ui = ui.new_child(egui::UiBuilder::new().max_rect(grid_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        egui::ScrollArea::vertical().id_salt("start-all").max_height(grid_rect.height()).auto_shrink([false, false]).show(&mut grid_ui, |ui| {
            if !fresh.is_empty() {
                sub_header(ui, look, &t!("start.new_apps"));
                close |= grid(ui, look, fresh, Sect::New, &mut None, acts);
                ui.add_space(6.0);
                sub_header(ui, look, &t!("start.a_z"));
            }
            if all.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(t!("start.none")).color(col.text_secondary)));
            }
            close |= grid(ui, look, &all, Sect::All, &mut self.jump, acts);
        });
        (close, back)
    }

    /// Nút nguồn ở `pb` và menu của nó. Trả đã chọn một lệnh (đóng Start).
    fn power_button(&mut self, ui: &mut egui::Ui, look: &Look, pb: Rect, below: bool, acts: &mut Vec<Action>) -> bool {
        let (ctx, col) = (look.ctx, look.col);
        let mut close = false;
        let presp = ui.interact(pb, Id::unique("power"), Sense::click());
        let ph = ctx.animate_bool_with_time(Id::unique("power-hover"), presp.hovered() || self.power_menu, 0.12);
        if ph > 0.0 {
            let fill = if presp.is_pointer_button_down_on() { col.subtle_pressed } else { col.subtle_hover };
            ui.painter().rect_filled(pb, CornerRadius::same(6), fill.gamma_multiply(ph));
        }
        paint_power(ui.painter(), pb.shrink(10.0), col.text_primary);
        if presp.clicked() {
            self.power_menu = !self.power_menu;
        }
        if self.power_menu {
            let pm = egui::Area::new(Id::unique("power_menu"))
                .order(egui::Order::Tooltip)
                // menu mở lên trên nút (nút ở chân menu Start), hay xuống dưới (đầu Start screen)
                .pivot(if below { Align2::RIGHT_TOP } else { Align2::RIGHT_BOTTOM })
                .fixed_pos(if below { pos2(pb.right(), pb.bottom() + 4.0) } else { pos2(pb.right(), pb.top() - 4.0) })
                .show(ctx, |ui| {
                    ctxmenu::panel(ui, |ui| {
                        let mut chosen = None;
                        for (p, key, icon) in [
                            (Power::Lock, "power.lock", Icon::Keyboard),
                            (Power::Sleep, "power.sleep", Icon::Clock),
                            (Power::SignOut, "power.sign_out", Icon::Back),
                            (Power::Restart, "power.restart", Icon::Refresh),
                            (Power::ShutDown, "power.shut_down", Icon::Close),
                        ] {
                            if ctxmenu::item(ui, Some(icon), &t!(key), "", true).clicked() {
                                chosen = Some(p);
                            }
                        }
                        chosen
                    })
                });
            if let Some(p) = pm.inner {
                acts.push(Action::Power(p));
                close = true;
            } else if ctx.input(|i| i.pointer.any_pressed())
                && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !pm.response.rect.contains(p) && !pb.contains(p))
            {
                self.power_menu = false;
            }
        }
        close
    }

    /// Lưới chữ cái của trang Mọi ứng dụng, phủ cả vùng app `area`: 27 ô (# A–Z) to nhất vừa
    /// vùng đó. Bấm chữ có app: về danh sách, nhảy tới app đầu của chữ; bấm chỗ trống: về danh
    /// sách.
    fn all_letters(&mut self, ui: &mut egui::Ui, look: &Look, area: Rect, list: &[(u8, &AppEntry)]) {
        let (ctx, col) = (look.ctx, look.col);
        let letters: Vec<char> = std::iter::once('#').chain('A'..='Z').collect();
        let gap = tokens::SPACE_4;
        // số cột cho ô vuông to nhất
        let (cols, cell) = (3..=9)
            .map(|c: usize| {
                let rows = letters.len().div_ceil(c) as f32;
                (c, ((area.width() + gap) / c as f32).min((area.height() + gap) / rows) - gap)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((5, 48.0));
        let cell = cell.min(120.0);
        let rows = letters.len().div_ceil(cols);
        let size = vec2(cols as f32 * (cell + gap) - gap, rows as f32 * (cell + gap) - gap);
        let at = pos2(area.center().x - size.x / 2.0, area.top() + ((area.height() - size.y) / 2.0).max(0.0));
        let shown = ctx.animate_bool_with_time(Id::unique("start-letters-shown"), true, 0.12);
        let p = ui.painter().clone();
        let mut pick = None;
        for (i, &c) in letters.iter().enumerate() {
            let r = Rect::from_min_size(at + vec2((i % cols) as f32 * (cell + gap), (i / cols) as f32 * (cell + gap)), vec2(cell, cell));
            let first = list.iter().find(|(_, a)| letter(&a.name) == c).map(|(_, a)| a.id.clone());
            let id = Id::unique(("start-letters", c));
            let resp = ui.interact(r, id, if first.is_some() { Sense::click() } else { Sense::hover() });
            let hov = ctx.animate_bool_with_time(id.with("hov"), first.is_some() && resp.hovered(), 0.1);
            if hov > 0.0 {
                let fill = if resp.is_pointer_button_down_on() { col.subtle_pressed } else { col.subtle_hover };
                p.rect_filled(r, CornerRadius::same(tokens::RADIUS_LG as u8), fill.gamma_multiply(hov * shown));
            }
            let color = if first.is_some() { col.text_primary.lerp_to_gamma(col.accent, hov) } else { col.text_disabled };
            p.text(r.center(), Align2::CENTER_CENTER, c, FontId::new((cell * 0.4).clamp(16.0, 32.0), w11ui::style::bold()), color.gamma_multiply(shown));
            if resp.clicked() {
                pick = first;
            }
        }
        if let Some(id) = pick {
            self.jump = Some((id, Instant::now(), true));
            self.zoom = false;
        } else if ctx.input(|i| i.pointer.any_click()) && ctx.pointer_hover_pos().is_some_and(|pp| area.contains(pp) && !Rect::from_min_size(at, size).contains(pp)) {
            self.zoom = false;
        }
    }

    fn go(&mut self, page: Page) {
        self.zoom = false;
        if self.page != page {
            self.page_at = Some((Instant::now(), if page == Page::All { 1.0 } else { -1.0 }));
            self.page = page;
            self.jump = None;
            self.hover_letter = None;
        }
    }

    /// Đóng Start: menu và Start screen trượt xuống, mờ đi trong `CLOSE_S` giây; Start screen
    /// với Turnstile thì các tile lật ra như lúc mở app. KDE tắt hoạt ảnh thì tắt ngay.
    pub fn close(&mut self, cfg: &Config) {
        if !self.open || self.closing.is_some() || self.launch.is_some() {
            return;
        }
        let factor = crate::live::anim_factor();
        if factor <= 0.0 {
            self.open = false;
            self.drag = None;
            return;
        }
        self.power_menu = false;
        self.drag = None;
        let metro = cfg.start_style == StartStyle::Metro;
        if metro && cfg.tile_anim == crate::config::TileAnim::Turnstile && self.page == Page::Home && self.query.is_empty() {
            self.launch = Some(metro::LaunchFx::close(factor));
            return;
        }
        self.closing = Some((Instant::now(), factor));
    }

    /// Đang mở ra hay đang đóng lại (nền mờ phía sau chưa nên bật: nó không mờ dần theo được).
    pub fn moving(&self) -> bool {
        self.closing.is_some() || self.opened_at.is_some_and(|t| t.elapsed().as_secs_f32() < 0.18)
    }

    /// Đang đóng: hết giờ thì tắt hẳn (trả `true`: không vẽ nữa), chưa thì vẽ lại khung sau.
    fn closing_done(&mut self, ctx: &egui::Context) -> bool {
        let Some((at, f)) = self.closing else { return false };
        if at.elapsed().as_secs_f32() >= CLOSE_S * f {
            self.closing = None;
            self.open = false;
            return true;
        }
        ctx.request_repaint();
        false
    }

    /// Độ hiện của Start lúc vừa mở (0..1) và lúc đang đóng (1..0); cho cả nền phủ màn hình
    /// mà dock vẽ.
    pub fn fade_in(&self, ctx: &egui::Context) -> f32 {
        let t = self.opened_at.map_or(1.0, |at| (at.elapsed().as_secs_f32() / 0.18).min(1.0));
        if t < 1.0 {
            ctx.request_repaint();
        }
        let open = 1.0 - (1.0 - t).powi(3);
        let close = self.closing.map_or(1.0, |(at, f)| {
            let u = (at.elapsed().as_secs_f32() / (CLOSE_S * f)).min(1.0);
            1.0 - u * u
        });
        open.min(close)
    }

    /// App khớp chuỗi tìm (hoặc mọi app), xếp theo điểm rồi theo tên đã bỏ dấu.
    fn matches<'a>(&mut self, apps: &'a [AppEntry]) -> (String, Vec<(u8, &'a AppEntry)>) {
        let q = fold(self.query.trim());
        let mut list: Vec<(u8, &AppEntry)> = apps.iter().filter_map(|a| if q.is_empty() { Some((0, a)) } else { score(a, &q).map(|s| (s, a)) }).collect();
        // xếp theo tên đã bỏ dấu: "Điện thoại" nằm cùng nhóm D, không bị đẩy xuống cuối
        list.sort_by_cached_key(|(sc, a)| (*sc, fold(&a.name)));
        if !q.is_empty() {
            self.jump = None;
        }
        (q, list)
    }

    /// App mới cài gần đây (mới nhất trước), tối đa [`NEW_MAX`].
    fn fresh<'a>(look: &Look, apps: &'a [AppEntry]) -> Vec<&'a AppEntry> {
        let mut fresh: Vec<&AppEntry> = apps.iter().filter(|a| look.is_new(a)).collect();
        fresh.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.name.cmp(&b.name)));
        fresh.truncate(NEW_MAX);
        fresh
    }

    /// Enter: đang tìm thì mở kết quả đầu; đã nhảy tới chữ cái thì mở app đang được đánh dấu.
    fn enter_pick(&self, ui: &egui::Ui, q: &str, list: &[(u8, &AppEntry)], acts: &mut Vec<Action>) -> bool {
        if !ui.input(|i| i.key_pressed(Key::Enter)) {
            return false;
        }
        let pick = if !q.is_empty() {
            list.first().map(|(_, a)| *a)
        } else if self.page == Page::All {
            self.jump.as_ref().and_then(|(id, _, _)| list.iter().find(|(_, a)| &a.id == id)).map(|(_, a)| *a)
        } else {
            None
        };
        if let Some(a) = pick {
            acts.push(Action::Open(a.id.clone()));
        }
        pick.is_some()
    }

    /// Vẽ Start; `anchor` = góc dưới bên trái của menu, `free` = chỗ cho Start screen (cả màn
    /// hình trừ dải của dock). Trả về ô của Start.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ctx: &egui::Context, anchor: Pos2, free: Rect, screen: Rect, apps: &[AppEntry], cfg: &Config, acts: &mut Vec<Action>) -> Rect {
        if self.closing_done(ctx) {
            return Rect::NOTHING;
        }
        let acts_before = acts.len();
        // đã đang đóng từ trước khung này: không làm gì theo cú bấm nữa (cú bấm mở app vừa làm
        // nó đóng thì vẫn phải mở app)
        let was_closing = self.closing.is_some();
        if cfg.start_style == StartStyle::Metro {
            let r = self.screen_ui(ctx, free, apps, cfg, acts);
            if was_closing {
                acts.truncate(acts_before);
            }
            return r;
        }
        let fade = self.fade_in(ctx);
        let dark = ctx.global_style().visuals.dark_mode;
        let col = tokens::colors(&ctx.global_style().visuals);
        let look = Look { ctx, col: &col, cfg, dark, tex_px: (40.0 * ctx.pixels_per_point()).ceil() as u32, now: crate::apps::now(), cols: COLS, picture: false, frost: None };
        let (q, list) = self.matches(apps);
        let pins: Vec<&AppEntry> = cfg.start_pins().iter().filter_map(|id| apps.iter().find(|a| &a.id == id)).collect();
        let fresh = Self::fresh(&look, apps);
        let mut close = false;
        let mut go = None;

        let area = egui::Area::new(Id::unique("start"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            // mở: trượt lên và hiện dần; đóng: ngược lại
            .fixed_pos(anchor + vec2(0.0, (1.0 - fade) * 16.0))
            .constrain_to(screen.shrink(8.0).translate(vec2(0.0, (1.0 - fade) * 16.0)))
            .show(ctx, |ui| {
                ui.multiply_opacity(fade);
                let radius = CornerRadius::same(12);
                let fill = if dark { Color32::from_rgba_unmultiplied(36, 36, 36, 246) } else { Color32::from_rgba_unmultiplied(242, 242, 242, 248) };
                let glass = cfg.style == Style::Glass;
                let slot = ui.painter().add(egui::Shape::Noop);
                let mut frame = egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, col.stroke_hairline))
                    .corner_radius(radius)
                    .shadow(tokens::shadow_flyout(dark))
                    .inner_margin(egui::Margin { left: 24, right: 24, top: 24, bottom: 0 });
                if glass {
                    frame = frame.fill(Color32::TRANSPARENT).stroke(Stroke::NONE).shadow(egui::Shadow::NONE);
                }
                let fr = frame
                    .show(ui, |ui| {
                        ui.set_width(W - 48.0);
                        ui.set_height(H - 24.0);
                        search_field(ui, &mut self.query, f32::INFINITY, true);
                        close |= self.enter_pick(ui, &q, &list, acts);
                        ui.add_space(18.0);

                        // thân menu (trên thanh dưới cùng), trượt nhẹ và hiện dần khi đổi trang
                        let body = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ui.available_height() - 64.0));
                        let t = self.page_at.map_or(1.0, |(at, _)| (at.elapsed().as_secs_f32() / 0.2).min(1.0));
                        if t < 1.0 {
                            ctx.request_repaint();
                        }
                        let e = 1.0 - (1.0 - t).powi(3);
                        let off = (1.0 - e) * 32.0 * self.page_at.map_or(0.0, |(_, d)| d);
                        {
                        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body.translate(vec2(off, 0.0))).layout(egui::Layout::top_down(egui::Align::Min)));
                        body_ui.set_clip_rect(body.expand2(vec2(8.0, 2.0)).intersect(ui.clip_rect()));
                        body_ui.multiply_opacity(e);
                        let ui = &mut body_ui;

                        if !q.is_empty() {
                            close |= results(ui, &look, &list, acts);
                        } else if self.page == Page::Home {
                            if header(ui, &look, &t!("start.pinned"), Some((&t!("start.all_apps"), false))) {
                                go = Some(Page::All);
                            }
                            // tắt Đề xuất: phần app ghim chiếm hết chỗ
                            let pin_h = if cfg.recommended { TILE_H * PIN_ROWS as f32 + 4.0 } else { ui.available_height() };
                            let (pin_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), pin_h), Sense::hover());
                            let mut pin_ui = ui.new_child(egui::UiBuilder::new().max_rect(pin_rect).layout(egui::Layout::top_down(egui::Align::Min)));
                            if pins.is_empty() {
                                pin_ui.add_space(pin_h / 2.0 - 10.0);
                                pin_ui.vertical_centered(|ui| ui.label(egui::RichText::new(t!("start.pinned_empty")).color(col.text_secondary)));
                            } else {
                                egui::ScrollArea::vertical().id_salt("start-pinned").max_height(pin_h).auto_shrink([false, false]).show(&mut pin_ui, |ui| {
                                    close |= grid(ui, &look, &pins, Sect::Pinned, &mut None, acts);
                                });
                            }
                            if cfg.recommended {
                            ui.add_space(10.0);
                            header(ui, &look, &t!("start.recommended"), None);
                            let recs: Vec<Rec> = fresh.iter().map(|a| Rec::App(a)).chain(self.recent.iter().map(Rec::File)).take(REC_ROWS * 2).collect();
                            if recs.is_empty() {
                                ui.add_space(28.0);
                                ui.vertical_centered(|ui| ui.label(egui::RichText::new(t!("start.recommended_empty")).color(col.text_secondary)));
                            }
                            let w = (ui.available_width() / 2.0).floor();
                            for pair in recs.chunks(2) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    for r in pair {
                                        close |= rec_item(ui, &look, r, vec2(w, REC_H), acts);
                                    }
                                });
                            }
                            }
                        } else {
                            let (c, back) = self.all_page(ui, &look, &list, &fresh, acts);
                            close |= c;
                            if back {
                                go = Some(Page::Home);
                            }
                        }
                        }
                        // thanh dưới: người dùng + nút nguồn
                        let bottom = Rect::from_min_max(pos2(ui.min_rect().left() - 24.0, ui.max_rect().bottom() - 60.0), pos2(ui.max_rect().right() + 24.0, ui.max_rect().bottom()));
                        let p = ui.painter();
                        let foot = if dark { Color32::from_black_alpha(40) } else { Color32::from_black_alpha(10) };
                        p.rect_filled(bottom, CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 }, foot);
                        p.line_segment([bottom.left_top(), bottom.right_top()], Stroke::new(1.0, col.stroke_hairline));
                        let av = Rect::from_center_size(pos2(bottom.left() + 48.0, bottom.center().y), vec2(32.0, 32.0));
                        p.circle_filled(av.center(), 16.0, col.fill_control);
                        w11ui::icons::paint(p, av.shrink(8.0), Icon::Home, col.text_primary);
                        p.text(pos2(av.right() + 12.0, av.center().y), Align2::LEFT_CENTER, user_name(), FontId::proportional(tokens::TEXT_BODY), col.text_primary);
                        let pb = Rect::from_center_size(pos2(bottom.right() - 48.0, bottom.center().y), vec2(36.0, 36.0));
                        close |= self.power_button(ui, &look, pb, false, acts);
                    });
                if glass {
                    popup_glass(ui.painter(), slot, fr.response.rect, 12.0, dark, cfg);
                }
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.power_menu {
                self.power_menu = false;
            } else if self.zoom && self.page == Page::All {
                self.zoom = false;
            } else {
                close = true;
            }
        }
        if let Some(p) = go {
            self.go(p);
        }
        if was_closing {
            acts.truncate(acts_before);
        } else if close {
            self.close(cfg);
        }
        area.response.rect
    }
}

/// Dòng tiêu đề của một phần ("Đã ghim", "Mọi ứng dụng"…), có thể kèm nút nhỏ bên phải
/// (`back`: mũi tên quay lại ở trước chữ, không thì dấu › ở sau). Trả nút đó có được bấm không.
fn header(ui: &mut egui::Ui, look: &Look, title: &str, button: Option<(&str, bool)>) -> bool {
    let col = look.col;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 4.0, r.center().y), Align2::LEFT_CENTER, title, FontId::new(14.0, w11ui::style::bold()), col.text_primary);
    let mut clicked = false;
    if let Some((text, back)) = button {
        let font = FontId::proportional(tokens::TEXT_SMALL);
        let g = ui.painter().layout_no_wrap(text.to_string(), font, col.text_primary);
        let w = g.size().x + 12.0 + 12.0 + 6.0;
        let br = Rect::from_min_size(pos2(r.right() - w, r.center().y - 12.0), vec2(w, 24.0));
        let resp = ui.interact(br, Id::unique(("start-hdr-btn", text)), Sense::click());
        let hov = look.ctx.animate_bool_with_time(Id::unique(("start-hdr-hov", text)), resp.hovered(), 0.12);
        let fill = if resp.is_pointer_button_down_on() { col.fill_control_pressed } else { col.fill_control.lerp_to_gamma(col.fill_control_hover, hov) };
        ui.painter().rect(br, CornerRadius::same(4), fill, Stroke::new(1.0, col.stroke_hairline), egui::StrokeKind::Inside);
        let p = ui.painter();
        if back {
            w11ui::icons::paint(p, Rect::from_center_size(pos2(br.left() + 14.0, br.center().y), vec2(10.0, 10.0)), Icon::Back, col.text_primary);
            p.galley(pos2(br.left() + 24.0, br.center().y - g.size().y / 2.0), g, col.text_primary);
        } else {
            p.galley(pos2(br.left() + 10.0, br.center().y - g.size().y / 2.0), g, col.text_primary);
            w11ui::icons::paint(p, Rect::from_center_size(pos2(br.right() - 13.0, br.center().y), vec2(10.0, 10.0)), Icon::ChevronRight, col.text_primary);
        }
        clicked = resp.clicked();
    }
    ui.add_space(4.0);
    clicked
}

/// Ô tìm kiếm; `focus`: giữ phím ở ô này (gõ là tìm ngay khi mở).
fn search_field(ui: &mut egui::Ui, query: &mut String, width: f32, focus: bool) {
    let te = egui::TextEdit::singleline(query)
        .hint_text(t!("start.search"))
        .desired_width(width)
        .margin(egui::Margin::symmetric(12, 8))
        .font(FontId::proportional(14.0));
    let out = te.show(ui);
    // nhớ chữ quanh con trỏ cho bộ gõ (tiếng Việt qua fcitx5 / ibus)
    w11ui::textinput::field(ui, &out, query);
    let r = out.response;
    if focus && !r.has_focus() {
        r.request_focus();
    }
}

/// Kết quả tìm: lưới app khớp, hoặc dòng "không thấy". Trả đã mở app.
fn results(ui: &mut egui::Ui, look: &Look, list: &[(u8, &AppEntry)], acts: &mut Vec<Action>) -> bool {
    header(ui, look, &t!("start.results"), None);
    let found: Vec<&AppEntry> = list.iter().map(|(_, a)| *a).collect();
    let mut close = false;
    egui::ScrollArea::vertical().id_salt("start-results").auto_shrink([false, false]).show(ui, |ui| {
        if found.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(t!("start.none")).color(look.col.text_secondary)));
        }
        close |= grid(ui, look, &found, Sect::Results, &mut None, acts);
    });
    close
}

/// Tiêu đề nhỏ trong một danh sách ("Mới cài đặt", "A–Z").
fn sub_header(ui: &mut egui::Ui, look: &Look, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, title, FontId::new(tokens::TEXT_SMALL, w11ui::style::bold()), look.col.text_secondary);
}

/// Lưới app `COLS` cột. Trả có cần đóng menu không (đã mở app).
fn grid(ui: &mut egui::Ui, look: &Look, apps: &[&AppEntry], sect: Sect, jump: &mut Option<(String, Instant, bool)>, acts: &mut Vec<Action>) -> bool {
    let cols = look.cols.max(1);
    let size = vec2((ui.available_width() / cols as f32).floor(), TILE_H);
    let mut close = false;
    for (r, row) in apps.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (c, a) in row.iter().enumerate() {
                close |= tile(ui, look, a, sect, r * cols + c, size, jump.as_mut(), acts);
            }
        });
    }
    close
}

/// Một ô app: icon trên khung như dock, tên ở dưới; menu chuột phải để ghim / bỏ ghim.
#[allow(clippy::too_many_arguments)]
fn tile(ui: &mut egui::Ui, look: &Look, a: &AppEntry, sect: Sect, index: usize, size: egui::Vec2, jump: Option<&mut (String, Instant, bool)>, acts: &mut Vec<Action>) -> bool {
    let (ctx, col) = (look.ctx, look.col);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    // trỏ vào: nền hiện dần, icon nhích lên và to nhẹ; bấm giữ: icon lún xuống
    let hov = ctx.animate_bool_with_time(Id::unique(("start-tile", sect, &a.id)), resp.hovered(), 0.12);
    let down = resp.is_pointer_button_down_on();
    if hov > 0.0 {
        let fill = if down { col.subtle_pressed } else { col.subtle_hover };
        p.rect_filled(rect.shrink(2.0), CornerRadius::same(6), fill.gamma_multiply(hov));
    }
    if let Some((id, at, scroll)) = jump {
        if *id == a.id {
            if std::mem::take(scroll) {
                ui.scroll_to_rect(rect, Some(egui::Align::TOP));
            }
            // đánh dấu app vừa nhảy tới: nền nhấn nhạt + viền màu nhấn
            let fade = (1.0 - at.elapsed().as_secs_f32() / 2.5).max(0.35);
            p.rect(rect.shrink(2.0), CornerRadius::same(6), col.accent.gamma_multiply(0.12 * fade), Stroke::new(1.5, col.accent.gamma_multiply(fade)), egui::StrokeKind::Inside);
            if fade > 0.35 {
                ctx.request_repaint();
            }
        }
    }
    let isz = 36.0 * (1.0 + 0.08 * hov) * if down { 0.92 } else { 1.0 };
    let ir = Rect::from_center_size(pos2(rect.center().x, rect.top() + 28.0 - 2.0 * hov), vec2(isz, isz));
    // khung như trên dock: icon đủ kiểu đứng trên cùng một nền
    p.add(plate_tile(ctx, ir, look.tex_px, col, look.cfg));
    paint_icon(ctx, p, ir, a.icon.as_deref(), &a.id, look.tex_px, look.dark);
    // app mới cài: chấm màu nhấn ở góc icon (ở nhóm "Mới cài đặt" thì đã rõ, không cần)
    if sect != Sect::New && look.is_new(a) {
        p.circle(ir.right_top() + vec2(-1.0, 1.0), 4.0, col.accent, Stroke::new(1.5, col.surface_window));
    }
    let font = FontId::proportional(tokens::TEXT_CAPTION);
    let mut job = egui::text::LayoutJob::simple(a.name.clone(), font, col.text_primary, rect.width() - 8.0);
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let g = ui.fonts_mut(|f| f.layout_job(job));
    p.galley(pos2(rect.center().x, rect.top() + 52.0), g, col.text_primary);
    let mut close = false;
    if resp.clicked() {
        acts.push(Action::Open(a.id.clone()));
        close = true;
    }
    resp.context_menu(|ui| {
        ctxmenu::begin(ui);
        if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.open"), "", true).clicked() {
            acts.push(Action::Open(a.id.clone()));
            close = true;
            ui.close();
        }
        if sect == Sect::Pinned && index > 0 && ctxmenu::item(ui, Some(Icon::Up), &t!("start.move_front"), "", true).clicked() {
            acts.push(Action::StartFront(a.id.clone()));
            ui.close();
        }
        app_pin_items(ui, a, acts);
    });
    close
}

/// Các mục ghim / bỏ ghim (menu Start, dock) trong menu chuột phải của một app.
fn app_pin_items(ui: &mut egui::Ui, a: &AppEntry, acts: &mut Vec<Action>) {
    let (text, act) = if a.start_pinned { (t!("start.unpin"), Action::UnpinStart(a.id.clone())) } else { (t!("start.pin"), Action::PinStart(a.id.clone())) };
    if ctxmenu::item(ui, Some(Icon::Pin), &text, "", true).clicked() {
        acts.push(act);
        ui.close();
    }
    let (text, act) = if a.pinned { (t!("dock.unpin"), Action::Unpin(a.id.clone())) } else { (t!("dock.pin"), Action::Pin(a.id.clone())) };
    if ctxmenu::item(ui, Some(Icon::Pin), &text, "", true).clicked() {
        acts.push(act);
        ui.close();
    }
}

/// Một mục của phần Đề xuất: icon bên trái, tên và dòng phụ (mới cài / mở lúc nào) bên phải.
fn rec_item(ui: &mut egui::Ui, look: &Look, rec: &Rec, size: egui::Vec2, acts: &mut Vec<Action>) -> bool {
    let (ctx, col) = (look.ctx, look.col);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let key = match rec {
        Rec::App(a) => a.id.clone(),
        Rec::File(f) => f.path.display().to_string(),
    };
    let hov = ctx.animate_bool_with_time(Id::unique(("start-rec", &key)), resp.hovered(), 0.12);
    let down = resp.is_pointer_button_down_on();
    let p = ui.painter();
    if hov > 0.0 {
        let fill = if down { col.subtle_pressed } else { col.subtle_hover };
        p.rect_filled(rect.shrink(2.0), CornerRadius::same(6), fill.gamma_multiply(hov));
    }
    let isz = 32.0 * if down { 0.92 } else { 1.0 };
    let ir = Rect::from_center_size(pos2(rect.left() + 28.0, rect.center().y), vec2(isz, isz));
    let (name, sub) = match rec {
        Rec::App(a) => {
            p.add(plate_tile(ctx, ir, look.tex_px, col, look.cfg));
            paint_icon(ctx, p, ir, a.icon.as_deref(), &a.id, look.tex_px, look.dark);
            (a.name.clone(), t!("start.new_app"))
        }
        Rec::File(f) => {
            paint_file_icon(ctx, p, ir, &f.icons, look.tex_px, col);
            (f.name.clone(), ago(look.now, f.when))
        }
    };
    let x = ir.right() + 12.0;
    let w = rect.right() - 8.0 - x;
    let line = |text: String, size: f32, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::proportional(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let g1 = line(name, tokens::TEXT_SMALL, col.text_primary);
    let g2 = line(sub, tokens::TEXT_CAPTION, col.text_secondary);
    let top = rect.center().y - (g1.size().y + g2.size().y + 2.0) / 2.0;
    let h1 = g1.size().y;
    p.galley(pos2(x, top), g1, col.text_primary);
    p.galley(pos2(x, top + h1 + 2.0), g2, col.text_secondary);
    let mut close = false;
    let open = match rec {
        Rec::App(a) => Action::Open(a.id.clone()),
        Rec::File(f) => Action::OpenFile(f.path.clone()),
    };
    if resp.clicked() {
        acts.push(open.clone());
        close = true;
    }
    resp.on_hover_text_at_pointer(match rec {
        Rec::App(a) => a.name.clone(),
        Rec::File(f) => f.path.display().to_string(),
    })
    .context_menu(|ui| {
        ctxmenu::begin(ui);
        if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.open"), "", true).clicked() {
            acts.push(open.clone());
            close = true;
            ui.close();
        }
        match rec {
            Rec::App(a) => app_pin_items(ui, a, acts),
            Rec::File(f) => {
                if ctxmenu::item(ui, Some(Icon::Folder), &t!("start.show_in_folder"), "", true).clicked() {
                    acts.push(Action::ShowInFolder(f.path.clone()));
                    close = true;
                    ui.close();
                }
            }
        }
    });
    close
}

/// Icon của một file theo MIME type (tên đầu tiên có trong icon theme); chưa có thì hình tài liệu.
fn paint_file_icon(ctx: &egui::Context, p: &egui::Painter, r: Rect, names: &[String], tex_px: u32, col: &tokens::Colors) {
    for n in names {
        if let Some(uri) = w11ui::xdg::icon_uri_ready(n) {
            if crate::dock::paint_uri(ctx, p, r, &uri, tex_px, Color32::WHITE) != Some(false) {
                return;
            }
        }
    }
    w11ui::icons::paint(p, r.shrink(r.width() * 0.2), Icon::Documents, col.text_secondary);
}

/// Biểu tượng nguồn: vòng tròn hở ở trên + vạch đứng.
fn paint_power(p: &egui::Painter, r: Rect, color: Color32) {
    let c = r.center();
    let rad = r.width() / 2.0;
    let stroke = Stroke::new(1.5, color);
    let n = 28;
    let gap = 0.55; // nửa khe hở (radian) ở đỉnh
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + gap + (std::f32::consts::TAU - 2.0 * gap) * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * rad
        })
        .collect();
    p.add(egui::Shape::line(pts, stroke));
    p.line_segment([c - vec2(0.0, rad + 1.0), c - vec2(0.0, rad * 0.15)], stroke);
}

/// Ảnh icon của nút Start.
pub const URI: &str = "bytes://wdock/start.svg";

/// Biểu tượng của nút Start: cùng ngôn ngữ với icon các app (W11 app icon v3: tấm kính mờ bo góc,
/// quầng màu ở góc dưới phải, viền mảnh, hình bốn ô vuông chuyển sắc, ô trên phải nhạt 45% như nét
/// phụ), vẽ qua đúng đường của icon app nên cùng cỡ, cùng cách cân diện tích.
pub fn paint_start(ctx: &egui::Context, p: &egui::Painter, r: Rect, tex_px: u32, pressed: bool) {
    ctx.include_bytes(URI, include_bytes!("../assets/start.svg"));
    let tint = if pressed { Color32::from_gray(215) } else { Color32::WHITE };
    crate::dock::paint_uri(ctx, p, r, URI, tex_px, tint);
}

/// Thanh chữ cái # A–Z dọc theo `strip`: chữ có app thì đậm và bấm được. Trả app đầu tiên của
/// chữ vừa bấm.
/// Trả (chữ vừa bấm, chữ đang trỏ): mỗi cái kèm app đầu tiên của nó. Trỏ vào chữ không có app
/// thì lấy app đầu tiên của nhóm sau nó (rê dọc thanh thì lưới chạy theo liền mạch).
fn alphabet(ui: &mut egui::Ui, strip: Rect, list: &[(u8, &AppEntry)], col: &tokens::Colors) -> (bool, Option<(String, char)>) {
    let letters: Vec<char> = std::iter::once('#').chain('A'..='Z').collect();
    let h = strip.height() / letters.len() as f32;
    let mut out = false;
    let mut hovered = None;
    let pointer = ui.ctx().pointer_hover_pos().filter(|p| strip.expand2(vec2(6.0, 0.0)).contains(*p));
    for (i, &c) in letters.iter().enumerate() {
        let r = Rect::from_min_size(pos2(strip.left(), strip.top() + i as f32 * h), vec2(strip.width(), h));
        let first = list.iter().find(|(_, a)| letter(&a.name) == c).map(|(_, a)| a.id.clone());
        let resp = ui.interact(r, Id::unique(("start-letter", c)), Sense::click());
        let on = first.is_some();
        // kính lúp: chữ gần con trỏ to dần (chuông Gauss), mượt theo thời gian
        let near = pointer.map_or(0.0, |p| {
            let d = (p.y - r.center().y) / (h * 1.6);
            (-0.5 * d * d).exp()
        });
        let grow = ui.ctx().animate_value_with_time(Id::unique(("start-letter-grow", c)), near, 0.08);
        let hov = ui.ctx().animate_bool_with_time(Id::unique(("start-letter-hov", c)), on && resp.hovered(), 0.1);
        if hov > 0.0 {
            let pill = Rect::from_center_size(r.center(), vec2(strip.width(), h.max(16.0)));
            ui.painter().rect_filled(pill, CornerRadius::same(5), col.accent.gamma_multiply(0.16 * hov));
        }
        let color = if !on {
            col.text_disabled
        } else {
            col.text_primary.lerp_to_gamma(col.accent, hov)
        };
        let size = 11.5 * (1.0 + 0.45 * grow * if on { 1.0 } else { 0.5 });
        let font = if on { FontId::new(size, w11ui::style::bold()) } else { FontId::proportional(size) };
        ui.painter().text(r.center() - vec2(4.0 * grow, 0.0), Align2::CENTER_CENTER, c, font, color);
        if resp.hovered() {
            let target = first.clone().or_else(|| list.iter().find(|(_, a)| letter(&a.name) > c).map(|(_, a)| a.id.clone()));
            hovered = target.map(|id| (id, c));
        }
        out |= resp.clicked();
    }
    (out, hovered)
}

/// Chạy lệnh nguồn: KDE Plasma có hỏi lưu việc đang làm (qua D-Bus của ksmserver), nơi khác qua
/// systemd-logind.
pub fn power(p: Power) {
    use std::process::Command;
    let kde = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase().contains("KDE");
    let kde_call = |method: &str| {
        Command::new("dbus-send")
            .args(["--session", "--type=method_call", "--dest=org.kde.Shutdown", "/Shutdown", &format!("org.kde.Shutdown.{method}")])
            .status()
            .is_ok_and(|s| s.success())
    };
    let run = |args: &[&str]| {
        match Command::new(args[0]).args(&args[1..]).spawn() {
            Ok(c) => crate::apps::reap(c),
            Err(e) => eprintln!("wdock: {}: {e}", args.join(" ")),
        }
    };
    match p {
        Power::Lock => run(&["loginctl", "lock-session"]),
        Power::Sleep => run(&["systemctl", "suspend"]),
        Power::SignOut => {
            if !(kde && kde_call("logout")) {
                let id = std::env::var("XDG_SESSION_ID").unwrap_or_default();
                run(&["loginctl", "terminate-session", &id]);
            }
        }
        Power::Restart => {
            if !(kde && kde_call("logoutAndReboot")) {
                run(&["systemctl", "reboot"]);
            }
        }
        Power::ShutDown => {
            if !(kde && kde_call("logoutAndShutdown")) {
                run(&["systemctl", "poweroff"]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search() {
        let a = AppEntry { id: "firefox.desktop".into(), name: "Trình duyệt Firefox".into(), generic: Some("Web Browser".into()), icon: None, pinned: false, start_pinned: false, added: 0 };
        assert_eq!(score(&a, &fold("trinh")), Some(0));
        assert_eq!(score(&a, &fold("fire")), Some(1));
        assert_eq!(score(&a, "web"), Some(3));
        assert_eq!(score(&a, "zzz"), None);
    }
}

