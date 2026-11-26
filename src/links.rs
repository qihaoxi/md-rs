use std::collections::HashMap;
use std::io;
use std::process::{Command, Stdio};

use crate::layout::OutlineEntry;

/// Split `target#fragment` into its path/URL and fragment parts.
pub fn split_fragment(target: &str) -> (&str, Option<&str>) {
    match target.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (target, None),
    }
}

/// Return the URI scheme if `target` starts with one.
pub fn scheme(target: &str) -> Option<&str> {
    let (scheme, _) = target.split_once(':')?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
        return None;
    }
    Some(scheme)
}

/// Decode `%XX` escapes. Invalid escapes are left untouched.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2]))
        {
            out.push(high << 4 | low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Convert a `file://` URL to a filesystem path string.
pub fn file_url_path(target: &str) -> String {
    let rest = target.strip_prefix("file://").unwrap_or(target);
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    percent_decode(rest)
}

/// GitHub-style heading slug used for `#fragment` links.
pub fn slugify(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for ch in title.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            out.extend(ch.to_lowercase());
        } else if ch.is_whitespace() {
            out.push('-');
        }
    }
    out
}

/// Find the outline entry referenced by a fragment. Duplicate headings get
/// GitHub-style `-1`, `-2`, ... suffixes.
pub fn anchor_index(outline: &[OutlineEntry], fragment: &str) -> Option<usize> {
    let needle = percent_decode(fragment.trim_start_matches('#')).to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (index, entry) in outline.iter().enumerate() {
        if let Some(id) = &entry.id
            && (id == &needle || id.to_lowercase() == needle)
        {
            return Some(index);
        }
        let base = slugify(&entry.title);
        let seen = counts.entry(base.clone()).or_insert(0);
        let slug = if *seen == 0 {
            base.clone()
        } else {
            format!("{base}-{seen}")
        };
        *seen += 1;
        if slug == needle || entry.title.to_lowercase() == needle {
            return Some(index);
        }
    }
    None
}

/// Open an HTTP(S)/mailto URL with the user's browser.
pub fn open_external(target: &str) -> io::Result<()> {
    if let Some(browser) = std::env::var("BROWSER")
        .ok()
        .filter(|browser| !browser.trim().is_empty())
    {
        let parts = shell_words::split(&browser).unwrap_or_else(|_| vec![browser.clone()]);
        if let Some((program, args)) = parts.split_first() {
            let mut command = Command::new(program);
            let mut replaced = false;
            for arg in args {
                if arg.contains("%s") {
                    command.arg(arg.replace("%s", target));
                    replaced = true;
                } else {
                    command.arg(arg);
                }
            }
            if !replaced {
                command.arg(target);
            }
            return spawn_detached(&mut command);
        }
    }
    platform_open(target)
}

/// Open a local file with the platform's default application.
pub fn open_path(path: &std::path::Path) -> io::Result<()> {
    platform_open(&path.to_string_lossy())
}

fn spawn_detached(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn platform_open(target: &str) -> io::Result<()> {
    let mut command = Command::new("open");
    command.arg(target);
    spawn_detached(&mut command)
}

#[cfg(windows)]
fn platform_open(target: &str) -> io::Result<()> {
    let mut command = Command::new("cmd");
    command.args(["/C", "start", ""]).arg(target);
    spawn_detached(&mut command)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_open(target: &str) -> io::Result<()> {
    let mut last_error = None;
    for (program, prefix) in [("xdg-open", &[][..]), ("gio", &["open"][..])] {
        let mut command = Command::new(program);
        command.args(prefix).arg(target);
        match spawn_detached(&mut command) {
            Ok(()) => return Ok(()),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| io::Error::other("no URL opener found")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(titles: &[&str]) -> Vec<OutlineEntry> {
        titles
            .iter()
            .enumerate()
            .map(|(line, title)| OutlineEntry {
                level: 1,
                title: (*title).to_string(),
                line,
                id: None,
            })
            .collect()
    }

    #[test]
    fn splits_fragments() {
        assert_eq!(split_fragment("#intro"), ("", Some("intro")));
        assert_eq!(
            split_fragment("docs/a.md#intro"),
            ("docs/a.md", Some("intro"))
        );
        assert_eq!(
            split_fragment("https://example.com/a#b"),
            ("https://example.com/a", Some("b"))
        );
        assert_eq!(split_fragment("plain.md"), ("plain.md", None));
    }

    #[test]
    fn detects_schemes() {
        assert_eq!(scheme("https://example.com"), Some("https"));
        assert_eq!(scheme("mailto:a@b.c"), Some("mailto"));
        assert_eq!(scheme("./notes:a.md"), None);
        assert_eq!(scheme("plain.md"), None);
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("hello%20world"), "hello world");
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87"), "中文");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn converts_file_urls() {
        assert_eq!(file_url_path("file:///tmp/a%20b.md"), "/tmp/a b.md");
        assert_eq!(file_url_path("file://localhost/tmp/x.md"), "/tmp/x.md");
    }

    #[test]
    fn makes_github_slugs() {
        assert_eq!(slugify("Hello, World!"), "hello-world");
        assert_eq!(slugify("中文 标题"), "中文-标题");
        assert_eq!(slugify("API_v2 - Notes"), "api_v2---notes");
    }

    #[test]
    fn explicit_heading_ids_win() {
        let entries = vec![OutlineEntry {
            level: 1,
            title: "Some Heading".to_string(),
            line: 0,
            id: Some("custom-id".to_string()),
        }];
        assert_eq!(anchor_index(&entries, "custom-id"), Some(0));
        assert_eq!(anchor_index(&entries, "CUSTOM-ID"), Some(0));
    }

    #[test]
    fn finds_anchors_and_duplicates() {
        let entries = outline(&["Intro", "API", "API", "中文 标题"]);
        assert_eq!(anchor_index(&entries, "intro"), Some(0));
        assert_eq!(anchor_index(&entries, "api"), Some(1));
        assert_eq!(anchor_index(&entries, "api-1"), Some(2));
        assert_eq!(
            anchor_index(&entries, "%E4%B8%AD%E6%96%87-%E6%A0%87%E9%A2%98"),
            Some(3)
        );
        assert_eq!(anchor_index(&entries, "missing"), None);
    }
}
