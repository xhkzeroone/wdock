//! Thùng rác của người dùng (`$XDG_DATA_HOME/Trash`, theo đặc tả FreeDesktop Trash): đếm số mục,
//! mở bằng trình quản lý file, dọn sạch.

use std::fs;
use std::path::PathBuf;
use std::process::Stdio;

/// Khoá của ô thùng rác trên dock (không trùng desktop file ID hay app_id nào).
pub const KEY: &str = "wdock:trash";

fn root() -> PathBuf {
    w11ui::xdg::data_home().join("Trash")
}

/// Số mục ở cấp đầu của thùng rác.
pub fn count() -> usize {
    fs::read_dir(root().join("files")).map_or(0, |d| d.count())
}

/// Mở thùng rác. Trình quản lý file của w11 (fexplorer) mở thẳng thư mục `Trash/files`; các trình
/// khác (Dolphin, Nautilus, Thunar…) hiểu `trash:///`, cho cả cột "xoá từ đâu" và nút khôi phục.
pub fn open() {
    let files = root().join("files");
    let _ = fs::create_dir_all(&files);
    let db = w11ui::xdg::AppDb::load();
    match db.default_for("inode/directory") {
        Some(app) if app.id.starts_with("fexplorer") => {
            if let Err(e) = crate::apps::launch_files(app, &[files], None) {
                eprintln!("wdock: không mở được thùng rác: {e}");
            }
        }
        _ => {
            let argv = ["xdg-open".to_string(), "trash:///".into()];
            match crate::apps::detached(&argv, "xdg-open").stdin(Stdio::null()).spawn() {
                Ok(c) => crate::apps::reap(c),
                Err(e) => eprintln!("wdock: xdg-open trash:///: {e}"),
            }
        }
    }
}

/// Xoá hẳn mọi thứ trong thùng rác (chạy ở luồng riêng: thùng rác lớn xoá lâu).
pub fn empty() {
    std::thread::spawn(|| {
        let r = root();
        for sub in ["files", "info", "expunged"] {
            let Ok(d) = fs::read_dir(r.join(sub)) else { continue };
            for e in d.flatten() {
                let p = e.path();
                let res = if e.file_type().is_ok_and(|t| t.is_dir()) { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
                if let Err(err) = res {
                    eprintln!("wdock: không xoá được {}: {err}", p.display());
                }
            }
        }
        let _ = fs::remove_file(r.join("directorysizes"));
    });
}
