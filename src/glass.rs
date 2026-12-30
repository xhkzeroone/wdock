//! Kiểu "kính lỏng" (Liquid Glass): nền trong, ánh sáng loang ở mép trên và dưới, viền sáng đổi
//! độ sáng theo hướng (sáng nhất ở mép trên bên trái, mép dưới bên phải hắt nhẹ), và một vầng sáng
//! dưới con trỏ. Không bẻ cong được hình nền phía sau: app Wayland không đọc được những gì nằm sau
//! nó, chỉ compositor làm mờ được (bật "làm mờ" để kính trông thật hơn).

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

pub struct Glass {
    pub dark: bool,
    /// Độ đục của lớp màu nền (0 = trong suốt).
    pub tint: f32,
    /// Con trỏ (toạ độ màn hình), cho vầng sáng.
    pub pointer: Option<Pos2>,
    /// Nhân độ sáng của ánh loang và viền (ô icon nhỏ dùng ít hơn thanh).
    pub strength: f32,
}

impl Glass {
    fn base(&self) -> [f32; 3] {
        if self.dark { [26.0, 26.0, 30.0] } else { [246.0, 246.0, 249.0] }
    }

    /// Màu một điểm của mặt kính: lớp màu nền, rồi phủ ánh trắng `w`.
    fn mix(&self, w: f32) -> Color32 {
        let a = self.tint.clamp(0.0, 1.0);
        let w = w.clamp(0.0, 1.0);
        let b = self.base();
        // màu premultiplied: nền (a) dưới một lớp trắng (w)
        let ch = |c: f32| (c * a * (1.0 - w) + 255.0 * w).round().clamp(0.0, 255.0) as u8;
        let alpha = (255.0 * (a + w - a * w)).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_premultiplied(ch(b[0]), ch(b[1]), ch(b[2]), alpha)
    }

    fn glow(&self, p: Pos2, radius: f32) -> f32 {
        self.pointer.map_or(0.0, |c| {
            let t = (1.0 - c.distance(p) / radius).max(0.0);
            t * t
        })
    }
}

/// Toàn bộ mặt kính trong `r` bo góc `rad`: nền, ánh loang, viền sáng, viền tối mảnh bên ngoài.
pub fn shape(r: Rect, rad: f32, g: &Glass) -> Shape {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let s = g.strength;
    let (sheen_top, sheen_bot, glow_a, rim_a) = if g.dark { (0.15, 0.07, 0.12, 0.55) } else { (0.34, 0.16, 0.22, 0.95) };
    let glow_r = 90.0_f32.min(r.width().max(r.height()));

    let mut shapes = Vec::with_capacity(3);
    // ---- mặt kính: lưới hàng × cột, mỗi hàng đúng bề ngang của hình bo góc ở độ cao đó
    let fr = r.shrink(0.5);
    let frad = (rad - 0.5).max(0.0);
    let mut rows = vec![];
    let mut y = fr.top();
    while y < fr.bottom() {
        rows.push(y);
        let in_corner = y < fr.top() + frad || y > fr.bottom() - frad - 1.0;
        y += if in_corner { 1.0 } else { 6.0 };
    }
    rows.push(fr.bottom());
    let cols = ((fr.width() / 12.0).ceil() as usize).max(1);
    let mut fill = Mesh::default();
    for (ri, &y) in rows.iter().enumerate() {
        let (x0, x1) = span(fr, frad, y);
        let t = (y - fr.top()) / fr.height().max(1.0);
        // ánh loang: mạnh ở mép trên, tắt ở giữa; hắt lại nhẹ ở mép dưới (như mặt kính dày)
        let top = (1.0 - t / 0.55).max(0.0).powi(2) * sheen_top;
        let bot = ((t - 0.78) / 0.22).max(0.0).powi(2) * sheen_bot;
        for ci in 0..=cols {
            let p = pos2(x0 + (x1 - x0) * ci as f32 / cols as f32, y);
            let w = (top + bot) * s + g.glow(p, glow_r) * glow_a * s;
            fill.vertices.push(Vertex { pos: p, uv: WHITE_UV, color: g.mix(w) });
        }
        if ri > 0 {
            let (a, b) = (((ri - 1) * (cols + 1)) as u32, (ri * (cols + 1)) as u32);
            for ci in 0..cols as u32 {
                fill.add_triangle(a + ci, a + ci + 1, b + ci);
                fill.add_triangle(a + ci + 1, b + ci + 1, b + ci);
            }
        }
    }
    shapes.push(Shape::mesh(fill));

    // ---- viền sáng ngay trong mép: sáng theo hướng ánh sáng (trên trái), hắt nhẹ ở dưới phải, sáng
    // thêm gần con trỏ; mờ dần vào trong
    let n_arc = ((rad * 0.8).ceil() as usize).clamp(3, 24);
    let ring = outline(r, rad, n_arc);
    let rim = |p: Pos2, n: Vec2| -> f32 {
        let key = (-n.y * 0.85 - n.x * 0.35).max(0.0);
        let back = (n.y * 0.6 + n.x * 0.25).max(0.0) * 0.5;
        ((0.18 + key + back) * rim_a + g.glow(p, glow_r) * 0.5 * rim_a) * s
    };
    let white = |a: f32| {
        let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgba_premultiplied(a, a, a, a)
    };
    // ba vòng: ngoài (trong suốt, làm mịn), lõi (sáng), trong (tắt dần)
    let insets = [0.6, 1.3, 3.0];
    let mut m = Mesh::default();
    for &(c, n) in &ring {
        let a = rim(c, n);
        for (k, d) in insets.iter().enumerate() {
            let p = c - n * *d;
            let col = if k == 1 { white(a) } else { Color32::TRANSPARENT };
            m.vertices.push(Vertex { pos: p, uv: WHITE_UV, color: col });
        }
    }
    let k = insets.len() as u32;
    let len = ring.len() as u32;
    for i in 0..len {
        let (a, b) = (i * k, ((i + 1) % len) * k);
        for j in 0..k - 1 {
            m.add_triangle(a + j, b + j, a + j + 1);
            m.add_triangle(b + j, b + j + 1, a + j + 1);
        }
    }
    shapes.push(Shape::mesh(m));

    // ---- viền tối rất mảnh bên ngoài: kính vẫn tách khỏi nền sáng
    let edge = if g.dark { Color32::from_black_alpha(110) } else { Color32::from_black_alpha(38) };
    shapes.push(Shape::Rect(egui::epaint::RectShape::stroke(r, CornerRadius::same(rad.round() as u8), Stroke::new(1.0, edge), StrokeKind::Inside)));
    Shape::Vec(shapes)
}

/// Bề ngang của hình bo góc ở độ cao `y`.
fn span(r: Rect, rad: f32, y: f32) -> (f32, f32) {
    let dy = if y < r.top() + rad {
        r.top() + rad - y
    } else if y > r.bottom() - rad {
        y - (r.bottom() - rad)
    } else {
        0.0
    };
    let dx = rad - (rad * rad - dy * dy).max(0.0).sqrt();
    (r.left() + dx, r.right() - dx)
}

/// Các điểm trên mép hình bo góc, theo chiều kim đồng hồ từ góc trên trái, kèm pháp tuyến hướng ra.
fn outline(r: Rect, rad: f32, n: usize) -> Vec<(Pos2, Vec2)> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let corners = [
        (pos2(r.left() + rad, r.top() + rad), PI),
        (pos2(r.right() - rad, r.top() + rad), 1.5 * PI),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), FRAC_PI_2),
    ];
    let mut v = Vec::with_capacity(4 * (n + 1));
    for (c, a0) in corners {
        for i in 0..=n {
            let a = a0 + FRAC_PI_2 * i as f32 / n as f32;
            let nv = vec2(a.cos(), a.sin());
            v.push((c + nv * rad, nv));
        }
    }
    v
}
