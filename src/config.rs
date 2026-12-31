//! Cấu hình của dock: `~/.config/wdock/config.json` (ghi lại khi ghim / bỏ ghim từ menu).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Desktop file ID của các app được ghim, theo thứ tự trên dock (vd. `org.kde.dolphin.desktop`).
    pub pinned: Vec<String>,
    /// App ghim ở trang đầu của menu Start, theo thứ tự. `None` = chưa ghim / bỏ ghim lần nào:
    /// dùng các app ghim trên dock.
    pub start_pinned: Option<Vec<String>>,
    /// Hiện mục Đề xuất (app mới cài, file mở gần đây) ở trang đầu của menu Start; tắt thì phần
    /// app ghim chiếm hết chỗ.
    pub recommended: bool,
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
            recommended: true,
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
