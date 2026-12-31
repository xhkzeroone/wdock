//! Start screen kiểu Windows 8.1, tile kiểu Fluent (luật: `w11ui/docs/design/6-tiles.md`): phủ
//! cả màn hình trên dải của dock; các nhóm tile xếp ngang và cuộn ngang (bánh xe dọc cũng cuộn
//! ngang); tiêu đề "Start", ô tìm, người dùng và nút nguồn ở trên; "Mọi ứng dụng" ở dưới.
//! Gõ là tìm ngay, kết quả và trang Mọi ứng dụng dùng chung với menu Start.

use super::*;
use crate::config::{Size, TileCfg, TileDrop};

/// Một ô của lưới tile, và khe giữa hai ô.
pub const CELL: f32 = 48.0;
pub const GAP: f32 = 8.0;
/// Bề ngang một khối của nhóm, tính bằng ô (3 tile medium).
const BLOCK: u16 = 6;
/// Khoảng giữa hai nhóm.
const GROUP_GAP: f32 = 32.0;
/// Dòng tên nhóm (cả khe tới hàng tile đầu).
const GROUP_HEAD: f32 = 32.0;
/// Lề trái / phải của Start screen.
const EDGE: f32 = 56.0;
/// Bề ngang tối đa của trang Mọi ứng dụng và kết quả tìm.
const PANEL_W: f32 = 1040.0;

/// Tile đang được kéo.
pub struct Drag {
    id: String,
    /// Con trỏ cách góc trên trái của tile bao nhiêu lúc bắt đầu kéo.
    grab: egui::Vec2,
    size: Size,
}

/// Bề dài của `n` ô liền nhau (cả khe giữa chúng).
fn span(n: u8) -> f32 {
    n as f32 * CELL + (n.max(1) - 1) as f32 * GAP
}

/// Xếp các tile của một nhóm vào lưới cao `rows` hàng: lấp từng khối 6 cột, từ trên xuống, trái
/// sang phải; tile medium, wide, large chỉ đứng ở cột và hàng chẵn (để các tile small gom thành ô
/// 2 × 2). Trả (cột, hàng) của từng tile và bề ngang đã dùng (số cột).
pub fn pack(sizes: &[Size], rows: u16) -> (Vec<(u16, u16)>, u16) {
    let rows = rows.max(4);
    let mut used: Vec<Vec<bool>> = vec![];
    let free = |used: &Vec<Vec<bool>>, c: u16, r: u16, w: u16, h: u16| (c..c + w).all(|c| (r..r + h).all(|r| !used.get(c as usize).is_some_and(|col| col[r as usize])));
    let mut out = Vec::with_capacity(sizes.len());
    let mut width = 0;
    for s in sizes {
        let (w, h) = s.cells();
        let (w, h) = (w as u16, h as u16);
        let step = if *s == Size::Small { 1 } else { 2 };
        let mut block = 0;
        let (c, r) = 'find: loop {
            for r in (0..=rows - h).step_by(step) {
                for c in (block * BLOCK..=block * BLOCK + BLOCK - w).step_by(step) {
                    if free(&used, c, r, w, h) {
                        break 'find (c, r);
                    }
                }
            }
            // khối mới thì còn trống: vòng lặp luôn dừng
            block += 1;
        };
        while used.len() < (c + w) as usize {
            used.push(vec![false; rows as usize]);
        }
        for col in &mut used[c as usize..(c + w) as usize] {
            for x in &mut col[r as usize..(r + h) as usize] {
                *x = true;
            }
        }
        width = width.max(c + w);
        out.push((c, r));
    }
    (out, width)
}

/// Một tile đã đặt chỗ trong khung hình này.
struct Placed<'a> {
    tile: &'a TileCfg,
    app: &'a AppEntry,
    rect: Rect,
}

/// Một nhóm đã đặt chỗ: chỉ số trong cấu hình, dòng tên, cả cột của nhóm.
struct GroupBox {
    index: usize,
    name: String,
    head: Rect,
    rect: Rect,
}

/// Vẽ một tile tĩnh: tấm glass bo góc, icon ở giữa, tên app ở góc dưới trái (từ medium trở lên).
fn paint_tile(p: &egui::Painter, look: &Look, r: Rect, a: &AppEntry, size: Size, hov: f32) {
    let col = look.col;
    let fill = col.fill_control.lerp_to_gamma(col.fill_control_hover, hov);
    let stroke = col.stroke_hairline.lerp_to_gamma(col.stroke_control_hover, hov);
    p.rect(r, CornerRadius::same(tokens::RADIUS_LG as u8), fill, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    let isz = match size {
        Size::Small => 28.0,
        Size::Medium | Size::Wide => 44.0,
        Size::Large => 72.0,
    } * r.width().min(r.height()) / span(size.cells().1.min(size.cells().0));
    let center = if size == Size::Small { r.center() } else { r.center() - vec2(0.0, 8.0) };
    let ir = Rect::from_center_size(center, vec2(isz, isz));
    let tex = (isz * look.ctx.pixels_per_point()).ceil() as u32;
    paint_icon(look.ctx, p, ir, a.icon.as_deref(), &a.id, tex, look.dark);
    if size != Size::Small {
        let mut job = egui::text::LayoutJob::simple_singleline(a.name.clone(), FontId::proportional(tokens::TEXT_SMALL), col.text_primary);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 2.0 * tokens::SPACE_8);
        let g = p.layout_job(job);
        p.galley(pos2(r.left() + tokens::SPACE_8, r.bottom() - tokens::SPACE_8 - g.size().y), g, col.text_primary);
    }
}

/// Nút chữ nhẹ có icon (Mọi ứng dụng ↓), đặt góc dưới trái ở `at`. Trả có được bấm không.
fn text_button(ui: &mut egui::Ui, look: &Look, at: Pos2, text: &str, icon: Icon) -> bool {
    let col = look.col;
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(tokens::TEXT_BODY), col.text_primary);
    let r = Rect::from_min_size(at - vec2(0.0, 32.0), vec2(g.size().x + 12.0 + 8.0 + 12.0 + 12.0, 32.0));
    let resp = ui.interact(r, Id::unique(("metro-btn", text)), Sense::click());
    let hov = look.ctx.animate_bool_with_time(Id::unique(("metro-btn-hov", text)), resp.hovered(), 0.12);
    let fill = if resp.is_pointer_button_down_on() { col.subtle_pressed } else { col.subtle_hover };
    ui.painter().rect_filled(r, CornerRadius::same(tokens::RADIUS_MD as u8), fill.gamma_multiply(hov));
    ui.painter().galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, col.text_primary);
    w11ui::icons::paint(ui.painter(), Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(12.0, 12.0)), icon, col.text_primary);
    resp.clicked()
}

impl Start {
    /// Start screen trong `free` (cả màn hình trừ dải của dock). Trả ô của nó.
    pub(super) fn screen_ui(&mut self, ctx: &egui::Context, free: Rect, apps: &[AppEntry], cfg: &Config, acts: &mut Vec<Action>) -> Rect {
        let dark = ctx.global_style().visuals.dark_mode;
        let col = tokens::colors(&ctx.global_style().visuals);
        let mut look = Look { ctx, col: &col, cfg, dark, tex_px: (40.0 * ctx.pixels_per_point()).ceil() as u32, now: crate::apps::now(), cols: COLS };
        let (q, list) = self.matches(apps);
        let fresh = Self::fresh(&look, apps);
        let renaming = self.rename.is_some();
        let fade = self.fade_in(ctx);
        let mut close = false;
        let mut go = None;

        let area = egui::Area::new(Id::unique("start-screen")).order(egui::Order::Foreground).fixed_pos(free.min).show(ctx, |ui| {
            ui.set_clip_rect(free);
            ui.allocate_exact_size(free.size(), Sense::hover());
            ui.multiply_opacity(fade);
            // mở: trượt lên nhẹ và hiện dần
            let inner = free.translate(vec2(0.0, (1.0 - fade) * 24.0));
            let p = ui.painter().clone();

            // ---- đầu: "Start" bên trái; ô tìm, người dùng, nút nguồn bên phải
            let head_y = inner.top() + 48.0;
            p.text(pos2(inner.left() + EDGE, head_y), Align2::LEFT_CENTER, t!("start.button"), FontId::proportional(tokens::TEXT_DISPLAY + 6.0), col.text_primary);
            let pb = Rect::from_center_size(pos2(inner.right() - EDGE - 18.0, head_y), vec2(36.0, 36.0));
            close |= self.power_button(ui, &look, pb, true, acts);
            let av = Rect::from_center_size(pos2(pb.left() - 12.0 - 16.0, head_y), vec2(32.0, 32.0));
            p.circle_filled(av.center(), 16.0, col.fill_control);
            w11ui::icons::paint(&p, av.shrink(8.0), Icon::Home, col.text_primary);
            let name = p.layout_no_wrap(user_name(), FontId::proportional(tokens::TEXT_BODY), col.text_primary);
            let name_x = av.left() - 12.0 - name.size().x;
            p.galley(pos2(name_x, head_y - name.size().y / 2.0), name, col.text_primary);
            let sr = Rect::from_center_size(pos2(name_x - tokens::SPACE_24 - 140.0, head_y), vec2(280.0, 36.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(sr), |ui| search_field(ui, &mut self.query, sr.width(), self.rename.is_none()));
            close |= self.enter_pick(ui, &q, &list, acts);

            // ---- thân
            let body = Rect::from_min_max(pos2(inner.left() + EDGE, inner.top() + 104.0), pos2(inner.right() - EDGE, inner.bottom() - 56.0));
            if !q.is_empty() || self.page == Page::All {
                // trang chữ: một cột giữa màn hình, cao tới gần đáy
                let w = body.width().min(PANEL_W);
                let panel = Rect::from_min_size(pos2(body.center().x - w / 2.0, body.top()), vec2(w, inner.bottom() - 24.0 - body.top()));
                look.cols = ((w / 104.0).floor() as usize).max(1);
                let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(panel).layout(egui::Layout::top_down(egui::Align::Min)));
                if !q.is_empty() {
                    close |= results(&mut pui, &look, &list, acts);
                } else {
                    let (c, back) = self.all_page(&mut pui, &look, &list, &fresh, acts);
                    close |= c;
                    if back {
                        go = Some(Page::Home);
                    }
                }
            } else {
                close |= self.tiles(ui, &look, body, inner, apps, acts);
                if text_button(ui, &look, pos2(body.left() - 12.0, inner.bottom() - 16.0), &t!("start.all_apps"), Icon::Down) {
                    go = Some(Page::All);
                }
            }
        });
        // Esc: bỏ đổi tên nhóm, đóng menu nguồn, xoá chữ tìm, về trang tile, rồi mới đóng
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if renaming {
                self.rename = None;
            } else if self.power_menu {
                self.power_menu = false;
            } else if !self.query.is_empty() {
                self.query.clear();
            } else if self.page == Page::All {
                go = Some(Page::Home);
            } else {
                close = true;
            }
        }
        if let Some(p) = go {
            self.go(p);
        }
        if close {
            self.open = false;
            self.drag = None;
        }
        area.response.rect
    }

    /// Các nhóm tile trong `body`, cuộn ngang (cắt theo bề ngang của `inner`). Trả đã mở app.
    fn tiles(&mut self, ui: &mut egui::Ui, look: &Look, body: Rect, inner: Rect, apps: &[AppEntry], acts: &mut Vec<Action>) -> bool {
        let (ctx, col) = (look.ctx, look.col);
        let groups = look.cfg.tiles();
        let rows = ((((body.height() - GROUP_HEAD + GAP) / (CELL + GAP)).floor() as u16) / 2 * 2).max(4);

        // ---- đặt chỗ
        let origin = body.left() - self.scroll;
        let mut x = origin;
        let mut placed: Vec<Placed> = vec![];
        let mut boxes: Vec<GroupBox> = vec![];
        for (gi, g) in groups.iter().enumerate() {
            // tile của app đã gỡ không có chỗ (vẫn giữ trong cấu hình, cài lại là hiện lại)
            let shown: Vec<(&TileCfg, &AppEntry)> = g.tiles.iter().filter_map(|t| apps.iter().find(|a| a.id == t.id).map(|a| (t, a))).collect();
            if shown.is_empty() {
                continue;
            }
            let sizes: Vec<Size> = shown.iter().map(|(t, _)| t.size).collect();
            let (pos, width) = pack(&sizes, rows);
            let gw = span(width.max(2) as u8);
            let top = body.top() + GROUP_HEAD;
            for ((t, a), (c, r)) in shown.into_iter().zip(pos) {
                let (w, h) = t.size.cells();
                let min = pos2(x + c as f32 * (CELL + GAP), top + r as f32 * (CELL + GAP));
                placed.push(Placed { tile: t, app: a, rect: Rect::from_min_size(min, vec2(span(w), span(h))) });
            }
            boxes.push(GroupBox {
                index: gi,
                name: g.name.clone(),
                head: Rect::from_min_size(pos2(x, body.top()), vec2(gw, GROUP_HEAD - GAP)),
                rect: Rect::from_min_size(pos2(x, body.top()), vec2(gw, body.height())),
            });
            x += gw + GROUP_GAP;
        }
        if placed.is_empty() {
            ui.painter().text(body.center(), Align2::CENTER_CENTER, t!("start.tiles_empty"), FontId::proportional(tokens::TEXT_BODY), col.text_secondary);
            return false;
        }

        // ---- cuộn ngang: bánh xe (dọc hay ngang), và tự cuộn khi kéo tile sát mép
        let content_w = x - GROUP_GAP - origin;
        let max = (content_w - body.width()).max(0.0);
        let mut scroll = self.scroll;
        if ui.rect_contains_pointer(inner) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            scroll -= d.x + d.y;
        }
        let pointer = ctx.pointer_hover_pos();
        if let (Some(_), Some(p)) = (&self.drag, pointer) {
            let edge = 48.0;
            if p.x < body.left() + edge {
                scroll -= 12.0;
            } else if p.x > body.right() - edge {
                scroll += 12.0;
            }
            ctx.request_repaint();
        }
        let scroll = scroll.clamp(0.0, max);
        if scroll != self.scroll {
            self.scroll = scroll;
            ctx.request_repaint();
        }

        // tile cắt theo cả bề ngang màn hình: nhóm cuộn trượt qua lề, không bị cụt ở lề
        let clip = Rect::from_x_y_ranges(inner.x_range(), (body.top() - 4.0)..=(body.bottom() + 4.0));
        let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(clip));
        tui.set_clip_rect(clip.intersect(ui.clip_rect()));
        let p = tui.painter().clone();
        let mut close = false;

        // ---- tên nhóm: bấm để đổi tên
        let mut renamed = None;
        for b in &boxes {
            let editing = self.rename.as_ref().is_some_and(|(i, _)| *i == b.index);
            if editing {
                let (_, text) = self.rename.as_mut().unwrap();
                let te = egui::TextEdit::singleline(text)
                    .hint_text(t!("start.name_group"))
                    .font(FontId::new(14.0, w11ui::style::bold()))
                    .margin(egui::Margin::symmetric(4, 2))
                    .desired_width(b.head.width());
                let r = tui.put(b.head, te);
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                if r.lost_focus() {
                    let esc = ctx.input(|i| i.key_pressed(Key::Escape));
                    renamed = Some((!esc).then(|| (b.index, text.clone())));
                }
                continue;
            }
            let resp = tui.interact(b.head, Id::unique(("metro-group", b.index)), Sense::click());
            let hov = ctx.animate_bool_with_time(Id::unique(("metro-group-hov", b.index)), resp.hovered(), 0.12);
            if hov > 0.0 {
                p.rect_filled(b.head.expand2(vec2(4.0, 0.0)), CornerRadius::same(tokens::RADIUS_SM as u8), col.subtle_hover.gamma_multiply(hov));
            }
            // nhóm không tên: chữ mời đặt tên chỉ hiện khi trỏ vào
            let (text, color) = if b.name.is_empty() { (t!("start.name_group").to_string(), col.text_secondary.gamma_multiply(hov)) } else { (b.name.clone(), col.text_secondary) };
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::new(14.0, w11ui::style::bold()), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(b.head.width());
            let g = p.layout_job(job);
            p.galley(pos2(b.head.left(), b.head.center().y - g.size().y / 2.0), g, color);
            if resp.clicked() {
                self.rename = Some((b.index, b.name.clone()));
                self.query.clear();
            }
        }
        if let Some(done) = renamed {
            if let Some((i, name)) = done {
                acts.push(Action::GroupRename(i, name));
            }
            self.rename = None;
        }

        // ---- tile
        for t in &placed {
            let id = Id::unique(("metro-tile", &t.tile.id));
            let resp = tui.interact(t.rect, id, Sense::click_and_drag());
            let dragged = self.drag.as_ref().is_some_and(|d| d.id == t.tile.id);
            let hov = ctx.animate_bool_with_time(id.with("hov"), resp.hovered() && self.drag.is_none(), 0.12);
            let down = resp.is_pointer_button_down_on() && self.drag.is_none();
            let s = ctx.animate_value_with_time(id.with("press"), if down { 0.97 } else { 1.0 }, 0.08);
            let mut tp = p.clone();
            if dragged {
                tp.multiply_opacity(0.3);
            }
            paint_tile(&tp, look, Rect::from_center_size(t.rect.center(), t.rect.size() * s), t.app, t.tile.size, hov);
            if let Some(pp) = resp.interact_pointer_pos().filter(|_| resp.drag_started()) {
                self.drag = Some(Drag { id: t.tile.id.clone(), grab: pp - t.rect.min, size: t.tile.size });
            }
            if resp.clicked() {
                acts.push(Action::Open(t.app.id.clone()));
                close = true;
            }
            let resp = if self.drag.is_none() { resp.on_hover_text_at_pointer(&t.app.name) } else { resp };
            resp.context_menu(|ui| {
                ctxmenu::begin(ui);
                if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.open"), "", true).clicked() {
                    acts.push(Action::Open(t.app.id.clone()));
                    close = true;
                    ui.close();
                }
                ctxmenu::submenu(ui, None, &t!("start.resize"), |ui| {
                    for (size, key) in [(Size::Small, "dock.small"), (Size::Medium, "dock.medium"), (Size::Wide, "start.wide"), (Size::Large, "dock.large")] {
                        if ctxmenu::check(ui, t.tile.size == size, &t!(key)).clicked() {
                            acts.push(Action::TileResize(t.tile.id.clone(), size));
                            ui.close();
                        }
                    }
                });
                ctxmenu::separator(ui);
                app_pin_items(ui, t.app, acts);
            });
        }

        // ---- kéo thả: chỗ thả là tile dưới con trỏ (đứng trước nó), cột của một nhóm (cuối
        // nhóm), hay sau nhóm cuối (nhóm mới)
        if let Some(d) = &self.drag {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            let target = pointer.and_then(|pp| {
                if let Some(t) = placed.iter().find(|t| t.rect.contains(pp)) {
                    return (t.tile.id != d.id).then(|| TileDrop::Before(t.tile.id.clone()));
                }
                if let Some(b) = boxes.iter().find(|b| b.rect.expand2(vec2(GROUP_GAP / 2.0, 0.0)).contains(pp)) {
                    return Some(TileDrop::End(b.index));
                }
                boxes.last().filter(|b| pp.x > b.rect.right()).map(|_| TileDrop::NewGroup)
            });
            let mark = Stroke::new(2.0, col.accent);
            match &target {
                Some(TileDrop::Before(id)) => {
                    if let Some(t) = placed.iter().find(|t| &t.tile.id == id) {
                        p.rect_stroke(t.rect.expand(3.0), CornerRadius::same(tokens::RADIUS_LG as u8 + 2), mark, egui::StrokeKind::Outside);
                    }
                }
                Some(TileDrop::End(i)) => {
                    if let Some(b) = boxes.iter().find(|b| b.index == *i) {
                        let last = placed.iter().filter(|t| b.rect.contains(t.rect.center())).map(|t| t.rect.bottom()).fold(b.head.bottom(), f32::max);
                        let r = Rect::from_min_max(pos2(b.rect.left(), b.head.bottom() + 4.0), pos2(b.rect.right(), last + 4.0)).expand(4.0);
                        p.rect_stroke(r, CornerRadius::same(tokens::RADIUS_LG as u8 + 4), Stroke::new(1.5, col.accent.gamma_multiply(0.6)), egui::StrokeKind::Outside);
                    }
                }
                Some(TileDrop::NewGroup) => {
                    let x = boxes.last().map_or(body.left(), |b| b.rect.right() + GROUP_GAP / 2.0);
                    p.line_segment([pos2(x, body.top() + GROUP_HEAD), pos2(x, body.top() + GROUP_HEAD + span(4))], Stroke::new(3.0, col.accent));
                }
                None => {}
            }
            // tile theo con trỏ, trên mọi thứ
            if let (Some(pp), Some(t)) = (pointer, placed.iter().find(|t| t.tile.id == d.id)) {
                let ghost = Rect::from_min_size(pp - d.grab, t.rect.size());
                let lp = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("metro-drag")));
                lp.add(tokens::shadow_flyout(look.dark).as_shape(ghost, CornerRadius::same(tokens::RADIUS_LG as u8)));
                paint_tile(&lp, look, ghost, t.app, d.size, 1.0);
            }
            if ctx.input(|i| i.pointer.any_released()) {
                if let Some(to) = target {
                    acts.push(Action::TileMove(d.id.clone(), to));
                }
                self.drag = None;
            }
        }

        // ---- thanh cuộn mảnh ở đáy khi các nhóm rộng hơn màn hình
        if max > 0.0 {
            let track = Rect::from_min_max(pos2(body.left(), body.bottom() + 20.0), pos2(body.right(), body.bottom() + 24.0));
            let resp = ui.interact(track.expand2(vec2(0.0, 6.0)), Id::unique("metro-scroll"), Sense::click_and_drag());
            let hov = ctx.animate_bool_with_time(Id::unique("metro-scroll-hov"), resp.hovered() || resp.dragged(), 0.12);
            let thumb_w = (track.width() * body.width() / content_w).max(48.0);
            let thumb_x = track.left() + (track.width() - thumb_w) * self.scroll / max;
            if resp.dragged() {
                self.scroll = (self.scroll + resp.drag_delta().x * max / (track.width() - thumb_w).max(1.0)).clamp(0.0, max);
            }
            let h = 2.0 + 4.0 * hov;
            let thumb = Rect::from_min_size(pos2(thumb_x, track.center().y - h / 2.0), vec2(thumb_w, h));
            ui.painter().rect_filled(thumb, CornerRadius::same(4), col.text_secondary.gamma_multiply(0.5 + 0.3 * hov));
        }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Size::*;

    #[test]
    fn pack_fills_blocks_in_order() {
        // 3 medium: một hàng của khối đầu
        let (p, w) = pack(&[Medium, Medium, Medium], 8);
        assert_eq!(p, [(0, 0), (2, 0), (4, 0)]);
        assert_eq!(w, 6);
        // wide rồi medium: medium lấp chỗ trống bên phải wide
        let (p, _) = pack(&[Wide, Medium, Wide], 8);
        assert_eq!(p, [(0, 0), (4, 0), (0, 2)]);
        // small gom thành ô 2 × 2, medium sau đó đứng ở ô chẵn kế tiếp
        let (p, _) = pack(&[Small, Small, Small, Medium], 8);
        assert_eq!(p, [(0, 0), (1, 0), (2, 0), (4, 0)]);
        // hết hàng thì sang khối sau
        let (p, w) = pack(&[Large, Large, Large], 4);
        assert_eq!(p, [(0, 0), (6, 0), (12, 0)]);
        assert_eq!(w, 16);
        // nhóm chỉ một tile medium rộng 2 ô
        assert_eq!(pack(&[Medium], 8).1, 2);
    }

    #[test]
    fn spans() {
        assert_eq!(span(1), 48.0);
        assert_eq!(span(2), 104.0);
        assert_eq!(span(4), 216.0);
    }
}
