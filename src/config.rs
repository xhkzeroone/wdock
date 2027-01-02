//! Cấu hình của dock: `~/.config/wdock/config.json` (ghi lại khi ghim / bỏ ghim từ menu).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
pub use w11ui::tile::Size;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Desktop file ID của các app được ghim, theo thứ tự trên dock (vd. `org.kde.dolphin.desktop`).
    pub pinned: Vec<String>,
    /// App ghim ở trang đầu của menu Start, theo thứ tự. `None` = chưa ghim / bỏ ghim lần nào:
    /// dùng các app ghim trên dock.
    pub start_pinned: Option<Vec<String>>,
    /// Kiểu Start: menu Windows 11 hay Start screen toàn màn hình (Windows 8.1, tile Fluent).
    pub start_style: StartStyle,
    /// Tile của Start screen, theo nhóm. `None` = chưa sửa lần nào: một nhóm, các app ghim ở
    /// menu Start thành tile medium.
    pub tile_groups: Option<Vec<TileGroup>>,
    /// Nền của Start screen: màu (lớp phủ trong mờ), hình nền desktop, hay một ảnh tự chọn.
    pub start_background: StartBg,
    /// Ảnh nền của Start screen khi `start_background` là `Picture` (đường dẫn tuyệt đối).
    pub start_picture: String,
    /// Start screen: hoạt ảnh của tile khi mở app (và khi Start screen mở, với Turnstile).
    pub tile_anim: TileAnim,
    /// Hiện mục Đề xuất (app mới cài, file mở gần đây) ở trang đầu của menu Start; tắt thì phần
    /// app ghim chiếm hết chỗ.
    pub recommended: bool,
    /// App mới cài tự ghim vào Start (menu Start: cuối lưới ghim; Start screen: tile medium).
    pub pin_new_apps: bool,
    /// Cỡ icon (điểm logic, chưa nhân scale của màn hình).
    pub icon_size: f32,
    /// Phóng to icon dưới con trỏ: 1.0 = tắt, 1.5 = to gấp rưỡi.
    pub magnify: f32,
    /// Khoảng cách từ cạnh dưới màn hình tới dock.
    pub margin: f32,
    /// Chừa chỗ cho dock: cửa sổ phóng to không đè lên nó. Bị bỏ qua khi `autohide`.
    pub reserve_space: bool,
    /// Ẩn dock khi con trỏ rời đi; chạm cạnh dưới màn hình để hiện lại.
    pub autohide: bool,
    /// Hiện cả các app đang chạy mà không được ghim.
    pub show_running: bool,
    /// Thùng rác ở cuối dock (sau một vạch ngăn, như macOS).
    pub show_trash: bool,
    /// `None` = theo KDE (kdeglobals) nếu đọc được, không thì tối.
    pub dark: Option<bool>,
    /// Bán kính bo góc của thanh (điểm).
    pub radius: f32,
    /// Độ đục của nền thanh: 1.0 = đặc, 0.2 = gần trong suốt.
    pub opacity: f32,
    /// Làm mờ những gì nằm sau dock (nếu compositor hỗ trợ ext-background-effect).
    pub blur: bool,
    /// Kiểu nền của dock và các khung nổi.
    pub style: Style,
    /// Rê lên app đang chạy thì hiện ảnh các cửa sổ của nó.
    pub previews: bool,
    /// Icon đang được trỏ có phóng to không (Grow / Both: có). Nền tô theo khung icon thì luôn có;
    /// Highlight / None giữ lại để đọc được cấu hình cũ.
    pub hover: Hover,
    /// Khoảng trống giữa cửa sổ phóng to và dock (khi chừa chỗ), điểm.
    pub window_gap: f32,
    /// Vạch ngăn giữa nút Start và các app.
    pub start_divider: bool,
    /// Màn hình hiện dock: "" = để compositor chọn, "all" = mọi màn hình, hoặc tên cổng (vd. "DP-1").
    pub output: String,
    /// Các màn hình đang có (tên cổng, mô tả), cho bảng cài đặt; không lưu.
    #[serde(skip)]
    pub screens: Vec<(String, String)>,
}

/// Kiểu nền.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Nền mờ đục kiểu Windows 11.
    Acrylic,
    /// Kính lỏng: trong hơn, ánh sáng ở mép, viền sáng, vầng sáng theo con trỏ.
    Glass,
}

/// Kiểu Start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartStyle {
    /// Menu Start kiểu Windows 11 (khung nổi trên nút Start).
    #[default]
    Win11,
    /// Start screen toàn màn hình kiểu Windows 8.1, tile kiểu Fluent.
    Metro,
}

/// Hoạt ảnh của tile trên Start screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TileAnim {
    /// Không có: mở app thì Start screen tắt ngay.
    #[default]
    Off,
    /// Tile được mở phóng lên phủ màn hình rồi mờ đi (Windows 8).
    Zoom,
    /// Các tile lật ra quanh mép trái màn hình như cửa xoay, lần lượt, tile được mở đi sau cùng;
    /// mở Start screen thì lật vào (Windows Phone).
    Turnstile,
}

/// Nền của Start screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartBg {
    /// Lớp phủ màu gần đặc (trong hơn khi bật làm mờ).
    #[default]
    Color,
    /// Hình nền desktop đang dùng (Plasma, GNOME).
    Wallpaper,
    /// Ảnh trong `start_picture`.
    Picture,
}

/// Một nhóm tile trên Start screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TileGroup {
    /// Tên nhóm; rỗng = không tên.
    pub name: String,
    pub tiles: Vec<TileCfg>,
}

/// Một tile: app nào, cỡ nào.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileCfg {
    /// Desktop file ID.
    pub id: String,
    pub size: Size,
    /// Hiện nội dung live (nếu app có); tắt thì chỉ icon và tên.
    #[serde(default = "yes")]
    pub live: bool,
}

fn yes() -> bool {
    true
}

/// Thả tile đang kéo vào đâu.
#[derive(Clone, Debug, PartialEq)]
pub enum TileDrop {
    /// Trước tile này (vào nhóm của nó).
    Before(String),
    /// Cuối nhóm thứ i.
    End(usize),
    /// Nhóm mới ở cuối.
    NewGroup,
}

/// Hiệu ứng khi con trỏ ở trên một icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hover {
    /// Icon to lên (kiểu macOS).
    Grow,
    /// Tô nền ô (kiểu taskbar Windows 11).
    Highlight,
    Both,
    None,
}

impl Hover {
    pub fn grows(self) -> bool {
        matches!(self, Hover::Grow | Hover::Both)
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            pinned: vec![],
            start_pinned: None,
            start_style: StartStyle::Win11,
            tile_groups: None,
            start_background: StartBg::Color,
            start_picture: String::new(),
            tile_anim: TileAnim::Off,
            recommended: true,
            pin_new_apps: false,
            icon_size: 40.0,
            magnify: 1.6,
            margin: 3.0,
            reserve_space: true,
            autohide: false,
            show_running: true,
            show_trash: true,
            dark: None,
            radius: 20.0,
            opacity: 0.6,
            blur: false,
            style: Style::Acrylic,
            previews: true,
            hover: Hover::Both,
            start_divider: false,
            window_gap: 3.0,
            output: "all".to_string(),
            screens: vec![],
        }
    }
}

pub fn path() -> PathBuf {
    w11ui::xdg::config_home().join("wdock/config.json")
}

impl Config {
    /// Đọc cấu hình; chưa có thì tạo cấu hình mặc định với các app ghim sẵn có cài.
    pub fn load(installed: impl Fn(&str) -> bool) -> Config {
        if let Ok(t) = fs::read_to_string(path()) {
            match serde_json::from_str::<Config>(&t) {
                Ok(mut c) => {
                    c.clamp();
                    return c;
                }
                Err(e) => eprintln!("wdock: {}: {e}; dùng cấu hình mặc định", path().display()),
            }
        }
        let mut c = Config::default();
        // ghim sẵn trong lần chạy đầu (chỉ app có cài, theo thứ tự này); mỗi nhóm lấy app đầu tiên
        // có cài, các app sau trong nhóm là thay thế khi không có app đầu
        let groups: &[&[&str]] = &[
            &["fexplorer.desktop", "org.kde.dolphin.desktop"],
            &["wterminal.desktop", "org.kde.konsole.desktop"],
            &["w11notepad.desktop", "org.kde.kate.desktop"],
            &["systemsettings.desktop"],
            &["wgit.desktop"],
            &["teams-linux.desktop"],
            &["com.anthropic.Claude.desktop"],
            &["microsoft-edge.desktop", "firefox.desktop", "chromium.desktop", "google-chrome.desktop"],
            &["wphotos.desktop"],
            &["wmarkdown.desktop"],
        ];
        for g in groups {
            if let Some(id) = g.iter().find(|id| installed(id)) {
                c.pinned.push(id.to_string());
            }
        }
        c.save();
        c
    }

    /// App ghim trong menu Start.
    pub fn start_pins(&self) -> &[String] {
        self.start_pinned.as_deref().unwrap_or(&self.pinned)
    }

    /// Danh sách ghim của menu Start để sửa (lần đầu: chép từ dock).
    pub fn start_pins_mut(&mut self) -> &mut Vec<String> {
        self.start_pinned.get_or_insert_with(|| self.pinned.clone())
    }

    /// App ghim ở Start theo kiểu Start đang dùng (tile hoặc lưới của menu).
    pub fn start_ids(&self) -> Vec<String> {
        match self.start_style {
            StartStyle::Win11 => self.start_pins().to_vec(),
            StartStyle::Metro => self.tiles().iter().flat_map(|g| g.tiles.iter().map(|t| t.id.clone())).collect(),
        }
    }

    /// Ghim / bỏ ghim ở Start theo kiểu Start đang dùng.
    pub fn pin_start(&mut self, id: &str) {
        match self.start_style {
            StartStyle::Win11 => {
                let v = self.start_pins_mut();
                if !v.iter().any(|p| p == id) {
                    v.push(id.to_string());
                }
            }
            StartStyle::Metro => self.pin_tile(id),
        }
    }

    pub fn unpin_start(&mut self, id: &str) {
        match self.start_style {
            StartStyle::Win11 => self.start_pins_mut().retain(|p| p != id),
            StartStyle::Metro => self.unpin_tile(id),
        }
    }

    /// Các nhóm tile (lần đầu: app ghim ở menu Start, một nhóm, tile medium).
    pub fn tiles(&self) -> std::borrow::Cow<'_, [TileGroup]> {
        match &self.tile_groups {
            Some(g) => std::borrow::Cow::Borrowed(g),
            None => std::borrow::Cow::Owned(self.default_tiles()),
        }
    }

    fn default_tiles(&self) -> Vec<TileGroup> {
        let tiles: Vec<TileCfg> = self.start_pins().iter().map(|id| TileCfg { id: id.clone(), size: Size::Medium, live: true }).collect();
        if tiles.is_empty() { vec![] } else { vec![TileGroup { name: String::new(), tiles }] }
    }

    pub fn tiles_mut(&mut self) -> &mut Vec<TileGroup> {
        if self.tile_groups.is_none() {
            self.tile_groups = Some(self.default_tiles());
        }
        self.tile_groups.as_mut().unwrap()
    }

    /// Ghim app thành tile medium ở cuối nhóm cuối.
    pub fn pin_tile(&mut self, id: &str) {
        let g = self.tiles_mut();
        if g.iter().any(|g| g.tiles.iter().any(|t| t.id == id)) {
            return;
        }
        if g.is_empty() {
            g.push(TileGroup::default());
        }
        g.last_mut().unwrap().tiles.push(TileCfg { id: id.to_string(), size: Size::Medium, live: true });
    }

    pub fn unpin_tile(&mut self, id: &str) {
        let g = self.tiles_mut();
        for gr in g.iter_mut() {
            gr.tiles.retain(|t| t.id != id);
        }
        g.retain(|gr| !gr.tiles.is_empty());
    }

    pub fn tile_mut(&mut self, id: &str) -> Option<&mut TileCfg> {
        self.tiles_mut().iter_mut().flat_map(|g| g.tiles.iter_mut()).find(|t| t.id == id)
    }

    /// Chuyển tile `id` tới `to`; nhóm thành rỗng thì bị bỏ.
    pub fn move_tile(&mut self, id: &str, to: TileDrop) {
        if matches!(&to, TileDrop::Before(b) if b == id) {
            return;
        }
        let g = self.tiles_mut();
        let Some((gi, ti)) = g.iter().enumerate().find_map(|(gi, gr)| gr.tiles.iter().position(|t| t.id == id).map(|ti| (gi, ti))) else { return };
        // chỗ đích tính trước khi bỏ nhóm rỗng (chỉ số nhóm còn đúng)
        let tile = g[gi].tiles.remove(ti);
        match to {
            TileDrop::Before(b) => match g.iter().enumerate().find_map(|(gi, gr)| gr.tiles.iter().position(|t| t.id == b).map(|ti| (gi, ti))) {
                Some((bg, bt)) => g[bg].tiles.insert(bt, tile),
                None => g[gi].tiles.insert(ti, tile),
            },
            TileDrop::End(i) if i < g.len() => g[i].tiles.push(tile),
            TileDrop::End(_) | TileDrop::NewGroup => g.push(TileGroup { name: String::new(), tiles: vec![tile] }),
        }
        g.retain(|gr| !gr.tiles.is_empty());
    }

    pub fn rename_group(&mut self, i: usize, name: &str) {
        if let Some(g) = self.tiles_mut().get_mut(i) {
            g.name = name.trim().to_string();
        }
    }

    pub fn clamp(&mut self) {
        self.icon_size = self.icon_size.clamp(20.0, 64.0);
        self.radius = self.radius.clamp(0.0, 32.0);
        self.opacity = self.opacity.clamp(0.2, 1.0);
        self.window_gap = self.window_gap.clamp(0.0, 48.0);
        self.magnify = self.magnify.clamp(1.0, 2.5);
        self.margin = self.margin.clamp(0.0, 64.0);
    }

    pub fn save(&self) {
        let p = path();
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        let tmp = p.with_extension("json.tmp");
        match serde_json::to_string_pretty(self) {
            Ok(t) => {
                if fs::write(&tmp, t).and_then(|_| fs::rename(&tmp, &p)).is_err() {
                    eprintln!("wdock: không ghi được {}", p.display());
                }
            }
            Err(e) => eprintln!("wdock: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(c: &Config) -> Vec<Vec<&str>> {
        c.tile_groups.as_ref().unwrap().iter().map(|g| g.tiles.iter().map(|t| t.id.as_str()).collect()).collect()
    }

    #[test]
    fn tiles_start_from_start_pins_and_move() {
        let mut c = Config { pinned: vec!["a".into(), "b".into()], start_pinned: Some(vec!["a".into(), "b".into(), "c".into()]), ..Default::default() };
        assert_eq!(c.tiles().len(), 1);
        assert!(c.tile_groups.is_none(), "đọc không ghi");
        c.start_style = StartStyle::Metro;
        assert_eq!(c.start_ids(), ["a", "b", "c"]);
        c.pin_start("d");
        c.pin_start("d");
        assert_eq!(ids(&c), [["a", "b", "c", "d"]]);
        c.move_tile("a", TileDrop::NewGroup);
        assert_eq!(ids(&c), vec![vec!["b", "c", "d"], vec!["a"]]);
        c.move_tile("d", TileDrop::Before("a".into()));
        assert_eq!(ids(&c), vec![vec!["b", "c"], vec!["d", "a"]]);
        c.move_tile("b", TileDrop::End(1));
        assert_eq!(ids(&c), vec![vec!["c"], vec!["d", "a", "b"]]);
        // nhóm 0 rỗng thì bị bỏ
        c.move_tile("c", TileDrop::End(1));
        assert_eq!(ids(&c), vec![vec!["d", "a", "b", "c"]]);
        c.move_tile("a", TileDrop::Before("a".into()));
        c.unpin_start("d");
        assert_eq!(ids(&c), vec![vec!["a", "b", "c"]]);
        c.tile_mut("b").unwrap().size = Size::Wide;
        c.rename_group(0, "  Work ");
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.tile_groups, c.tile_groups);
        assert_eq!(back.tile_groups.unwrap()[0].name, "Work");
        // menu Win11 vẫn dùng danh sách riêng của nó
        c.start_style = StartStyle::Win11;
        assert_eq!(c.start_ids(), ["a", "b", "c"]);
    }
}
