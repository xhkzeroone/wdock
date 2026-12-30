//! Bộ gõ (fcitx5, ibus…) cho ô tìm kiếm của menu Start, qua `zwp_text_input_v3` trên chính kết
//! nối Wayland của dock. Gửi chữ quanh con trỏ (surrounding text) để bộ gõ kiểu "sửa chữ tại chỗ"
//! (Unikey / Bamboo) sửa được chữ đã gõ; đổi sự kiện của bộ gõ thành `egui::Event::Ime`.
//! Phần chung với các app w11ui (cắt đoạn surrounding, nhớ ô đang focus) lấy từ
//! `w11ui::textinput`.

use wayland_client::globals::GlobalList;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3},
};
use w11ui::textinput::Surrounding;

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::shell::WaylandSurface;

use crate::{State, Ud};

#[derive(Default)]
struct Pending {
    preedit: Option<(String, i32, i32)>,
    commit: Option<String>,
    delete: Option<(u32, u32)>,
}

pub struct Ime {
    manager: ZwpTextInputManagerV3,
    ti: Option<ZwpTextInputV3>,
    /// Dock đang có focus bàn phím (bộ gõ chỉ làm việc khi đó).
    focused: bool,
    enabled: bool,
    rect: Option<[i32; 4]>,
    /// Chữ quanh con trỏ đã gửi (để đổi `delete_surrounding_text` từ byte sang ký tự).
    sent: Option<Surrounding>,
    pending: Pending,
    preediting: bool,
    /// Vừa có sự kiện từ bộ gõ: lần gửi surrounding tới là do bộ gõ đổi chữ.
    by_ime: bool,
    /// Bộ gõ vừa đổi chữ: khung tới gửi lại surrounding dù không đổi.
    resend: bool,
}

impl Ime {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<State>) -> Option<Ime> {
        let manager = globals.bind::<ZwpTextInputManagerV3, _, _>(qh, 1..=1, Ud).ok()?;
        Some(Ime { manager, ti: None, focused: false, enabled: false, rect: None, sent: None, pending: Pending::default(), preediting: false, by_ime: false, resend: false })
    }

    pub fn set_seat(&mut self, seat: &WlSeat, qh: &QueueHandle<State>) {
        if self.ti.is_none() {
            self.ti = Some(self.manager.get_text_input(seat, qh, Ud));
        }
    }

    /// Gọi sau mỗi khung hình: `ime` = ô nhập đang focus (của egui), `surrounding` = chữ của nó.
    pub fn update(&mut self, ime: Option<egui::output::IMEOutput>, surrounding: Option<Surrounding>, conn: &Connection) {
        let Some(ti) = &self.ti else { return };
        let Some(ime) = ime.filter(|_| self.focused) else {
            if self.enabled {
                ti.disable();
                ti.commit();
                self.enabled = false;
                self.rect = None;
                self.sent = None;
                let _ = conn.flush();
            }
            return;
        };
        let mut changed = false;
        if !self.enabled {
            ti.enable();
            ti.set_content_type(ContentHint::None, ContentPurpose::Normal);
            self.enabled = true;
            self.sent = None;
            changed = true;
        }
        let r = ime.cursor_rect;
        let rect = [r.min.x as i32, r.min.y as i32, r.width().max(1.0) as i32, r.height().max(1.0) as i32];
        if self.rect != Some(rect) {
            ti.set_cursor_rectangle(rect[0], rect[1], rect[2], rect[3]);
            self.rect = Some(rect);
            changed = true;
        }
        // đang soạn (preedit) thì chữ của egui có cả preedit: không gửi surrounding lúc đó
        if !self.preediting {
            // sau mỗi lần bộ gõ đổi chữ phải trả lời lại trạng thái (giao thức yêu cầu), kể cả khi
            // chữ đúng như đã đoán: không có thì bộ gõ coi surrounding là cũ và quay về kiểu
            // "chèn tạm rồi gửi Backspace giả"
            let force = std::mem::take(&mut self.resend);
            if let Some(s) = surrounding.filter(|s| force || self.sent.as_ref() != Some(s)) {
                if log_on() {
                    eprintln!("wdock-ime: send surrounding {:?} cursor={} anchor={}", s.text, s.cursor, s.anchor);
                }
                ti.set_surrounding_text(s.text.clone(), s.cursor as i32, s.anchor as i32);
                ti.set_text_change_cause(if self.by_ime { ChangeCause::InputMethod } else { ChangeCause::Other });
                self.sent = Some(s);
                changed = true;
            }
        }
        self.by_ime = false;
        if changed {
            ti.commit();
            let _ = conn.flush();
        }
    }

    /// Áp các thay đổi theo thứ tự của giao thức: bỏ preedit, xoá quanh con trỏ, chèn commit,
    /// preedit mới.
    fn apply(&mut self, out: &mut Vec<egui::Event>) {
        let from = out.len();
        self.apply_inner(out);
        if log_on() {
            eprintln!("wdock-ime:   -> {:?}  model={:?}", &out[from..], self.sent);
        }
    }

    fn apply_inner(&mut self, out: &mut Vec<egui::Event>) {
        let p = std::mem::take(&mut self.pending);
        if p.commit.is_some() || p.delete.is_some() {
            self.resend = true;
        }
        if self.preediting || p.preedit.is_none() {
            out.push(egui::Event::Ime(egui::ImeEvent::Preedit { text: String::new(), active_range_chars: None }));
        }
        // Độ dài xoá tính bằng byte của chữ quanh con trỏ: đổi sang ký tự theo bản chữ mà bộ gõ
        // đang biết. Bản đó được cập nhật ngay tại đây (xoá + chèn), không đợi khung hình sau gửi
        // lại: bộ gõ kiểu "sửa tại chỗ" (Areca, Lotus, Unikey) gửi lệnh xoá liên tục khi gõ nhanh,
        // dùng bản cũ thì "ế" (3 byte) bị coi là 3 ký tự và xoá lố.
        if let Some((before, after)) = p.delete {
            let (b, a) = match &mut self.sent {
                Some(s) => {
                    let lo = s.cursor.min(s.anchor);
                    let hi = s.cursor.max(s.anchor);
                    let mut from = lo.saturating_sub(before as usize);
                    let mut to = (hi + after as usize).min(s.text.len());
                    while !s.text.is_char_boundary(from) {
                        from -= 1;
                    }
                    while !s.text.is_char_boundary(to) {
                        to += 1;
                    }
                    let n = (s.text[from..lo].chars().count(), s.text[hi..to].chars().count());
                    s.text.replace_range(from..to, &s.text[lo..hi].to_string());
                    s.cursor = from + (s.cursor - lo);
                    s.anchor = from + (s.anchor - lo);
                    n
                }
                None => (before as usize, after as usize),
            };
            if b > 0 || a > 0 {
                out.push(egui::Event::Ime(egui::ImeEvent::DeleteSurrounding { before_chars: b, after_chars: a }));
            }
        }
        if let Some(c) = p.commit {
            if let Some(s) = &mut self.sent {
                let (lo, hi) = (s.cursor.min(s.anchor), s.cursor.max(s.anchor));
                s.text.replace_range(lo..hi, &c);
                s.cursor = lo + c.len();
                s.anchor = s.cursor;
            }
            out.push(egui::Event::Ime(egui::ImeEvent::Commit(c)));
        }
        self.preediting = p.preedit.is_some();
        if let Some((text, cb, ce)) = p.preedit {
            let to_char = |b: i32| -> Option<usize> { text.get(..usize::try_from(b).ok()?).map(|s| s.chars().count()) };
            let range = match (to_char(cb), to_char(ce)) {
                (Some(a), Some(b)) => Some(a.min(b)..a.max(b)),
                _ => None,
            };
            out.push(egui::Event::Ime(egui::ImeEvent::Preedit { text, active_range_chars: range }));
        }
        self.by_ime = true;
    }
}

/// WDOCK_IME_LOG=1: in mọi sự kiện bộ gõ / phím ra stderr (để bắt lỗi gõ).
pub fn log_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WDOCK_IME_LOG").is_some())
}

impl Dispatch2<ZwpTextInputManagerV3, State> for Ud {
    fn event(&self, _: &mut State, _: &ZwpTextInputManagerV3, _: <ZwpTextInputManagerV3 as Proxy>::Event, _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch2<ZwpTextInputV3, State> for Ud {
    fn event(&self, st: &mut State, _: &ZwpTextInputV3, ev: zwp_text_input_v3::Event, _: &Connection, _: &QueueHandle<State>) {
        use zwp_text_input_v3::Event as E;
        if log_on() {
            eprintln!("wdock-ime: {ev:?}");
        }
        let Some(ime) = st.ime.as_mut() else { return };
        match ev {
            E::Enter { surface } => ime.focused = &surface == st.layer.wl_surface(),
            E::Leave { .. } => {
                ime.focused = false;
                ime.enabled = false;
                ime.rect = None;
            }
            E::PreeditString { text, cursor_begin, cursor_end } => {
                ime.pending.preedit = text.filter(|t| !t.is_empty()).map(|t| (t, cursor_begin, cursor_end));
            }
            E::CommitString { text } => ime.pending.commit = Some(text.unwrap_or_default()),
            E::DeleteSurroundingText { before_length, after_length } => ime.pending.delete = Some((before_length, after_length)),
            E::Done { .. } => ime.apply(&mut st.events),
            _ => return,
        }
        st.dirty = true;
    }
}
