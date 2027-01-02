//! Bảng cài đặt của dock (chuột phải lên chỗ trống của thanh → Cài đặt dock). Kiểu trang Cài đặt
//! của Fluent: các nhóm là thẻ (card) bo góc, mỗi dòng một tuỳ chọn (tên, mô tả ngắn, điều khiển
//! bên phải), công tắc gạt cho bật / tắt. Đổi gì thấy ngay; đóng bảng thì lưu vào `config.json`.

use egui::{pos2, vec2, Color32, CornerRadius, FontId, Response, RichText, Sense, Stroke, StrokeKind, Ui};
use w11ui::{icons, tokens};

use crate::config::{Config, Hover, StartBg, StartStyle, Style, TileAnim};

thread_local! {
    /// Hộp thoại chọn ảnh nền của Start screen đang mở.
    static PICK: std::cell::RefCell<Option<w11ui::filechooser::Pending>> = const { std::cell::RefCell::new(None) };
}

/// Đang mở hộp thoại chọn ảnh của portal (cửa sổ riêng; hộp thoại dự phòng vẽ ngay trong dock).
pub fn picking() -> bool {
    PICK.with(|p| p.borrow().as_ref().is_some_and(|f| !f.is_fallback()))
}

/// Mở hộp thoại chọn ảnh nền (qua portal; không có thì hộp thoại trong dock).
fn pick_picture(ctx: &egui::Context, cur: &str) {
    use w11ui::filechooser::FileChooser;
    use w11ui::filedialog::Filter;
    let dir = std::path::Path::new(cur).parent().filter(|d| d.is_dir()).map(|d| d.to_path_buf()).or_else(|| w11ui::xdg::user_dir("PICTURES")).unwrap_or_else(w11ui::xdg::home_dir);
    let fc = FileChooser::open()
        .title(t!("set.bg_choose"))
        .filters(vec![Filter::globs(t!("set.bg_images"), &["*.jpg", "*.jpeg", "*.png", "*.webp", "*.avif", "*.bmp", "*.svg"])])
        .directory(dir)
        .spawn(ctx, None);
    PICK.with(|p| *p.borrow_mut() = Some(fc));
}

const W: f32 = 404.0;
const ROW_H: f32 = 46.0;
const GENIE_ID: &str = "wdock-genie";
const OPEN_CLOSE_ID: &str = "wdock-open-close";
const SPEED_ID: &str = "wdock-anim-speed";
const FALL_ID: &str = "wdock-fall-apart";
const GENIE_MS_ID: &str = "wdock-genie-ms";

/// Đóng bảng: lần mở sau hỏi lại KWin (có thể đã đổi trong System Settings).
pub fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<Option<bool>>(egui::Id::unique(GENIE_ID));
        d.remove::<Option<&'static str>>(egui::Id::unique(OPEN_CLOSE_ID));
        d.remove::<Option<f32>>(egui::Id::unique(SPEED_ID));
        d.remove::<Option<bool>>(egui::Id::unique(FALL_ID));
        d.remove::<f32>(egui::Id::unique(GENIE_MS_ID));
    });
}

/// Một thẻ: các dòng cách nhau bằng vạch mảnh.
struct Card {
    rows: usize,
}

impl Card {
    fn row<R>(&mut self, ui: &mut Ui, label: &str, desc: Option<&str>, add: impl FnOnce(&mut Ui) -> R) {
        let col = tokens::colors(ui.visuals());
        if self.rows > 0 {
            let y = ui.cursor().top();
            let r = ui.max_rect();
            ui.painter().line_segment([pos2(r.left() - 14.0, y), pos2(r.right() + 14.0, y)], Stroke::new(1.0, col.stroke_divider));
        }
        self.rows += 1;
        // Chữ bên trái tự xuống dòng trong phần còn lại sau điều khiển (bề ngang điều khiển nhớ
        // từ khung trước); chữ và điều khiển cùng canh giữa theo chiều cao của dòng.
        let total = ui.available_width();
        let id = egui::Id::unique(("wdock-ctrl-w", label));
        let ctrl_w: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(200.0);
        let text_w = (total - ctrl_w - 16.0).max(80.0);
        let p = ui.painter();
        let lg = p.layout(label.to_string(), FontId::proportional(tokens::TEXT_BODY), col.text_primary, text_w);
        let dg = desc.map(|d| p.layout(d.to_string(), FontId::proportional(tokens::TEXT_CAPTION), col.text_secondary, text_w));
        let text_h = lg.size().y + dg.as_ref().map_or(0.0, |g| g.size().y + 1.0);
        let (row, _) = ui.allocate_exact_size(vec2(total, (text_h + 18.0).max(ROW_H)), Sense::hover());
        let mut y = row.center().y - text_h / 2.0;
        let lh = lg.size().y;
        ui.painter().galley(pos2(row.left(), y), lg, col.text_primary);
        y += lh + 1.0;
        if let Some(g) = dg {
            ui.painter().galley(pos2(row.left(), y), g, col.text_secondary);
        }
        let r = ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)), add);
        let used = r.response.rect.width();
        if (used - ctrl_w).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_repaint();
        }
    }
}

/// Các tab của bảng (tên tab là tiêu đề của nhóm trong đó).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Look,
    Hover,
    Start,
    Behavior,
    Effects,
}

const TAB_ID: &str = "wdock-settings-tab";
/// Chiều cao lớn nhất của phần nội dung đã gặp: đổi tab thì bảng không co giãn, nhảy mép trên.
const TAB_H_ID: &str = "wdock-settings-tab-h";

/// Dải tab nội dung (luật Tabs): cao 30, lề 8, cách nhau 2; tab chọn chữ đậm hơn và vạch 3
/// màu nhấn ở đáy thụt 8; cả dải có vạch mảnh ở đáy.
fn tab_strip(ui: &mut Ui, cur: &mut Tab) {
    let col = tokens::colors(ui.visuals());
    let tabs = [(Tab::Look, t!("set.tab_look")), (Tab::Hover, t!("set.tab_hover")), (Tab::Start, t!("set.tab_start")), (Tab::Behavior, t!("set.tab_behavior")), (Tab::Effects, t!("set.tab_effects"))];
    let font = FontId::proportional(tokens::TEXT_BODY);
    let top = ui.cursor().min;
    let mut x = top.x;
    for (tab, name) in tabs {
        let on = *cur == tab;
        let color = if on { col.text_strong } else { col.text_secondary };
        let g = ui.painter().layout_no_wrap(name, font.clone(), color);
        let r = egui::Rect::from_min_size(pos2(x, top.y), vec2(g.size().x + 16.0, 30.0));
        let resp = ui.interact(r, egui::Id::unique(("wdock-settings-tab", tab as u8)), Sense::click());
        if resp.hovered() && !on {
            let fill = if resp.is_pointer_button_down_on() { col.subtle_pressed } else { col.subtle_hover };
            ui.painter().rect_filled(r.shrink2(vec2(0.0, 3.0)), CornerRadius::same(tokens::RADIUS_MD as u8), fill);
        }
        ui.painter().galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, color);
        if on {
            ui.painter().line_segment([pos2(r.left() + 8.0, r.bottom() - 1.5), pos2(r.right() - 8.0, r.bottom() - 1.5)], Stroke::new(3.0, col.accent));
        }
        if resp.clicked() {
            *cur = tab;
        }
        x = r.right() + 2.0;
    }
    let w = ui.available_width();
    ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    ui.painter().hline(top.x..=top.x + w, top.y + 30.0 + 0.5, Stroke::new(1.0, col.stroke_hairline));
}

/// Nhóm của tab `on` (các nhóm khác không vẽ): thẻ chứa các dòng.
fn section(ui: &mut Ui, on: bool, body: impl FnOnce(&mut Ui, &mut Card)) {
    if !on {
        return;
    }
    let dark = ui.visuals().dark_mode;
    let col = tokens::colors(ui.visuals());
    ui.add_space(12.0);
    let fill = if dark { Color32::from_white_alpha(9) } else { Color32::from_white_alpha(190) };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, col.stroke_hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(14, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            body(ui, &mut Card { rows: 0 });
        });
}

/// Công tắc gạt kiểu Fluent (40×20): tắt = viền rỗng, bật = nền màu nhấn; núm trượt mượt.
fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
    // chữ trạng thái bên trái công tắc (đứng trước trong right_to_left = nằm bên trái)
    let col0 = tokens::colors(ui.visuals());
    ui.add_space(4.0);
    let label = ui.add(egui::Label::new(RichText::new(if *on { t!("set.on") } else { t!("set.off") }).color(col0.text_primary)).sense(Sense::click()));
    if label.clicked() {
        resp.flags.insert(egui::response::Flags::CLICKED);
    }
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let col = tokens::colors(ui.visuals());
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    let radius = CornerRadius::same(10);
    if *on {
        let fill = if resp.is_pointer_button_down_on() {
            col.accent_pressed
        } else if resp.hovered() {
            col.accent_hover
        } else {
            col.accent
        };
        p.rect(r, radius, fill, Stroke::NONE, StrokeKind::Inside);
    } else {
        let fill = if resp.hovered() { col.subtle_hover } else { Color32::TRANSPARENT };
        p.rect(r, radius, fill, Stroke::new(1.0, col.text_secondary), StrokeKind::Inside);
    }
    let grow = if resp.hovered() { 1.0 } else { 0.0 };
    let knob_r = 5.0 + t + grow;
    let x = egui::lerp((r.left() + 10.0)..=(r.right() - 10.0), t);
    let knob = if *on { col.on_accent } else { col.text_secondary };
    p.circle_filled(pos2(x, r.center().y), knob_r, knob);
    resp
}

fn slider(ui: &mut Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64, fmt: impl Fn(f64) -> String) -> Response {
    let col = tokens::colors(ui.visuals());
    // giá trị ở bên phải, cột cố định: thanh trượt không nhảy khi số đổi độ dài
    let text = fmt(*v as f64);
    let (r, _) = ui.allocate_exact_size(vec2(44.0, 20.0), Sense::hover());
    ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, text, FontId::proportional(tokens::TEXT_BODY), col.text_secondary);
    ui.spacing_mut().slider_width = 140.0;
    let vis = &mut ui.style_mut().visuals;
    vis.handle_shape = egui::style::HandleShape::Circle;
    // phần đã kéo tô màu nhấn (Fluent), núm sáng
    vis.selection.bg_fill = col.accent;
    ui.add(egui::Slider::new(v, range).step_by(step).show_value(false).trailing_fill(true))
}

fn px(x: f64) -> String {
    t!("set.px", n = format!("{x:.0}"))
}

/// Nút chọn một trong vài giá trị, kiểu segmented control.
fn segmented<V: PartialEq + Copy>(ui: &mut Ui, cur: &mut V, opts: &[(V, String)]) {
    let col = tokens::colors(ui.visuals());
    // không có khung bọc ngoài: chỉ các nút, nút đang chọn nổi lên và có vạch nhấn
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // right_to_left: thêm ngược để hiện đúng thứ tự
        for (v, label) in opts.iter().rev() {
            let on = *cur == *v;
            let text = RichText::new(label).color(if on { col.text_primary } else { col.text_secondary });
            let b = egui::Button::new(text)
                .fill(if on { col.surface_field } else { Color32::TRANSPARENT })
                .stroke(if on { Stroke::new(1.0, col.stroke_hairline) } else { Stroke::NONE })
                .corner_radius(CornerRadius::same(4))
                .min_size(vec2(0.0, 26.0));
            let r = ui.add(b);
            if on {
                let w = 14.0;
                let y = r.rect.bottom() - 2.5;
                ui.painter().line_segment([pos2(r.rect.center().x - w / 2.0, y), pos2(r.rect.center().x + w / 2.0, y)], Stroke::new(3.0, col.accent));
            }
            if r.clicked() {
                *cur = *v;
            }
        }
    });
}

/// "DP-1 · Dell U2720Q": tên cổng kèm phần đầu mô tả của màn hình.
fn screen_label(name: &str, desc: &str) -> String {
    // mô tả kiểu "Dell Inc. DELL P2725H (HDMI-A-1)": bỏ phần trong ngoặc và tên hãng lặp lại
    let d = desc.split(" (").next().unwrap_or("").trim();
    let words: Vec<&str> = d.split_whitespace().collect();
    let from = words.iter().skip(1).position(|w| w.eq_ignore_ascii_case(words[0])).map_or(0, |i| i + 1);
    let model: String = words[from.min(words.len())..].join(" ").chars().take(22).collect();
    if model.is_empty() || model == name { name.to_string() } else { format!("{model} · {name}") }
}

/// Ảnh đã chọn trong hộp thoại (nếu vừa xong): đặt làm nền của Start screen.
pub fn poll_pick(ctx: &egui::Context, cfg: &mut Config) {
    PICK.with(|p| {
        let mut p = p.borrow_mut();
        if let Some(out) = p.as_mut().and_then(|f| f.poll(ctx)) {
            *p = None;
            if let w11ui::filechooser::Outcome::Accepted(sel) = out {
                if let Some(f) = sel.paths.first() {
                    cfg.start_picture = f.to_string_lossy().into_owned();
                    cfg.start_background = StartBg::Picture;
                }
            }
        }
    });
}

/// Vẽ bảng; trả `true` khi bấm nút đóng.
pub fn panel(ui: &mut Ui, cfg: &mut Config) -> bool {
    poll_pick(ui.ctx(), cfg);
    let dark = ui.visuals().dark_mode;
    let col = tokens::colors(ui.visuals());
    let fill = if dark { Color32::from_rgba_unmultiplied(32, 32, 32, 238) } else { Color32::from_rgba_unmultiplied(243, 243, 243, 242) };
    let mut close = false;
    let glass = cfg.style == Style::Glass;
    let slot = ui.painter().add(egui::Shape::Noop);
    let mut frame = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, col.stroke_hairline))
        .corner_radius(CornerRadius::same(12))
        .shadow(tokens::shadow_flyout(dark))
        .inner_margin(egui::Margin { left: 18, right: 18, top: 14, bottom: 18 });
    if glass {
        frame = frame.fill(Color32::TRANSPARENT).stroke(Stroke::NONE).shadow(egui::Shadow::NONE);
    }
    let fr = frame
        .show(ui, |ui| {
            ui.set_width(W);
            ui.horizontal(|ui| {
                icons::paint(ui.painter(), egui::Rect::from_min_size(ui.cursor().min + vec2(1.0, 7.0), vec2(16.0, 16.0)), icons::Icon::Settings, col.text_primary);
                ui.add_space(26.0);
                ui.label(RichText::new(t!("set.title")).font(FontId::new(tokens::TEXT_SUBTITLE, w11ui::style::bold())));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(5), col.subtle_hover);
                    }
                    icons::paint(ui.painter(), r.shrink(10.0), icons::Icon::Close, col.text_primary);
                    if resp.clicked() {
                        close = true;
                    }
                });
            });

            ui.add_space(4.0);
            let tab_id = egui::Id::unique(TAB_ID);
            let mut tab = ui.ctx().data(|d| d.get_temp::<Tab>(tab_id)).unwrap_or(Tab::Look);
            tab_strip(ui, &mut tab);
            ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));
            let max_h = (ui.ctx().content_rect().height() - 200.0).max(240.0);
            // Area tự đo cỡ theo khung trước: đặt sẵn chiều cao để lần mở đầu không bị co thấp
            egui::ScrollArea::vertical().max_height(max_h).min_scrolled_height(max_h.min(900.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(W);
            let h_id = egui::Id::unique(TAB_H_ID);
            let top = ui.cursor().min.y;
            ui.set_min_height(ui.ctx().data(|d| d.get_temp::<f32>(h_id)).unwrap_or(0.0));
            section(ui, tab == Tab::Look, |ui, c| {
                c.row(ui, &t!("set.icon_size"), None, |ui| slider(ui, &mut cfg.icon_size, 20.0..=64.0, 1.0, px));
                c.row(ui, &t!("set.radius"), None, |ui| slider(ui, &mut cfg.radius, 0.0..=32.0, 1.0, px));
                c.row(ui, &t!("set.style"), Some(&t!("set.style_desc")), |ui| {
                    let was = cfg.style;
                    segmented(ui, &mut cfg.style, &[(Style::Acrylic, t!("set.acrylic")), (Style::Glass, t!("set.glass"))]);
                    // kính cần làm mờ phía sau mới trông như kính
                    if was != cfg.style && cfg.style == Style::Glass {
                        cfg.blur = true;
                    }
                });
                c.row(ui, &t!("set.opacity"), None, |ui| slider(ui, &mut cfg.opacity, 0.2..=1.0, 0.01, |x| format!("{:.0}%", x * 100.0)));
                c.row(ui, &t!("set.blur"), Some(&t!("set.blur_desc")), |ui| {
                    toggle(ui, &mut cfg.blur);
                });
                c.row(ui, &t!("set.start_divider"), None, |ui| {
                    toggle(ui, &mut cfg.start_divider);
                });
                c.row(ui, &t!("set.theme"), None, |ui| {
                    segmented(ui, &mut cfg.dark, &[(None, t!("set.system")), (Some(false), t!("set.light")), (Some(true), t!("set.dark"))]);
                });
            });

            section(ui, tab == Tab::Hover, |ui, c| {
                // nền tô theo khung icon luôn có; chỉ chọn có phóng to hay không
                c.row(ui, &t!("set.grow"), None, |ui| {
                    let mut g = cfg.hover.grows();
                    toggle(ui, &mut g);
                    cfg.hover = if g { Hover::Both } else { Hover::Highlight };
                });
                if cfg.hover.grows() {
                    c.row(ui, &t!("set.magnify"), None, |ui| slider(ui, &mut cfg.magnify, 1.05..=2.5, 0.05, |x| format!("×{x:.2}")));
                }
                c.row(ui, &t!("set.previews"), Some(&t!("set.previews_desc")), |ui| {
                    toggle(ui, &mut cfg.previews);
                });
            });

            section(ui, tab == Tab::Start, |ui, c| {
                c.row(ui, &t!("set.start_style"), Some(&t!("set.start_style_desc")), |ui| {
                    segmented(ui, &mut cfg.start_style, &[(StartStyle::Win11, t!("set.start_win11")), (StartStyle::Metro, t!("set.start_metro"))]);
                });
                if cfg.start_style == StartStyle::Metro {
                    c.row(ui, &t!("set.start_bg"), Some(&t!("set.start_bg_desc")), |ui| {
                        segmented(ui, &mut cfg.start_background, &[(StartBg::Color, t!("set.bg_color")), (StartBg::Wallpaper, t!("set.bg_wallpaper")), (StartBg::Picture, t!("set.bg_picture"))]);
                    });
                    if cfg.start_background == StartBg::Picture {
                        let name = std::path::Path::new(&cfg.start_picture).file_name().map_or_else(|| t!("set.bg_none").to_string(), |n| n.to_string_lossy().into_owned());
                        c.row(ui, &name, None, |ui| {
                            if ui.add(w11ui::button::standard(t!("set.bg_browse"))).clicked() {
                                pick_picture(ui.ctx(), &cfg.start_picture);
                            }
                        });
                    }
                    c.row(ui, &t!("set.tile_anim"), Some(&t!("set.tile_anim_desc")), |ui| {
                        segmented(ui, &mut cfg.tile_anim, &[(TileAnim::Off, t!("set.off")), (TileAnim::Zoom, t!("set.anim_zoom")), (TileAnim::Turnstile, t!("set.anim_turnstile"))]);
                    });
                }
                c.row(ui, &t!("set.recommended"), Some(&t!("set.recommended_desc")), |ui| {
                    toggle(ui, &mut cfg.recommended);
                });
                c.row(ui, &t!("set.pin_new"), Some(&t!("set.pin_new_desc")), |ui| {
                    toggle(ui, &mut cfg.pin_new_apps);
                });
            });

            section(ui, tab == Tab::Behavior, |ui, c| {
                c.row(ui, &t!("set.screen"), None, |ui| {
                    let label = |o: &str| match o {
                        "" => t!("set.screen_auto"),
                        "all" => t!("set.screen_all"),
                        n => cfg.screens.iter().find(|(s, _)| s == n).map_or(n.to_string(), |(s, d)| screen_label(s, d)),
                    };
                    let mut cur = cfg.output.clone();
                    egui::ComboBox::from_id_salt("wdock-screen").width(180.0).selected_text(label(&cur)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut cur, String::new(), t!("set.screen_auto"));
                        ui.selectable_value(&mut cur, "all".to_string(), t!("set.screen_all"));
                        for (n, d) in &cfg.screens {
                            ui.selectable_value(&mut cur, n.clone(), screen_label(n, d));
                        }
                    });
                    cfg.output = cur;
                });
                c.row(ui, &t!("dock.show_running"), Some(&t!("set.running_desc")), |ui| {
                    toggle(ui, &mut cfg.show_running);
                });
                c.row(ui, &t!("set.show_trash"), Some(&t!("set.trash_desc")), |ui| {
                    toggle(ui, &mut cfg.show_trash);
                });
                c.row(ui, &t!("dock.autohide"), Some(&t!("set.autohide_desc")), |ui| {
                    toggle(ui, &mut cfg.autohide);
                });
                c.row(ui, &t!("dock.reserve"), Some(&t!("set.reserve_desc")), |ui| {
                    toggle(ui, &mut cfg.reserve_space);
                });
                if cfg.reserve_space && !cfg.autohide {
                    c.row(ui, &t!("set.window_gap"), Some(&t!("set.window_gap_desc")), |ui| slider(ui, &mut cfg.window_gap, 0.0..=48.0, 1.0, px));
                }
                c.row(ui, &t!("set.margin"), None, |ui| slider(ui, &mut cfg.margin, 0.0..=32.0, 1.0, px));
            });
            section(ui, tab == Tab::Effects, |ui, c| {
                // hiệu ứng của KWin, không nằm trong config.json: hỏi KWin một lần mỗi lần mở bảng
                let id = egui::Id::unique(GENIE_ID);
                let genie = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, crate::kwin::genie));
                if let Some(mut on) = genie {
                    c.row(ui, &t!("set.genie"), Some(&t!("set.genie_desc")), |ui| {
                        if toggle(ui, &mut on).changed() {
                            crate::kwin::set_genie(on);
                            ui.ctx().data_mut(|d| d.insert_temp(id, Some(on)));
                        }
                    });
                }
                // chỉ khi Genie đang bật (đọc lại: công tắc vừa gạt ở trên có thể đã đổi)
                if ui.ctx().data(|d| d.get_temp::<Option<bool>>(id)) == Some(Some(true)) {
                    let id = egui::Id::unique(GENIE_MS_ID);
                    let mut ms = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, || crate::kwin::genie_ms() as f32));
                    c.row(ui, &t!("set.genie_ms"), Some(&t!("set.genie_ms_desc", n = crate::kwin::GENIE_DEFAULT_MS)), |ui| {
                        let r = slider(ui, &mut ms, 100.0..=2000.0, 50.0, |x| format!("{x:.0} ms"));
                        if r.changed() {
                            ui.ctx().data_mut(|d| d.insert_temp(id, ms));
                        }
                        // ghi khi thả tay: mỗi lần ghi KWin nạp lại hiệu ứng
                        if r.drag_stopped() || (r.changed() && !r.dragged()) {
                            crate::kwin::set_genie_ms(ms as u32);
                        }
                    });
                }
                let id = egui::Id::unique(OPEN_CLOSE_ID);
                let fx = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, crate::kwin::open_close));
                if let Some(mut fx) = fx {
                    c.row(ui, &t!("set.open_close"), Some(&t!("set.open_close_desc")), |ui| {
                        let before = fx;
                        let [scale, glide, fade] = crate::kwin::OPEN_CLOSE;
                        segmented(ui, &mut fx, &[(scale, t!("set.fx_scale")), (glide, t!("set.fx_glide")), (fade, t!("set.fx_fade")), ("", t!("set.off"))]);
                        if fx != before {
                            crate::kwin::set_open_close(fx);
                            ui.ctx().data_mut(|d| d.insert_temp(id, Some(fx)));
                        }
                    });
                }
                let id = egui::Id::unique(FALL_ID);
                let fall = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, crate::kwin::fall_apart));
                if let Some(mut on) = fall {
                    c.row(ui, &t!("set.fall_apart"), Some(&t!("set.fall_apart_desc")), |ui| {
                        if toggle(ui, &mut on).changed() {
                            crate::kwin::set_fall_apart(on);
                            ui.ctx().data_mut(|d| d.insert_temp(id, Some(on)));
                        }
                    });
                }
                // tốc độ = 1 / hệ số thời lượng chung của KDE; ghi khi thả tay để KWin không phải đọc lại liên tục
                let id = egui::Id::unique(SPEED_ID);
                let speed = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, || crate::kwin::anim_factor().map(|f| if f > 0.0 { (1.0 / f).clamp(0.25, 4.0) } else { 4.0 })));
                if let Some(mut speed) = speed {
                    c.row(ui, &t!("set.anim_speed"), Some(&t!("set.anim_speed_desc")), |ui| {
                        let r = slider(ui, &mut speed, 0.25..=4.0, 0.25, |x| format!("×{x}"));
                        if r.changed() {
                            ui.ctx().data_mut(|d| d.insert_temp(id, Some(speed)));
                        }
                        if r.drag_stopped() || (r.changed() && !r.dragged()) {
                            crate::kwin::set_anim_factor(1.0 / speed);
                        }
                    });
                }
            });
            let h = ui.cursor().min.y - top;
            ui.ctx().data_mut(|d| {
                let m = d.get_temp_mut_or_insert_with(h_id, || 0.0f32);
                *m = m.max(h);
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add(w11ui::button::standard(t!("set.reset"))).clicked() {
                    // giữ app đã ghim và chỗ hiện dock
                    let keep = (std::mem::take(&mut cfg.pinned), std::mem::take(&mut cfg.output), std::mem::take(&mut cfg.screens), cfg.start_pinned.take());
                    *cfg = Config { pinned: keep.0, output: keep.1, screens: keep.2, start_pinned: keep.3, ..Config::default() };
                }
            });
            });
        });
    if glass {
        crate::dock::popup_glass(ui.painter(), slot, fr.response.rect, 12.0, dark, cfg);
    }
    cfg.clamp();
    close
}
