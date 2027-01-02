//! Start screen kiểu Windows 8.1, tile kiểu Fluent (luật: `w11ui/docs/design/6-tiles.md`): phủ
//! cả màn hình trên dải của dock; các nhóm tile xếp ngang và cuộn ngang (bánh xe dọc cũng cuộn
//! ngang); tiêu đề "Start", ô tìm, người dùng và nút nguồn ở trên; "Mọi ứng dụng" ở dưới.
//! Gõ là tìm ngay, kết quả và trang Mọi ứng dụng dùng chung với menu Start.

use super::*;
use crate::config::{Size, TileAnim, TileCfg, TileDrop};
use w11ui::tile::{Frame, Template, Tile};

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
/// Trang Ứng dụng: một mục (icon + tên), khe giữa hai cột, khoảng giữa hai nhóm chữ cái.
const APP_W: f32 = 232.0;
const APP_H: f32 = 52.0;
const APP_COL_GAP: f32 = 8.0;
const LETTER_GAP: f32 = 40.0;
/// Lưới chữ cái khi thu nhỏ: cỡ một ô.
const ZOOM_CELL: f32 = 88.0;
/// Giây một frame live đứng yên, và giây trượt sang frame sau.
const HOLD: f64 = 6.0;
const SLIDE: f64 = 0.35;

/// Mở app từ tile (như Windows 8): tile phóng lên phủ Start screen (ease-out), đứng một chút,
/// rồi cả Start screen mờ đi trong lúc cửa sổ của app hiện ra. Giây, nhân với hệ số hoạt ảnh
/// của KDE.
const LAUNCH_ZOOM: f32 = 0.3;
const LAUNCH_HOLD: f32 = 0.2;
const LAUNCH_FADE: f32 = 0.25;
/// Cỡ icon trên tấm phủ màn hình.
const LAUNCH_ICON: f32 = 96.0;
/// Turnstile: các tile bắt đầu lật lệch nhau trong `TS_SPAN` giây (trên xuống, trái sang), tile
/// được mở chờ thêm `TS_TAP`; mỗi tile lật `TS_DUR` giây tới `TS_ANGLE`; nền mờ đi ở cuối trong
/// `TS_BG`. Lật vào khi mở Start screen: `TS_IN_SPAN`, `TS_IN_DUR`.
const TS_SPAN: f32 = 0.22;
const TS_TAP: f32 = 0.06;
const TS_DUR: f32 = 0.26;
const TS_BG: f32 = 0.15;
const TS_ANGLE: f32 = 75.0;
const TS_IN_SPAN: f32 = 0.15;
const TS_IN_DUR: f32 = 0.3;

/// Tile vừa bấm mở app.
pub struct LaunchFx {
    kind: TileAnim,
    /// Tile được mở (Turnstile: nó lật sau cùng).
    tile: String,
    at: std::time::Instant,
    from: Rect,
    icon_from: f32,
    icon: Option<String>,
    id: String,
    accent: Option<Color32>,
    factor: f32,
}

impl LaunchFx {
    /// Đóng Start screen bằng Turnstile: các tile lật ra như lúc mở app, không tile nào đợi sau.
    pub(super) fn close(factor: f32) -> LaunchFx {
        LaunchFx { kind: TileAnim::Turnstile, tile: String::new(), at: std::time::Instant::now(), from: Rect::NOTHING, icon_from: 0.0, icon: None, id: String::new(), accent: None, factor }
    }

    /// Giây đã chạy, quy về tốc độ hoạt ảnh bình thường.
    fn t(&self) -> f32 {
        self.at.elapsed().as_secs_f32() / self.factor.max(0.01)
    }

    /// (phóng lên 0..1 đã ease-out, độ hiện của cả Start screen 1..0, xong chưa).
    fn phase(&self) -> (f32, f32, bool) {
        let t = self.t();
        if self.kind == TileAnim::Turnstile {
            let end = TS_SPAN + TS_TAP + TS_DUR;
            let f = ((t - end + TS_BG * 0.6) / TS_BG).clamp(0.0, 1.0);
            return (0.0, 1.0 - f * f * (3.0 - 2.0 * f), t >= end + TS_BG * 0.4);
        }
        let z = (t / LAUNCH_ZOOM).min(1.0);
        let e = 1.0 - (1.0 - z).powi(3);
        let f = ((t - LAUNCH_ZOOM - LAUNCH_HOLD) / LAUNCH_FADE).clamp(0.0, 1.0);
        let out = 1.0 - f * f * (3.0 - 2.0 * f);
        (e, out, t >= LAUNCH_ZOOM + LAUNCH_HOLD + LAUNCH_FADE)
    }
}

/// Turnstile: lúc một tile bắt đầu lật, theo chỗ của nó trong `area` (0..1: trên xuống là chính,
/// trái sang phải góp ít hơn).
fn ts_delay(r: Rect, area: Rect) -> f32 {
    let y = ((r.top() - area.top()) / area.height().max(1.0)).clamp(0.0, 1.0);
    let x = ((r.left() - area.left()) / area.width().max(1.0)).clamp(0.0, 1.0);
    0.65 * y + 0.35 * x
}

/// Vẽ `draw` xoay quanh trục dọc `axis_x` một góc `deg` (dương: mép phải ra phía người nhìn),
/// có phối cảnh (điểm tụ ở độ cao `cy`, tầm nhìn `depth`), độ hiện `alpha`. Cái được vẽ tách
/// thành tam giác (chia nhỏ tam giác lớn để ảnh không méo), rồi chiếu từng đỉnh.
#[allow(clippy::too_many_arguments)]
fn paint_turned(ctx: &egui::Context, dst: &egui::Painter, axis_x: f32, cy: f32, depth: f32, deg: f32, alpha: f32, draw: impl FnOnce(&egui::Painter)) {
    let layer = egui::LayerId::new(egui::Order::Background, Id::unique("metro-turn"));
    draw(&egui::Painter::new(ctx.clone(), layer, Rect::EVERYTHING));
    let list = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    let (sin, cos) = deg.to_radians().sin_cos();
    let project = |p: Pos2| {
        let dx = p.x - axis_x;
        let s = depth / (depth - dx * sin).max(depth * 0.05);
        pos2(axis_x + dx * cos * s, cy + (p.y - cy) * s)
    };
    let mut tess = egui::epaint::Tessellator::new(ctx.pixels_per_point(), ctx.tessellation_options(|o| *o), ctx.fonts(|f| f.font_image_resolution()), vec![]);
    fn leaves(s: egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.into_iter().for_each(|s| leaves(s, out)),
            egui::Shape::Noop | egui::Shape::Callback(_) => {}
            s => out.push(s),
        }
    }
    let mut shapes = vec![];
    for c in list.all_entries() {
        let mut v = vec![];
        leaves(c.shape.clone(), &mut v);
        shapes.extend(v.into_iter().map(|s| (c.clip_rect, s)));
    }
    for (clip, s) in shapes {
        let mut m = egui::Mesh::with_texture(s.texture_id());
        tess.tessellate_shape(s, &mut m);
        if m.is_empty() {
            continue;
        }
        // cắt theo clip của nó ngay trên mặt phẳng (frame live đang trượt chỉ hiện trong tile)
        let cut = !clip.contains_rect(m.calc_bounds());
        let mut out = egui::Mesh::with_texture(m.texture_id);
        for tri in m.indices.chunks_exact(3) {
            let v = [m.vertices[tri[0] as usize], m.vertices[tri[1] as usize], m.vertices[tri[2] as usize]];
            if !cut {
                split(&mut out, v, &project, alpha, 0);
                continue;
            }
            let poly = clip_poly(v.to_vec(), clip);
            for i in 1..poly.len().saturating_sub(1) {
                split(&mut out, [poly[0], poly[i], poly[i + 1]], &project, alpha, 0);
            }
        }
        dst.add(egui::Shape::mesh(out));
    }
}

/// Đa giác `poly` cắt theo `clip` (Sutherland–Hodgman), nội suy vị trí, uv và màu ở mép cắt.
fn clip_poly(mut poly: Vec<egui::epaint::Vertex>, clip: Rect) -> Vec<egui::epaint::Vertex> {
    use egui::epaint::Vertex;
    let lerp = |a: &Vertex, b: &Vertex, t: f32| Vertex { pos: a.pos.lerp(b.pos, t), uv: a.uv.lerp(b.uv, t), color: a.color.lerp_to_gamma(b.color, t) };
    // mỗi cạnh của clip: khoảng cách có dấu (dương = bên trong)
    let edges: [&dyn Fn(Pos2) -> f32; 4] = [&|p| p.x - clip.left(), &|p| clip.right() - p.x, &|p| p.y - clip.top(), &|p| clip.bottom() - p.y];
    for d in edges {
        if poly.is_empty() {
            break;
        }
        let mut next = Vec::with_capacity(poly.len() + 2);
        for i in 0..poly.len() {
            let (a, b) = (&poly[i], &poly[(i + 1) % poly.len()]);
            let (da, db) = (d(a.pos), d(b.pos));
            if da >= 0.0 {
                next.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                next.push(lerp(a, b, da / (da - db)));
            }
        }
        poly = next;
    }
    poly
}

/// Một tam giác vào `out`, chiếu bằng `project`; cạnh dài hơn 24 điểm thì chia làm bốn trước.
fn split(out: &mut egui::Mesh, v: [egui::epaint::Vertex; 3], project: &impl Fn(Pos2) -> Pos2, alpha: f32, depth: u8) {
    let long = |a: &egui::epaint::Vertex, b: &egui::epaint::Vertex| a.pos.distance_sq(b.pos) > 24.0 * 24.0;
    if depth < 5 && (long(&v[0], &v[1]) || long(&v[1], &v[2]) || long(&v[2], &v[0])) {
        let mid = |a: egui::epaint::Vertex, b: egui::epaint::Vertex| egui::epaint::Vertex { pos: a.pos.lerp(b.pos, 0.5), uv: a.uv.lerp(b.uv, 0.5), color: a.color.lerp_to_gamma(b.color, 0.5) };
        let (a, b, c) = (mid(v[0], v[1]), mid(v[1], v[2]), mid(v[2], v[0]));
        for t in [[v[0], a, c], [a, v[1], b], [c, b, v[2]], [a, b, c]] {
            split(out, t, project, alpha, depth + 1);
        }
        return;
    }
    let i = out.vertices.len() as u32;
    for x in v {
        out.vertices.push(egui::epaint::Vertex { pos: project(x.pos), uv: x.uv, color: x.color.gamma_multiply(alpha) });
    }
    out.indices.extend([i, i + 1, i + 2]);
}

/// Tấm của tile đang mở: từ ô của tile tới `to` (cả Start screen), bo góc bớt dần, icon ở giữa
/// lớn dần; màu cửa sổ (có sắc màu nhấn của tile live nếu có).
fn paint_launch(p: &egui::Painter, look: &Look, l: &LaunchFx, to: Rect, e: f32) {
    let r = Rect::from_min_max(l.from.min.lerp(to.min, e), l.from.max.lerp(to.max, e));
    let radius = CornerRadius::same((tokens::RADIUS_LG * (1.0 - e)).round() as u8);
    p.rect_filled(r, radius, look.col.surface_window);
    if let Some(c) = l.accent {
        p.rect_filled(r, radius, c.gamma_multiply(if look.dark { 0.20 } else { 0.14 }));
    }
    let isz = l.icon_from + (LAUNCH_ICON - l.icon_from) * e;
    let ir = Rect::from_center_size(r.center(), vec2(isz, isz));
    let tex = (LAUNCH_ICON * look.ctx.pixels_per_point()).ceil() as u32;
    paint_icon(look.ctx, p, ir, l.icon.as_deref(), &l.id, tex, look.dark);
}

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

/// Một mặt vẽ được của tile: frame, và với `peek` là nửa nào (ảnh rồi chữ).
#[derive(Clone, Copy)]
struct Face<'a> {
    frame: &'a Frame,
    text: bool,
}

/// Các mặt của `tile` ở cỡ `size`, theo thứ tự lật. Tile small không có mặt live (chỉ icon và badge).
fn faces(tile: &Tile, size: Size) -> Vec<Face<'_>> {
    if size == Size::Small {
        return vec![];
    }
    tile.frames_for(size)
        .flat_map(|frame| {
            let halves: &[bool] = if frame.template == Template::Peek { &[false, true] } else { &[false] };
            halves.iter().map(move |&text| Face { frame, text })
        })
        .collect()
}

/// Frame đang hiện của một tile, và frame trước nó đang trượt ra (chỉ số, tiến độ 0..1).
#[derive(Clone, Copy)]
struct Shown {
    cur: usize,
    prev: Option<(usize, f32)>,
}

/// Lật frame của tile `k` (có `n` mặt): mỗi mặt đứng [`HOLD`] giây, tile đang trỏ vào thì đứng yên.
/// `phase` làm các tile lệch pha nhau. Trả mặt đang hiện và còn bao lâu thì cần vẽ lại.
fn flip(flips: &mut HashMap<String, (usize, f64, bool)>, k: &str, n: usize, phase: f64, hovered: bool, now: f64, factor: f32) -> (Shown, f64) {
    let e = flips.entry(k.to_string()).or_insert((0, now - phase, false));
    if n <= 1 {
        *e = (0, now, false);
        return (Shown { cur: 0, prev: None }, f64::INFINITY);
    }
    if e.0 >= n {
        *e = (0, now, false);
    }
    let slide = SLIDE * factor as f64;
    let mut el = now - e.1;
    // trỏ vào: giữ frame đang hiện (đợi trượt xong), rời ra thì đứng thêm ít nhất 1 giây
    if hovered && el > slide && el > HOLD - 1.0 {
        e.1 = now - (HOLD - 1.0);
        el = HOLD - 1.0;
    }
    if el >= HOLD {
        *e = ((e.0 + 1) % n, now, true);
        el = 0.0;
    }
    let prev = (e.2 && el < slide).then(|| ((e.0 + n - 1) % n, (el / slide) as f32));
    let wait = if prev.is_some() { 0.0 } else { HOLD - el };
    (Shown { cur: e.0, prev }, wait)
}

/// Một dòng chữ cắt bằng `…` trong bề ngang `w`, góc trên trái ở `at`. Trả chiều cao dòng.
fn text_line(p: &egui::Painter, text: &str, font: FontId, color: Color32, at: Pos2, w: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(1.0));
    let g = p.layout_job(job);
    let h = g.size().y;
    p.galley(at, g, color);
    h
}

/// Tên app ở góc dưới trái (từ medium trở lên). Trả mép trên của dòng tên.
fn name_label(p: &egui::Painter, look: &Look, r: Rect, name: &str, color: Color32) -> f32 {
    let pad = tokens::SPACE_8;
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), FontId::proportional(tokens::TEXT_SMALL), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 2.0 * pad);
    let g = p.layout_job(job);
    let top = r.bottom() - pad - g.size().y;
    p.galley(pos2(r.left() + pad, top), g, color);
    let _ = look;
    top
}

/// Mặt tĩnh: icon ở giữa, tên (hoặc `title`) ở góc dưới trái từ medium trở lên.
fn paint_icon_face(p: &egui::Painter, look: &Look, r: Rect, a: &AppEntry, size: Size, title: &str) {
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
        name_label(p, look, r, if title.is_empty() { &a.name } else { title }, look.col.text_primary);
    }
}

/// Mặt chữ (`text`, `list`, nửa sau của `peek`, `big-text`): nội dung ở trên, tên app và icon
/// nhỏ ở đáy để vẫn nhận ra tile của app nào. Dòng đầu chừa `badge` điểm bên phải cho badge.
#[allow(clippy::too_many_arguments)]
fn paint_text_face(p: &egui::Painter, look: &Look, r: Rect, a: &AppEntry, size: Size, f: &Frame, badge: f32) {
    let col = look.col;
    let pad = tokens::SPACE_8;
    let name_top = name_label(p, look, Rect::from_min_max(r.min, pos2(r.right() - 20.0, r.max.y)), &a.name, col.text_secondary);
    let ir = Rect::from_min_size(pos2(r.right() - pad - 16.0, r.bottom() - pad - 16.0), vec2(16.0, 16.0));
    paint_icon(look.ctx, p, ir, a.icon.as_deref(), &a.id, (16.0 * look.ctx.pixels_per_point()).ceil() as u32, look.dark);
    let bottom = name_top - tokens::SPACE_4;
    let mut x = r.left() + pad;
    let mut y = r.top() + pad;
    let mut w = r.width() - 2.0 * pad;
    if f.template == Template::BigText && !f.big.is_empty() {
        let g = p.layout_no_wrap(f.big.clone(), FontId::proportional(40.0), col.text_primary);
        let (bw, bh) = (g.size().x, g.size().y);
        p.galley(pos2(x, y - 4.0), g, col.text_primary);
        if size == Size::Wide {
            // cỡ rộng: số to bên trái, chữ bên phải
            x += bw + tokens::SPACE_12;
            w -= bw + tokens::SPACE_12;
            y += 4.0;
        } else {
            y += bh - 6.0;
        }
    }
    let list = f.template == Template::List;
    // bề ngang của dòng ở độ cao y: dòng nằm ngang badge thì ngắn lại
    let width = |y: f32| if y < r.top() + tokens::SPACE_4 + 16.0 { w - badge } else { w };
    if !f.title.is_empty() && y + 18.0 <= bottom {
        y += text_line(p, &f.title, FontId::new(14.0, w11ui::style::bold()), col.text_primary, pos2(x, y), width(y)) + 2.0;
    }
    for l in &f.lines {
        if y + 16.0 > bottom {
            break;
        }
        let c = if list { col.text_primary } else { col.text_secondary };
        y += text_line(p, l, FontId::proportional(tokens::TEXT_SMALL), c, pos2(x, y), width(y)) + if list { 4.0 } else { 1.0 };
    }
}

/// Ảnh của frame phủ kín `r` (cắt, không méo), bo góc như tile. `false` nếu không có / không
/// đọc được ảnh (vẽ mặt chữ thay); đang nạp thì chưa vẽ gì.
fn paint_image(p: &egui::Painter, look: &Look, r: Rect, f: &Frame) -> bool {
    let Some(path) = &f.image else { return false };
    let px = (r.width().max(r.height()) * look.ctx.pixels_per_point()).ceil() as u32;
    let hint = egui::SizeHint::Size { width: px, height: px, maintain_aspect_ratio: true };
    let uri = format!("file://{}", path.display());
    match look.ctx.try_load_texture(&uri, egui::TextureOptions::LINEAR, hint) {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            let (ta, ra) = (texture.size.x / texture.size.y.max(1.0), r.width() / r.height());
            let uv = if ta > ra {
                let u = ra / ta;
                Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0))
            } else {
                let v = ta / ra;
                Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0))
            };
            p.add(egui::epaint::RectShape::filled(r, CornerRadius::same(tokens::RADIUS_LG as u8), Color32::WHITE).with_texture(texture.id, uv));
            true
        }
        Ok(egui::load::TexturePoll::Pending { .. }) => true,
        Err(_) => false,
    }
}

/// Dải tối dần ở đáy ảnh, cao `h`: chữ trắng trên ảnh luôn đọc được.
fn scrim(p: &egui::Painter, r: Rect, h: f32) {
    let top = (r.bottom() - h).max(r.top());
    let mut m = egui::Mesh::default();
    let (clear, dark) = (Color32::from_black_alpha(0), Color32::from_black_alpha(180));
    m.colored_vertex(pos2(r.left(), top), clear);
    m.colored_vertex(pos2(r.right(), top), clear);
    m.colored_vertex(pos2(r.right(), r.bottom() - tokens::RADIUS_LG), dark);
    m.colored_vertex(pos2(r.left(), r.bottom() - tokens::RADIUS_LG), dark);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
    let low = Rect::from_min_max(pos2(r.left(), r.bottom() - tokens::RADIUS_LG), r.max);
    p.rect_filled(low, CornerRadius { nw: 0, ne: 0, sw: tokens::RADIUS_LG as u8, se: tokens::RADIUS_LG as u8 }, dark);
}

/// Vẽ một mặt của tile trong `r`; `badge`: bề ngang badge ở góc trên phải (0 nếu không có).
#[allow(clippy::too_many_arguments)]
fn paint_face(p: &egui::Painter, look: &Look, r: Rect, a: &AppEntry, size: Size, face: Face, badge: f32) {
    let f = face.frame;
    match f.template {
        Template::Icon => paint_icon_face(p, look, r, a, size, &f.title),
        Template::Image | Template::Peek if !face.text && paint_image(p, look, r, f) => {
            if f.template == Template::Image {
                scrim(p, r, 48.0);
                let text = if f.title.is_empty() { &a.name } else { &f.title };
                name_label(p, look, r, text, Color32::WHITE);
            }
        }
        _ => paint_text_face(p, look, r, a, size, f, badge),
    }
}

/// Vẽ một tile: tấm glass bo góc (pha `accent` của tile nếu có), rồi mặt đang hiện (live) hoặc
/// icon và tên (tĩnh), rồi badge.
#[allow(clippy::too_many_arguments)]
fn paint_tile(p: &egui::Painter, look: &Look, r: Rect, a: &AppEntry, size: Size, hov: f32, live: Option<&Tile>, shown: Option<Shown>) {
    let col = look.col;
    let fill = col.fill_control.lerp_to_gamma(col.fill_control_hover, hov);
    let stroke = col.stroke_hairline.lerp_to_gamma(col.stroke_control_hover, hov);
    let radius = CornerRadius::same(tokens::RADIUS_LG as u8);
    let glass = look.picture && look.cfg.style == Style::Glass;
    if look.picture {
        paint_backdrop(p, look, r, hov);
    }
    if glass {
        // kính lỏng: rê chuột chỉ sáng lên nhẹ, không phủ lớp control đục
        p.rect_filled(r, radius, hover_fill(look, hov, false));
    } else if look.picture {
        p.rect_filled(r, radius, frost_fill(look, hov));
    } else {
        p.rect_filled(r, radius, fill);
    }
    if let Some(c) = live.and_then(Tile::accent_color) {
        p.rect_filled(r, radius, c.gamma_multiply(if look.dark { 0.20 } else { 0.14 }));
    }
    let fs = live.map(|t| faces(t, size)).unwrap_or_default();
    let badge = live.and_then(|t| t.badge).map(|n| {
        let text = if n > 99 { "99+".to_string() } else { n.to_string() };
        let g = p.layout_no_wrap(text, FontId::new(11.0, w11ui::style::bold()), col.on_accent);
        let w = (g.size().x + 10.0).max(16.0);
        (g, w)
    });
    let bw = badge.as_ref().map_or(0.0, |(_, w)| w + tokens::SPACE_4);
    match shown.filter(|_| !fs.is_empty()) {
        None => paint_icon_face(p, look, r, a, size, ""),
        Some(s) => {
            let cp = p.with_clip_rect(r.intersect(p.clip_rect()));
            let face = |i: usize| fs[i.min(fs.len() - 1)];
            match s.prev {
                Some((pi, t)) => {
                    // frame mới trượt lên từ đáy, frame cũ trượt ra phía trên (ease-out)
                    let e = 1.0 - (1.0 - t).powi(3);
                    paint_face(&cp, look, r.translate(vec2(0.0, -e * r.height())), a, size, face(pi), bw);
                    paint_face(&cp, look, r.translate(vec2(0.0, (1.0 - e) * r.height())), a, size, face(s.cur), bw);
                }
                None => paint_face(&cp, look, r, a, size, face(s.cur), bw),
            }
        }
    }
    if !glass {
        p.rect_stroke(r, radius, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    }
    if let Some((g, w)) = badge {
        let b = Rect::from_min_size(pos2(r.right() - tokens::SPACE_4 - w, r.top() + tokens::SPACE_4), vec2(w, 16.0));
        p.rect_filled(b, CornerRadius::same(8), live.and_then(Tile::accent_color).unwrap_or(col.accent));
        p.galley(b.center() - g.size() / 2.0, g, col.on_accent);
    } else if look.is_new(a) {
        // app mới cài, chưa mở lần nào: nhãn "Mới" ở góc trên phải (tile nhỏ: chấm), như số đếm
        if size == Size::Small {
            p.circle(pos2(r.right() - 8.0, r.top() + 8.0), 4.0, col.accent, Stroke::new(1.5, col.surface_window));
        } else {
            let g = p.layout_no_wrap(t!("start.new_badge").to_string(), FontId::new(11.0, w11ui::style::bold()), col.on_accent);
            let b = Rect::from_min_size(pos2(r.right() - tokens::SPACE_4 - g.size().x - 12.0, r.top() + tokens::SPACE_4), vec2(g.size().x + 12.0, 16.0));
            p.rect_filled(b, CornerRadius::same(8), col.accent);
            p.galley(b.center() - g.size() / 2.0, g, col.on_accent);
        }
    }
}

/// Lớp control của tile kính mờ: trong mờ (`fill-control` của theme là màu đặc, sẽ che mất
/// ảnh mờ phía sau), sáng lên khi rê chuột.
fn frost_fill(look: &Look, hov: f32) -> Color32 {
    if look.dark { Color32::from_white_alpha((10.0 + 30.0 * hov) as u8) } else { Color32::from_white_alpha((70.0 + 100.0 * hov) as u8) }
}

/// Nền khi rê chuột (`hov` 0..1; `down`: đang nhấn). Trên ảnh nền sáng hơn `subtle-hover` của
/// theme, vì nền sau đã tối / rối; nhấn thì dịu lại.
fn hover_fill(look: &Look, hov: f32, down: bool) -> Color32 {
    let c = match (look.picture, look.dark, down) {
        (false, _, false) => look.col.subtle_hover,
        (false, _, true) => look.col.subtle_pressed,
        (true, true, false) => Color32::from_white_alpha(40),
        (true, true, true) => Color32::from_white_alpha(26),
        (true, false, false) => Color32::from_white_alpha(130),
        (true, false, true) => Color32::from_white_alpha(90),
    };
    c.gamma_multiply(hov)
}

/// Nền của một tile khi Start screen nằm trên ảnh: phần ảnh nền sau tile, đã làm mờ (kính mờ),
/// rồi lớp màu Acrylic; kiểu Glass của dock thì lớp kính lỏng (ít màu hơn, ánh loang và viền sáng).
fn paint_backdrop(p: &egui::Painter, look: &Look, r: Rect, hov: f32) {
    let radius = CornerRadius::same(tokens::RADIUS_LG as u8);
    if let Some((tex, uv, screen)) = look.frost {
        let map = |q: Pos2| pos2(uv.min.x + (q.x - screen.min.x) / screen.width() * uv.width(), uv.min.y + (q.y - screen.min.y) / screen.height() * uv.height());
        p.add(egui::epaint::RectShape::filled(r, radius, Color32::WHITE).with_texture(tex, Rect::from_min_max(map(r.min), map(r.max))));
        // Acrylic: cùng lớp phủ như ảnh nền quanh tile. Kính lỏng tối: phủ nhẹ hơn, kính sáng hơn nền
        // sau nó một chút (hai lớp tối chồng nhau làm tile tối quá)
        let glass_dark = look.cfg.style == Style::Glass && look.dark;
        let veil = if glass_dark { Color32::from_black_alpha(95) } else { crate::wallpaper::veil(look.dark) };
        p.rect_filled(r, radius, veil);
    }
    if look.cfg.style == Style::Glass {
        let pointer = look.ctx.pointer_hover_pos();
        let tint = match (look.frost.is_some(), look.dark) {
            (true, true) => 0.32,
            (true, false) => 0.45,
            (false, _) => 0.6,
        } + if look.dark { 0.0 } else { 0.08 * hov }; // tint tối thêm thì tile tối đi khi rê chuột
        p.add(crate::glass::shape(r, tokens::RADIUS_LG, &crate::glass::Glass { dark: look.dark, tint, pointer, strength: 1.0 }));
    } else {
        // Acrylic: màu nền của theme phủ lên ảnh mờ; chưa có ảnh mờ thì đục hơn
        let a = if look.frost.is_some() { 90 } else { 180 };
        let tone = if look.dark { Color32::from_rgba_unmultiplied(32, 32, 32, a) } else { Color32::from_rgba_unmultiplied(243, 243, 243, a) };
        p.rect_filled(r, radius, tone);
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
        let mut look = Look { ctx, col: &col, cfg, dark, tex_px: (40.0 * ctx.pixels_per_point()).ceil() as u32, now: crate::apps::now(), cols: COLS, picture: self.bg.as_ref().is_some_and(|(_, p)| p.is_some()), frost: self.frost };
        let (q, list) = self.matches(apps);
        let fresh = Self::fresh(&look, apps);
        let renaming = self.rename.is_some();
        let fade = self.fade_in(ctx);
        let mut close = false;
        let mut go = None;
        // đang mở app từ một tile: chỉ còn hoạt ảnh, không nhận thao tác nào nữa
        let launching = self.launch.as_ref().map(LaunchFx::phase);
        if let Some((_, _, done)) = launching {
            if done {
                self.launch = None;
                self.open = false;
                self.drag = None;
                return free;
            }
            ctx.request_repaint();
        }
        let (zoom_e, out) = launching.map_or((0.0, 1.0), |(e, o, _)| (e, o));
        let acts_before = acts.len();

        let area = egui::Area::new(Id::unique("start-screen")).order(egui::Order::Foreground).fixed_pos(free.min).show(ctx, |ui| {
            ui.set_clip_rect(free);
            ui.allocate_exact_size(free.size(), Sense::hover());
            ui.multiply_opacity(fade * out);
            let splash = ui.painter().clone();
            // các tile khác mờ đi khi tile được bấm phóng lên; Turnstile: tile tự lật, phần còn lại
            // (tiêu đề, ô tìm, nút) mờ đi ngay lúc đầu
            let turn = self.launch.as_ref().filter(|l| l.kind == TileAnim::Turnstile).map(|l| (l.t() / 0.15).min(1.0));
            ui.multiply_opacity(turn.map_or(1.0 - zoom_e, |f| 1.0 - f));
            // mở: trượt lên nhẹ và hiện dần
            let inner = free.translate(vec2(0.0, (1.0 - fade) * 24.0));
            let p = ui.painter().clone();

            // ---- đầu: "Start" bên trái; ô tìm, người dùng, nút nguồn bên phải
            let head_y = inner.top() + 48.0;
            let apps_page = q.is_empty() && self.page == Page::All;
            let title = if apps_page { t!("start.apps") } else { t!("start.button") };
            p.text(pos2(inner.left() + EDGE, head_y), Align2::LEFT_CENTER, title, FontId::proportional(tokens::TEXT_DISPLAY + 6.0), col.text_primary);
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

            // ---- thân: đổi trang thì trượt theo chiều dọc và hiện dần (Ứng dụng ở dưới trang tile)
            let t = self.page_at.map_or(1.0, |(at, _)| (at.elapsed().as_secs_f32() / 0.25).min(1.0));
            if t < 1.0 {
                ctx.request_repaint();
            }
            let e = 1.0 - (1.0 - t).powi(3);
            let off = (1.0 - e) * 48.0 * self.page_at.map_or(0.0, |(_, d)| d);
            let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            bui.multiply_opacity(e);
            let ui = &mut bui;
            let body = Rect::from_min_max(pos2(inner.left() + EDGE, inner.top() + 104.0), pos2(inner.right() - EDGE, inner.bottom() - 56.0)).translate(vec2(0.0, off));
            if !q.is_empty() {
                // kết quả tìm: một cột giữa màn hình, cao tới gần đáy
                let w = body.width().min(PANEL_W);
                let panel = Rect::from_min_size(pos2(body.center().x - w / 2.0, body.top()), vec2(w, inner.bottom() - 24.0 - body.top()));
                look.cols = ((w / 104.0).floor() as usize).max(1);
                let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(panel).layout(egui::Layout::top_down(egui::Align::Min)));
                close |= results(&mut pui, &look, &list, acts);
            } else if self.page == Page::All {
                close |= self.apps_view(ui, &look, body, inner, &list, &fresh, acts);
                if !self.zoom && text_button(ui, &look, pos2(body.left() - 12.0, inner.bottom() - 16.0 + off), &t!("start.button"), Icon::Up) {
                    go = Some(Page::Home);
                }
            } else {
                close |= self.tiles(ui, &look, body, inner, apps, acts);
                if text_button(ui, &look, pos2(body.left() - 12.0, inner.bottom() - 16.0 + off), &t!("start.all_apps"), Icon::Down) {
                    go = Some(Page::All);
                }
            }
            if let Some(l) = self.launch.as_ref().filter(|l| l.kind == TileAnim::Zoom) {
                paint_launch(&splash, &look, l, free, l.phase().0);
            }
        });
        if launching.is_some() {
            acts.truncate(acts_before);
            return area.response.rect;
        }
        // Esc: bỏ đổi tên nhóm, đóng menu nguồn, xoá chữ tìm, về trang tile, rồi mới đóng
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if renaming {
                self.rename = None;
            } else if self.power_menu {
                self.power_menu = false;
            } else if !self.query.is_empty() {
                self.query.clear();
            } else if self.zoom {
                self.zoom = false;
            } else if self.page == Page::All {
                go = Some(Page::Home);
            } else {
                close = true;
            }
        }
        if let Some(p) = go {
            self.go(p);
        }
        if close && self.launch.is_none() && self.closing.is_none() {
            self.close(cfg);
        }
        area.response.rect
    }

    /// Turnstile của một tile ở ô `r` (`area`: cả Start screen): (góc, độ hiện) khi nó đang lật
    /// ra (mở app) hay lật vào (vừa mở Start screen), `None` khi đứng yên.
    fn turn_of(&self, look: &Look, r: Rect, tile: &str, area: Rect) -> Option<(f32, f32)> {
        if let Some(l) = self.launch.as_ref().filter(|l| l.kind == TileAnim::Turnstile) {
            let d = if l.tile == tile { TS_SPAN + TS_TAP } else { ts_delay(r, area) * TS_SPAN };
            let u = ((l.t() - d) / TS_DUR).clamp(0.0, 1.0);
            // nhanh dần khi lật ra, mờ đi ở nửa sau
            return Some((TS_ANGLE * u * u, 1.0 - u.powi(3)));
        }
        if look.cfg.tile_anim != TileAnim::Turnstile {
            return None;
        }
        let factor = crate::live::anim_factor();
        if factor <= 0.0 {
            return None;
        }
        let t = self.turn_in_at?.elapsed().as_secs_f32() / factor;
        if t >= TS_IN_SPAN + TS_IN_DUR {
            return None;
        }
        look.ctx.request_repaint();
        let u = ((t - ts_delay(r, area) * TS_IN_SPAN) / TS_IN_DUR).clamp(0.0, 1.0);
        // lật vào từ phía sau, chậm dần; hiện ra trong nửa đầu
        let e = 1.0 - (1.0 - u).powi(3);
        Some((-TS_ANGLE * (1.0 - e), (u * 2.0).min(1.0)))
    }

    /// Độ hiện của Start screen (nền của nó do dock vẽ): mờ dần ở cuối hoạt ảnh mở app.
    pub fn launch_out(&self) -> f32 {
        self.launch.as_ref().map_or(1.0, |l| l.phase().1)
    }

    /// Hoạt ảnh mở app từ tile ở ô `r` (không có khi tắt trong cài đặt, hay KDE tắt hoạt ảnh).
    fn launch_fx(kind: TileAnim, tile: &str, r: Rect, size: Size, a: &AppEntry, accent: Option<Color32>) -> Option<LaunchFx> {
        let factor = crate::live::anim_factor();
        if kind == TileAnim::Off || factor <= 0.0 {
            return None;
        }
        let icon_from = match size {
            Size::Small => 28.0,
            Size::Medium | Size::Wide => 44.0,
            Size::Large => 72.0,
        } * r.width().min(r.height()) / span(size.cells().1.min(size.cells().0));
        Some(LaunchFx { kind, tile: tile.to_string(), at: std::time::Instant::now(), from: r, icon_from, icon: a.icon.clone(), id: a.id.clone(), accent, factor })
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
        let now = ctx.input(|i| i.time);
        let factor = crate::live::anim_factor();
        let mut wait = f64::INFINITY;
        let mut launch = None;
        for (i, t) in placed.iter().enumerate() {
            let id = Id::unique(("metro-tile", &t.tile.id));
            let resp = tui.interact(t.rect, id, Sense::click_and_drag());
            let k = crate::live::key(&t.tile.id);
            let live = self.live.get(k).filter(|_| t.tile.live);
            // đang lật (Turnstile): frame live đứng yên như khi trỏ vào, không trượt giữa chừng
            let turning = self.turn_of(look, t.rect, &t.tile.id, inner).is_some();
            let shown = live.map(|lt| {
                // lệch pha theo thứ tự tile (tỉ lệ vàng): hai tile gần nhau không lật cùng lúc
                let phase = (i as f64 * 0.618_034).fract() * HOLD;
                let (s, w) = flip(&mut self.flips, k, faces(lt, t.tile.size).len(), phase, resp.hovered() || turning, now, factor);
                wait = wait.min(w);
                s
            });
            let dragged = self.drag.as_ref().is_some_and(|d| d.id == t.tile.id);
            let hov = ctx.animate_bool_with_time(id.with("hov"), resp.hovered() && self.drag.is_none(), 0.12);
            let down = resp.is_pointer_button_down_on() && self.drag.is_none();
            let s = ctx.animate_value_with_time(id.with("press"), if down { 0.97 } else { 1.0 }, 0.08);
            let mut tp = p.clone();
            if dragged {
                tp.multiply_opacity(0.3);
            }
            let tr = Rect::from_center_size(t.rect.center(), t.rect.size() * s);
            match self.turn_of(look, t.rect, &t.tile.id, inner) {
                // lật: vẽ cả tile (chữ, nội dung live) rồi chiếu theo phối cảnh; không theo độ mờ
                // của phần còn lại, và ra được ngoài dải tile (tới mép Start screen)
                Some((deg, a)) => {
                    if a > 0.004 && t.rect.intersects(clip) {
                        let wp = ctx.layer_painter(tui.layer_id()).with_clip_rect(inner);
                        paint_turned(ctx, &wp, inner.left(), inner.center().y, inner.width() * 1.6, deg, a, |sp| paint_tile(sp, look, tr, t.app, t.tile.size, hov, live, shown));
                    }
                }
                None => paint_tile(&tp, look, tr, t.app, t.tile.size, hov, live, shown),
            }
            if let Some(pp) = resp.interact_pointer_pos().filter(|_| resp.drag_started()) {
                self.drag = Some(Drag { id: t.tile.id.clone(), grab: pp - t.rect.min, size: t.tile.size });
            }
            if resp.clicked() {
                acts.push(Action::Open(t.app.id.clone()));
                close = true;
                launch = Self::launch_fx(look.cfg.tile_anim, &t.tile.id, t.rect, t.tile.size, t.app, live.and_then(Tile::accent_color));
            }
            let resp = if self.drag.is_none() { resp.on_hover_text_at_pointer(&t.app.name) } else { resp };
            resp.context_menu(|ui| {
                ctxmenu::begin(ui);
                if ctxmenu::item(ui, Some(Icon::Open), &t!("dock.open"), "", true).clicked() {
                    acts.push(Action::Open(t.app.id.clone()));
                    close = true;
                    launch = Self::launch_fx(look.cfg.tile_anim, &t.tile.id, t.rect, t.tile.size, t.app, live.and_then(Tile::accent_color));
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
                // có nội dung live (hay đang tắt): bật / tắt được
                if live.is_some() || !t.tile.live {
                    let key = if t.tile.live { "start.live_off" } else { "start.live_on" };
                    if ctxmenu::item(ui, None, &t!(key), "", true).clicked() {
                        acts.push(Action::TileLive(t.tile.id.clone(), !t.tile.live));
                        ui.close();
                    }
                }
                ctxmenu::separator(ui);
                app_pin_items(ui, t.app, acts);
            });
        }

        if launch.is_some() {
            self.launch = launch;
            self.drag = None;
        }
        if wait.is_finite() && self.drag.is_none() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.0)));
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
                let live = self.live.get(crate::live::key(&t.tile.id)).filter(|_| t.tile.live);
                paint_tile(&lp, look, ghost, t.app, d.size, 1.0, live, live.map(|_| Shown { cur: self.flips.get(crate::live::key(&t.tile.id)).map_or(0, |f| f.0), prev: None }));
            }
            if ctx.input(|i| i.pointer.any_released()) {
                if let Some(to) = target {
                    acts.push(Action::TileMove(d.id.clone(), to));
                }
                self.drag = None;
            }
        }

        // ---- thanh cuộn mảnh ở đáy khi các nhóm rộng hơn màn hình
        scroll_bar(ui, look, body, content_w, &mut self.scroll, "metro-scroll");
        close
    }
}

/// Thanh cuộn ngang mảnh dưới `body` khi nội dung (`content_w`) rộng hơn nó; kéo để cuộn.
fn scroll_bar(ui: &mut egui::Ui, look: &Look, body: Rect, content_w: f32, scroll: &mut f32, salt: &'static str) {
    let (ctx, col) = (look.ctx, look.col);
    let max = (content_w - body.width()).max(0.0);
    if max <= 0.0 {
        return;
    }
    // bắt đầu sau nút "Mọi ứng dụng ↓" / "Start ↑" ở góc dưới trái
    let track = Rect::from_min_max(pos2(body.left() + 160.0, body.bottom() + 20.0), pos2(body.right(), body.bottom() + 24.0));
    let resp = ui.interact(track.expand2(vec2(0.0, 6.0)), Id::unique(salt), Sense::click_and_drag());
    let hov = ctx.animate_bool_with_time(Id::unique((salt, "hov")), resp.hovered() || resp.dragged(), 0.12);
    let thumb_w = (track.width() * body.width() / content_w).max(48.0);
    let thumb_x = track.left() + (track.width() - thumb_w) * *scroll / max;
    if resp.dragged() {
        *scroll = (*scroll + resp.drag_delta().x * max / (track.width() - thumb_w).max(1.0)).clamp(0.0, max);
    }
    let h = 2.0 + 4.0 * hov;
    let thumb = Rect::from_min_size(pos2(thumb_x, track.center().y - h / 2.0), vec2(thumb_w, h));
    ui.painter().rect_filled(thumb, CornerRadius::same(4), col.text_secondary.gamma_multiply(0.5 + 0.3 * hov));
}

/// Chia app thành nhóm cho trang Ứng dụng: "Mới cài đặt" (nếu có), rồi '#', rồi A–Z.
fn letter_groups<'a>(list: &[(u8, &'a AppEntry)], fresh: &[&'a AppEntry]) -> Vec<(Option<char>, Vec<&'a AppEntry>)> {
    let mut groups: Vec<(Option<char>, Vec<&'a AppEntry>)> = vec![];
    if !fresh.is_empty() {
        groups.push((None, fresh.to_vec()));
    }
    let mut letters: Vec<(char, Vec<&'a AppEntry>)> = vec![];
    for (_, a) in list {
        let l = letter(&a.name);
        match letters.iter_mut().find(|(c, _)| *c == l) {
            Some((_, v)) => v.push(a),
            None => letters.push((l, vec![a])),
        }
    }
    // '#' đứng đầu, như Windows 8.1
    letters.sort_by_key(|(c, _)| if *c == '#' { ' ' } else { *c });
    groups.extend(letters.into_iter().map(|(c, v)| (Some(c), v)));
    groups
}

impl Start {
    /// Trang Ứng dụng kiểu Windows 8.1: nhóm "Mới cài đặt", rồi các nhóm chữ cái; mỗi nhóm là
    /// các cột icon + tên xếp từ trên xuống, cuộn ngang như trang tile. Bấm chữ đầu nhóm: thu nhỏ
    /// thành lưới chữ cái, bấm một chữ để nhảy tới. Trả đã mở app.
    #[allow(clippy::too_many_arguments)]
    fn apps_view(&mut self, ui: &mut egui::Ui, look: &Look, body: Rect, inner: Rect, list: &[(u8, &AppEntry)], fresh: &[&AppEntry], acts: &mut Vec<Action>) -> bool {
        let (ctx, col) = (look.ctx, look.col);
        let groups = letter_groups(list, fresh);
        if groups.is_empty() {
            ui.painter().text(body.center(), Align2::CENTER_CENTER, t!("start.none"), FontId::proportional(tokens::TEXT_BODY), col.text_secondary);
            return false;
        }
        if self.zoom {
            self.letter_grid(ui, look, body, &groups);
            return false;
        }
        let rows = (((body.height() - GROUP_HEAD) / APP_H).floor() as usize).max(1);

        // ---- đặt chỗ (toạ độ x tính từ đầu nội dung)
        let mut x = 0.0;
        let mut starts = vec![];
        for (_, v) in &groups {
            let ncols = v.len().div_ceil(rows);
            let w = ncols as f32 * APP_W + (ncols.saturating_sub(1)) as f32 * APP_COL_GAP;
            starts.push((x, w));
            x += w + LETTER_GAP;
        }
        let content_w = x - LETTER_GAP;
        let max = (content_w - body.width()).max(0.0);
        if let Some(c) = self.apps_jump.take() {
            if let Some(i) = groups.iter().position(|(l, _)| *l == Some(c)) {
                self.apps_scroll = starts[i].0;
            }
        }
        if ui.rect_contains_pointer(inner) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            self.apps_scroll -= d.x + d.y;
        }
        self.apps_scroll = self.apps_scroll.clamp(0.0, max);
        let origin = body.left() - self.apps_scroll;

        let clip = Rect::from_x_y_ranges(inner.x_range(), (body.top() - 4.0)..=(body.bottom() + 4.0));
        let mut gui = ui.new_child(egui::UiBuilder::new().max_rect(clip));
        gui.set_clip_rect(clip.intersect(ui.clip_rect()));
        let p = gui.painter().clone();
        let mut close = false;
        let name_font = FontId::proportional(tokens::TEXT_BODY);
        for ((l, apps), (gx, gw)) in groups.iter().zip(&starts) {
            let left = origin + gx;
            if left > clip.right() || left + gw < clip.left() {
                continue;
            }
            // ---- chữ đầu nhóm: bấm để thu nhỏ; cả dải trên các cột app của nhóm bấm được (chỉ chữ
            // thì quá bé để nhắm)
            let label = l.map_or_else(|| t!("start.new_apps").to_string(), |c| c.to_string());
            let lg = p.layout_no_wrap(label, FontId::new(20.0, w11ui::style::bold()), col.text_primary);
            let head = Rect::from_min_size(pos2(left - 4.0, body.top()), vec2(gw.max(lg.size().x) + 8.0, GROUP_HEAD - GAP));
            let resp = gui.interact(head, Id::unique(("metro-letter", *l)), Sense::click());
            let hov = ctx.animate_bool_with_time(Id::unique(("metro-letter-hov", *l)), resp.hovered(), 0.12);
            if hov > 0.0 {
                p.rect_filled(head, CornerRadius::same(tokens::RADIUS_SM as u8), hover_fill(look, hov, false));
            }
            p.galley(pos2(left, head.center().y - lg.size().y / 2.0), lg, col.text_primary);
            if resp.clicked() {
                self.zoom = true;
            }
            // ---- các app: cột từ trên xuống
            let top = body.top() + GROUP_HEAD;
            for (i, a) in apps.iter().enumerate() {
                let (c, r) = (i / rows, i % rows);
                let rect = Rect::from_min_size(pos2(left + c as f32 * (APP_W + APP_COL_GAP), top + r as f32 * APP_H), vec2(APP_W, APP_H - 4.0));
                let id = Id::unique(("metro-app", *l, &a.id));
                let resp = gui.interact(rect, id, Sense::click());
                let hov = ctx.animate_bool_with_time(id.with("hov"), resp.hovered(), 0.12);
                let down = resp.is_pointer_button_down_on();
                if hov > 0.0 {
                    let fill = hover_fill(look, 1.0, down);
                    p.rect_filled(rect, CornerRadius::same(tokens::RADIUS_MD as u8), fill.gamma_multiply(hov));
                }
                let isz = 32.0 * if down { 0.92 } else { 1.0 };
                let ir = Rect::from_center_size(pos2(rect.left() + 8.0 + 16.0, rect.center().y), vec2(isz, isz));
                if look.picture {
                    // trên ảnh nền: khung icon là kính như tile (ảnh mờ sau nó, Acrylic hay kính lỏng)
                    let pr = Rect::from_center_size(ir.center(), vec2(40.0, 40.0));
                    paint_backdrop(&p, look, pr, hov);
                    if look.cfg.style != Style::Glass {
                        p.rect(pr, CornerRadius::same(tokens::RADIUS_LG as u8), frost_fill(look, hov), Stroke::new(1.0, col.stroke_hairline), egui::StrokeKind::Inside);
                    }
                } else {
                    p.add(plate_tile(ctx, ir, look.tex_px, col, look.cfg));
                }
                paint_icon(ctx, &p, ir, a.icon.as_deref(), &a.id, look.tex_px, look.dark);
                if l.is_some() && look.is_new(a) {
                    p.circle(ir.right_top() + vec2(-1.0, 1.0), 4.0, col.accent, Stroke::new(1.5, col.surface_window));
                }
                let tx = rect.left() + 8.0 + 32.0 + 12.0;
                let mut job = egui::text::LayoutJob::simple(a.name.clone(), name_font.clone(), col.text_primary, rect.right() - 8.0 - tx);
                job.wrap.max_rows = 2;
                let g = ui.fonts_mut(|f| f.layout_job(job));
                p.galley(pos2(tx, rect.center().y - g.size().y / 2.0), g, col.text_primary);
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
                    app_pin_items(ui, a, acts);
                });
            }
        }
        scroll_bar(ui, look, body, content_w, &mut self.apps_scroll, "metro-apps-scroll");
        close
    }

    /// Lưới chữ cái (# A–Z) giữa màn hình khi trang Ứng dụng thu nhỏ: chữ có app thì bấm được,
    /// bấm là nhảy tới nhóm đó; chữ không có app thì mờ.
    fn letter_grid(&mut self, ui: &mut egui::Ui, look: &Look, body: Rect, groups: &[(Option<char>, Vec<&AppEntry>)]) {
        let (ctx, col) = (look.ctx, look.col);
        let letters: Vec<char> = std::iter::once('#').chain('A'..='Z').collect();
        let cols = ((body.width() / (ZOOM_CELL + GAP)).floor() as usize).clamp(1, 7);
        let rows = letters.len().div_ceil(cols);
        let size = vec2(cols as f32 * (ZOOM_CELL + GAP) - GAP, rows as f32 * (ZOOM_CELL + GAP) - GAP);
        let at = pos2(body.center().x - size.x / 2.0, body.center().y - size.y / 2.0);
        let p = ui.painter().clone();
        let mut pick = None;
        for (i, c) in letters.iter().enumerate() {
            let r = Rect::from_min_size(at + vec2((i % cols) as f32 * (ZOOM_CELL + GAP), (i / cols) as f32 * (ZOOM_CELL + GAP)), vec2(ZOOM_CELL, ZOOM_CELL));
            let has = groups.iter().any(|(l, _)| *l == Some(*c));
            let id = Id::unique(("metro-zoom", *c));
            let resp = ui.interact(r, id, if has { Sense::click() } else { Sense::hover() });
            let hov = ctx.animate_bool_with_time(id.with("hov"), has && resp.hovered(), 0.12);
            let fill = col.fill_control.lerp_to_gamma(col.fill_control_hover, hov);
            if look.picture {
                paint_backdrop(&p, look, r, hov);
            }
            if look.picture && look.cfg.style == Style::Glass {
                p.rect_filled(r, CornerRadius::same(tokens::RADIUS_LG as u8), hover_fill(look, hov, false));
            } else {
                let fill = if look.picture { frost_fill(look, hov) } else { fill };
                p.rect(r, CornerRadius::same(tokens::RADIUS_LG as u8), fill, Stroke::new(1.0, col.stroke_hairline), egui::StrokeKind::Inside);
            }
            let color = if has { col.text_primary } else { col.text_disabled };
            p.text(r.center(), Align2::CENTER_CENTER, c.to_string(), FontId::new(32.0, w11ui::style::bold()), color);
            if has && resp.clicked() {
                pick = Some(*c);
            }
        }
        if let Some(c) = pick {
            self.apps_jump = Some(c);
            self.zoom = false;
        } else if ctx.input(|i| i.pointer.any_click()) && ctx.pointer_hover_pos().is_some_and(|pp| !Rect::from_min_size(at, size).contains(pp) && body.contains(pp)) {
            // bấm ra ngoài lưới: về lại danh sách
            self.zoom = false;
        }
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
    fn flips_hold_slide_and_pause_on_hover() {
        let mut m = HashMap::new();
        // lần đầu: hiện frame 0, không trượt
        let (s, w) = flip(&mut m, "a", 3, 0.0, false, 100.0, 1.0);
        assert_eq!((s.cur, s.prev.is_none()), (0, true));
        assert!((w - HOLD).abs() < 1e-9);
        // hết HOLD: sang frame 1, frame 0 đang trượt ra
        let (s, _) = flip(&mut m, "a", 3, 0.0, false, 106.1, 1.0);
        assert_eq!(s.cur, 1);
        assert_eq!(s.prev.map(|p| p.0), Some(0));
        let (s, _) = flip(&mut m, "a", 3, 0.0, false, 106.5, 1.0);
        assert!(s.prev.is_none());
        // trỏ vào: đứng yên mãi
        let (s, _) = flip(&mut m, "a", 3, 0.0, true, 200.0, 1.0);
        assert_eq!(s.cur, 1);
        // rời ra: còn đứng ít nhất 1 giây
        let (s, w) = flip(&mut m, "a", 3, 0.0, false, 200.0, 1.0);
        assert_eq!(s.cur, 1);
        assert!(w >= 1.0 - 1e-9);
        // tắt hiệu ứng: đổi frame ngay, không trượt
        let (s, _) = flip(&mut m, "a", 3, 0.0, false, 201.01, 0.0);
        assert_eq!((s.cur, s.prev.is_none()), (2, true));
        // một frame: không lật
        let (s, w) = flip(&mut m, "b", 1, 3.0, false, 999.0, 1.0);
        assert_eq!(s.cur, 0);
        assert!(w.is_infinite());
    }

    /// Chạy `paint_turned` với một hình chữ nhật 100..200 × 100..200, trục ở x = 0, trả khung
    /// của cái đã vẽ.
    fn turned_bounds(deg: f32) -> Rect {
        let ctx = egui::Context::default();
        let mut got = Rect::NOTHING;
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx().clone();
            let dst = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("t")));
            paint_turned(&ctx, &dst, 0.0, 150.0, 1000.0, deg, 1.0, |p| {
                p.rect_filled(Rect::from_min_max(pos2(100.0, 100.0), pos2(200.0, 200.0)), 0, Color32::RED);
            });
        });
        for c in &out.shapes {
            if let egui::Shape::Mesh(m) = &c.shape {
                for v in &m.vertices {
                    got.extend_with(v.pos);
                }
            }
        }
        got
    }

    #[test]
    fn clip_poly_cuts_at_the_rect() {
        let v = |x: f32, y: f32| egui::epaint::Vertex { pos: pos2(x, y), uv: pos2(x / 100.0, y / 100.0), color: Color32::WHITE };
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 50.0));
        let p = clip_poly(vec![v(0.0, 0.0), v(100.0, 0.0), v(0.0, 100.0)], clip);
        assert!(p.iter().all(|x| clip.expand(0.001).contains(x.pos)));
        // uv nội suy theo vị trí
        assert!(p.iter().all(|x| (x.uv.x - x.pos.x / 100.0).abs() < 1e-4));
        // ngoài hẳn: hết
        assert!(clip_poly(vec![v(60.0, 60.0), v(90.0, 60.0), v(60.0, 90.0)], clip).is_empty());
    }

    #[test]
    fn turned_projects_around_the_left_axis() {
        // không xoay: như cũ (trừ viền khử răng cưa nửa điểm)
        let r = turned_bounds(0.0);
        assert!((r.left() - 100.0).abs() < 1.0 && (r.right() - 200.0).abs() < 1.0, "{r:?}");
        // mép phải ra phía người nhìn: hẹp lại theo cos, to ra theo phối cảnh, vẫn quanh y = 150
        let r = turned_bounds(60.0);
        let s = 1000.0 / (1000.0 - 200.0 * 60f32.to_radians().sin());
        assert!((r.right() - 200.0 * 0.5 * s).abs() < 1.5, "{r:?}");
        assert!((r.bottom() - (150.0 + 50.0 * s)).abs() < 1.5, "{r:?}");
        // lật vào từ phía sau: nhỏ lại
        let r = turned_bounds(-60.0);
        assert!(r.height() < 100.0 && r.right() < 110.0, "{r:?}");
    }

    #[test]
    fn launch_zooms_holds_then_fades() {
        let at = |secs: f32, factor: f32| LaunchFx {
            kind: TileAnim::Zoom,
            tile: "a".into(),
            at: std::time::Instant::now() - std::time::Duration::from_secs_f32(secs),
            from: Rect::from_min_size(pos2(0.0, 0.0), vec2(104.0, 104.0)),
            icon_from: 44.0,
            icon: None,
            id: "a".into(),
            accent: None,
            factor,
        }
        .phase();
        // đầu: chưa phóng, còn hiện
        let (e, o, done) = at(0.0, 1.0);
        assert!(e < 0.05 && o == 1.0 && !done);
        // phóng xong, đang đứng: phủ kín, chưa mờ
        let (e, o, done) = at(LAUNCH_ZOOM + LAUNCH_HOLD / 2.0, 1.0);
        assert!(e > 0.999 && o == 1.0 && !done);
        // giữa lúc mờ
        let (_, o, done) = at(LAUNCH_ZOOM + LAUNCH_HOLD + LAUNCH_FADE / 2.0, 1.0);
        assert!(o > 0.3 && o < 0.7 && !done);
        // hết giờ
        assert!(at(LAUNCH_ZOOM + LAUNCH_HOLD + LAUNCH_FADE + 0.01, 1.0).2);
        // KDE chạy hoạt ảnh nhanh gấp đôi: xong sớm gấp đôi
        assert!(at((LAUNCH_ZOOM + LAUNCH_HOLD + LAUNCH_FADE) / 2.0 + 0.01, 0.5).2);
    }

    #[test]
    fn faces_split_peek_and_skip_small() {
        let t = Tile {
            frames: vec![
                Frame { template: Template::Peek, ..Default::default() },
                Frame { template: Template::Text, sizes: vec![Wide], ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(faces(&t, Medium).iter().map(|f| f.text).collect::<Vec<_>>(), [false, true]);
        assert_eq!(faces(&t, Wide).len(), 3);
        assert!(faces(&t, Small).is_empty());
    }

    #[test]
    fn spans() {
        assert_eq!(span(1), 48.0);
        assert_eq!(span(2), 104.0);
        assert_eq!(span(4), 216.0);
    }
}
