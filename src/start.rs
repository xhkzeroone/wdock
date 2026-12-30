//! Nút Start và menu Start kiểu Windows 11: ô tìm kiếm (gõ ngay khi mở), lưới mọi ứng dụng,
//! tên người dùng và nút nguồn ở dưới.

use std::time::Instant;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke};
use w11ui::icons::Icon;
use w11ui::{ctxmenu, tokens};

use crate::dock::{paint_icon, Action};

/// Một app trong menu Start.
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub generic: Option<String>,
    pub icon: Option<String>,
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

pub struct Start {
    pub open: bool,
    query: String,
    opened_at: Option<Instant>,
    power_menu: bool,
}

const W: f32 = 640.0;
const H: f32 = 600.0;
const COLS: usize = 6;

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

impl Start {
    pub fn new() -> Start {
        Start { open: false, query: String::new(), opened_at: None, power_menu: false }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.query.clear();
            self.opened_at = Some(Instant::now());
            self.power_menu = false;
        }
    }

    /// Mới mở (bỏ qua cú bấm vừa mở menu khi xét "bấm ra ngoài").
    pub fn just_opened(&self) -> bool {
        self.opened_at.is_some_and(|t| t.elapsed().as_millis() < 150)
    }

    /// Vẽ menu; `anchor` = góc dưới bên trái. Trả về ô của menu.
    pub fn ui(&mut self, ctx: &egui::Context, anchor: Pos2, screen: Rect, apps: &[AppEntry], acts: &mut Vec<Action>) -> Rect {
        let dark = ctx.global_style().visuals.dark_mode;
        let col = tokens::colors(&ctx.global_style().visuals);
        let q = fold(self.query.trim());
        let mut list: Vec<(u8, &AppEntry)> = apps.iter().filter_map(|a| if q.is_empty() { Some((0, a)) } else { score(a, &q).map(|s| (s, a)) }).collect();
        list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
        let mut close = false;

        let area = egui::Area::new(Id::unique("start"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(anchor)
            .constrain_to(screen.shrink(8.0))
            .show(ctx, |ui| {
                let radius = CornerRadius::same(12);
                let fill = if dark { Color32::from_rgba_unmultiplied(36, 36, 36, 246) } else { Color32::from_rgba_unmultiplied(242, 242, 242, 248) };
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, col.stroke_hairline))
                    .corner_radius(radius)
                    .shadow(tokens::shadow_flyout(dark))
                    .inner_margin(egui::Margin { left: 24, right: 24, top: 24, bottom: 0 })
                    .show(ui, |ui| {
                        ui.set_width(W - 48.0);
                        ui.set_height(H - 24.0);
                        // ô tìm kiếm: nhận phím ngay khi mở
                        let te = egui::TextEdit::singleline(&mut self.query)
                            .hint_text(t!("start.search"))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(12, 8))
                            .font(FontId::proportional(14.0));
                        let out = te.show(ui);
                        // nhớ chữ quanh con trỏ cho bộ gõ (tiếng Việt qua fcitx5 / ibus)
                        w11ui::textinput::field(ui, &out, &self.query);
                        let r = out.response;
                        if !r.has_focus() {
                            r.request_focus();
                        }
                        if ui.input(|i| i.key_pressed(Key::Enter)) {
                            if let Some((_, a)) = list.first() {
                                acts.push(Action::Launch(a.id.clone()));
                                close = true;
                            }
                        }
                        ui.add_space(18.0);
                        let title = if q.is_empty() { t!("start.all_apps") } else { t!("start.results") };
                        ui.label(egui::RichText::new(title).font(FontId::new(14.0, w11ui::style::bold())));
                        ui.add_space(8.0);

                        let grid_h = ui.available_height() - 64.0;
                        egui::ScrollArea::vertical().max_height(grid_h).auto_shrink([false, false]).show(ui, |ui| {
                            if list.is_empty() {
                                ui.add_space(24.0);
                                ui.vertical_centered(|ui| ui.label(egui::RichText::new(t!("start.none")).color(col.text_secondary)));
                            }
                            let tile = vec2((ui.available_width() / COLS as f32).floor(), 88.0);
                            let tex_px = (40.0 * ctx.pixels_per_point()).ceil() as u32;
                            for row in list.chunks(COLS) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    for (_, a) in row {
                                        let (rect, resp) = ui.allocate_exact_size(tile, Sense::click());
                                        let p = ui.painter();
                                        if resp.hovered() {
                                            p.rect_filled(rect.shrink(2.0), CornerRadius::same(6), col.subtle_hover);
                                        }
                                        let ir = Rect::from_center_size(pos2(rect.center().x, rect.top() + 28.0), vec2(36.0, 36.0));
                                        paint_icon(ctx, p, ir, a.icon.as_deref(), &a.id, tex_px, dark);
                                        let font = FontId::proportional(tokens::TEXT_CAPTION);
                                        let mut job = egui::text::LayoutJob::simple(a.name.clone(), font, col.text_primary, rect.width() - 8.0);
                                        job.wrap.max_rows = 2;
                                        job.halign = egui::Align::Center;
                                        let g = ui.fonts_mut(|f| f.layout_job(job));
                                        p.galley(pos2(rect.center().x, rect.top() + 52.0), g, col.text_primary);
                                        if resp.clicked() {
                                            acts.push(Action::Launch(a.id.clone()));
                                            close = true;
                                        }
                                        resp.context_menu(|ui| {
                                            ctxmenu::begin(ui);
                                            if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.open"), "", true).clicked() {
                                                acts.push(Action::Launch(a.id.clone()));
                                                close = true;
                                                ui.close();
                                            }
                                            let (text, act) = if a.pinned { (t!("dock.unpin"), Action::Unpin(a.id.clone())) } else { (t!("dock.pin"), Action::Pin(a.id.clone())) };
                                            if ctxmenu::item(ui, Some(Icon::Pin), &text, "", true).clicked() {
                                                acts.push(act);
                                                ui.close();
                                            }
                                        });
                                    }
                                });
                            }
                        });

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
                        let presp = ui.interact(pb, Id::unique("power"), Sense::click());
                        if presp.hovered() || self.power_menu {
                            ui.painter().rect_filled(pb, CornerRadius::same(6), col.subtle_hover);
                        }
                        paint_power(ui.painter(), pb.shrink(10.0), col.text_primary);
                        if presp.clicked() {
                            self.power_menu = !self.power_menu;
                        }
                        if self.power_menu {
                            let pm = egui::Area::new(Id::unique("power_menu"))
                                .order(egui::Order::Tooltip)
                                .pivot(Align2::RIGHT_BOTTOM)
                                .fixed_pos(pos2(pb.right(), pb.top() - 4.0))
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
                    });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.power_menu {
                self.power_menu = false;
            } else {
                close = true;
            }
        }
        if close {
            self.open = false;
        }
        area.response.rect
    }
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

/// Biểu tượng của nút Start: bốn ô vuông bo góc màu nhấn.
pub fn paint_start(p: &egui::Painter, r: Rect, accent: Color32, pressed: bool) {
    // Icon của nút Start, cùng ngôn ngữ với icon app trên dock: một ô vuông bo tròn (squircle) màu
    // nhấn, chuyển sắc nhẹ từ trên xuống, viền sáng mảnh ở mép trên, ở giữa là lưới 3×3 chấm
    // trắng ("mọi ứng dụng"). Tỉ lệ khung theo icon app (ô vuông chiếm ~84% cỡ icon).
    let s = r.width() * 0.9;
    let tile = Rect::from_center_size(r.center(), vec2(s, s));
    let k = if pressed { 0.82 } else { 1.0 };
    let top = accent.lerp_to_gamma(Color32::WHITE, 0.28).gamma_multiply(k);
    let bottom = accent.lerp_to_gamma(Color32::BLACK, 0.12).gamma_multiply(k);
    let pts = squircle(tile, s * 0.26, 10);
    // nền có khử răng cưa, rồi lớp chuyển sắc (lưới tam giác, màu theo độ cao) đè bên trong
    p.add(egui::Shape::convex_polygon(pts.clone(), bottom, Stroke::NONE));
    let inner = squircle(tile.shrink(0.6), s * 0.26 - 0.6, 10);
    let mut mesh = egui::Mesh::default();
    let shade = |y: f32| {
        let t = ((y - tile.top()) / s).clamp(0.0, 1.0);
        top.lerp_to_gamma(bottom, t)
    };
    mesh.colored_vertex(tile.center(), shade(tile.center().y));
    for q in &inner {
        mesh.colored_vertex(*q, shade(q.y));
    }
    let n = inner.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(mesh);
    // viền sáng mép trên (như ánh sáng chiếu từ trên)
    let hl: Vec<egui::Pos2> = pts.iter().copied().filter(|q| q.y < tile.top() + s * 0.3).collect();
    p.add(egui::Shape::line(hl, Stroke::new((s * 0.03).max(0.8), Color32::from_white_alpha(70))));
    // lưới 3×3 chấm
    let dot = s * 0.075;
    let step = s * 0.21;
    for j in -1..=1 {
        for i in -1..=1 {
            let c = tile.center() + vec2(i as f32 * step, j as f32 * step);
            p.circle_filled(c, dot, Color32::from_white_alpha(if pressed { 220 } else { 245 }));
        }
    }
}

/// Đường viền ô vuông bo góc (các điểm theo chiều kim đồng hồ), `segs` đoạn mỗi góc.
fn squircle(r: Rect, rad: f32, segs: usize) -> Vec<egui::Pos2> {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0);
    let corners = [
        (r.right() - rad, r.top() + rad, -90.0f32),
        (r.right() - rad, r.bottom() - rad, 0.0),
        (r.left() + rad, r.bottom() - rad, 90.0),
        (r.left() + rad, r.top() + rad, 180.0),
    ];
    let mut v = Vec::with_capacity(4 * (segs + 1));
    for (cx, cy, a0) in corners {
        for i in 0..=segs {
            let a = (a0 + 90.0 * i as f32 / segs as f32).to_radians();
            v.push(egui::pos2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    v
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
        if let Err(e) = Command::new(args[0]).args(&args[1..]).spawn() {
            eprintln!("wdock: {}: {e}", args.join(" "));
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
        let a = AppEntry { id: "firefox.desktop".into(), name: "Trình duyệt Firefox".into(), generic: Some("Web Browser".into()), icon: None, pinned: false };
        assert_eq!(score(&a, &fold("trinh")), Some(0));
        assert_eq!(score(&a, &fold("fire")), Some(1));
        assert_eq!(score(&a, "web"), Some(3));
        assert_eq!(score(&a, "zzz"), None);
    }
}
