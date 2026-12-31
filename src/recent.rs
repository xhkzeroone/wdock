//! File mở gần đây (`~/.local/share/recently-used.xbel`, chuẩn freedesktop mà KDE, GTK và nhiều
//! app ghi vào), cho mục "Đề xuất" của menu Start.

use std::path::PathBuf;

pub struct RecentFile {
    pub path: PathBuf,
    pub name: String,
    /// Tên icon theo icon theme, từ cụ thể đến chung (theo MIME type).
    pub icons: Vec<String>,
    /// Lần mở / sửa gần nhất, giây Unix.
    pub when: u64,
}

/// Tối đa `n` file còn tồn tại, mới nhất trước.
pub fn load(n: usize) -> Vec<RecentFile> {
    let p = w11ui::xdg::data_home().join("recently-used.xbel");
    let Ok(text) = std::fs::read_to_string(p) else { return vec![] };
    let mut v = parse(&text);
    v.sort_by(|a, b| b.2.cmp(&a.2));
    let mut out: Vec<RecentFile> = vec![];
    for (path, mime, when) in v {
        if out.len() >= n {
            break;
        }
        if out.iter().any(|f| f.path == path) || !path.is_file() {
            continue;
        }
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mime = mime.or_else(|| w11ui::xdg::mime_from_name(&name)).unwrap_or_else(|| "application/octet-stream".into());
        out.push(RecentFile { icons: w11ui::xdg::mime_icon_names(&mime), path, name, when });
    }
    out
}

/// Các `<bookmark>` trỏ tới file trên máy: (đường dẫn, MIME type, lúc dùng gần nhất).
fn parse(text: &str) -> Vec<(PathBuf, Option<String>, u64)> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("<bookmark ") {
        rest = &rest[i + 9..]; // giữ dấu cách trước thuộc tính đầu
        let end = rest.find("</bookmark>").unwrap_or(rest.len());
        let (body, tail) = rest.split_at(end);
        rest = tail;
        let head = &body[..body.find('>').unwrap_or(body.len())];
        let Some(href) = attr(head, "href") else { continue };
        let Some(path) = href.strip_prefix("file://") else { continue };
        let path = PathBuf::from(percent_decode(path));
        let when = ["visited", "modified", "added"].iter().filter_map(|k| attr(head, k).and_then(|t| iso_time(&t))).max().unwrap_or(0);
        let mime = body.find("mime-type ").and_then(|j| attr(&body[j..], "type"));
        out.push((path, mime, when));
    }
    out
}

/// Giá trị của thuộc tính `key="…"` (đã bỏ mã XML).
fn attr(tag: &str, key: &str) -> Option<String> {
    let pat = format!(" {key}=\"");
    let i = tag.find(&pat)? + pat.len();
    let j = tag[i..].find('"')?;
    Some(unescape(&tag[i..i + j]))
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.find(';') else { break };
        let ent = &rest[1..j];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `2026-12-30T02:07:15.209000Z` → giây Unix (UTC).
fn iso_time(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // số ngày từ 1970-01-01 (thuật toán days_from_civil)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + h * 3600 + mi * 60 + se).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xbel() {
        let t = r#"<xbel><bookmark href="file:///home/a/T%C3%A0i%20li%E1%BB%87u.txt" added="2026-12-30T02:07:15Z" modified="2026-12-30T02:07:15.2Z" visited="2026-12-31T00:00:00Z">
            <info><metadata><mime:mime-type type="text/plain"/></metadata></info></bookmark>
            <bookmark href="https://x.y/?a=1&amp;b=2" added="2026-12-30T02:07:15Z"></bookmark>
            <bookmark href="file:///a&amp;b" modified="1970-01-02T00:00:00Z"></bookmark></xbel>"#;
        let v = parse(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, PathBuf::from("/home/a/Tài liệu.txt"));
        assert_eq!(v[0].1.as_deref(), Some("text/plain"));
        assert_eq!(v[0].2, iso_time("2026-12-31T00:00:00Z").unwrap());
        assert_eq!(v[1].0, PathBuf::from("/a&b"));
        assert_eq!(v[1].1, None);
        assert_eq!(v[1].2, 86400);
        assert_eq!(iso_time("2000-03-01T00:00:00Z"), Some(951868800));
    }
}
