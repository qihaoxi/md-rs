use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_BOOK_DEPTH: usize = 6;
const MAX_INCLUDE_BYTES: usize = 2 * 1024 * 1024;
const MAX_INCLUDE_DEPTH: usize = 8;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Chapter {
    pub title: String,
    pub path: PathBuf,
    pub level: usize,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Book {
    pub root: PathBuf,
    pub src_dir: PathBuf,
    pub chapters: Vec<Chapter>,
}

/// Find a mdBook project by walking up from `start` looking for `book.toml`.
pub fn detect(start: &Path) -> Option<Book> {
    let start = if start.is_file() {
        start.parent().unwrap_or(start)
    } else {
        start
    };
    let mut dir = start.to_path_buf();
    for _ in 0..=MAX_BOOK_DEPTH {
        let manifest = dir.join("book.toml");
        if manifest.is_file() {
            let src_dir = read_src_dir(&manifest, &dir);
            let summary = src_dir.join("SUMMARY.md");
            if summary.is_file() {
                let chapters = parse_summary(&summary, &src_dir);
                return Some(Book {
                    root: dir,
                    src_dir,
                    chapters,
                });
            }
        }
        let parent = dir.parent()?.to_path_buf();
        if parent == dir {
            break;
        }
        dir = parent;
    }
    None
}

pub fn default_document(start: &Path) -> Option<PathBuf> {
    detect(start)?
        .chapters
        .into_iter()
        .map(|chapter| chapter.path)
        .find(|path| path.is_file())
}

impl Book {
    /// Position of `path` in SUMMARY order, comparing canonical paths.
    pub fn chapter_index(&self, path: &Path) -> Option<usize> {
        let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.chapters.iter().position(|chapter| {
            let candidate =
                fs::canonicalize(&chapter.path).unwrap_or_else(|_| chapter.path.clone());
            candidate == target
        })
    }
}

pub fn expand_includes(raw: &str, base_dir: &Path) -> String {
    let Some(book) = detect(base_dir) else {
        return raw.to_string();
    };
    let mut active = HashSet::new();
    expand_text(raw, base_dir, &book.root, &mut active, 0)
}

fn read_src_dir(manifest: &Path, root: &Path) -> PathBuf {
    let default = root.join("src");
    let Ok(text) = fs::read_to_string(manifest) else {
        return default;
    };
    let Ok(value) = text.parse::<toml::Value>() else {
        return default;
    };
    value
        .get("book")
        .and_then(|book| book.get("src"))
        .and_then(toml::Value::as_str)
        .map(|src| root.join(src))
        .unwrap_or(default)
}

fn parse_summary(summary: &Path, src_dir: &Path) -> Vec<Chapter> {
    let Ok(text) = fs::read_to_string(summary) else {
        return Vec::new();
    };
    let mut chapters = Vec::new();
    for line in text.lines() {
        let indent = line.chars().take_while(|ch| ch.is_whitespace()).count();
        let trimmed = line.trim_start();
        if !trimmed.starts_with('*') && !trimmed.starts_with('-') {
            continue;
        }
        let Some((title, target)) = markdown_link(trimmed) else {
            continue;
        };
        if target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with('#')
            || target.starts_with("mailto:")
        {
            continue;
        }
        let target = target.split('#').next().unwrap_or("").trim();
        if target.is_empty() {
            continue;
        }
        let path = src_dir.join(target);
        chapters.push(Chapter {
            title,
            path,
            level: indent / 2 + 1,
        });
    }
    chapters
}

fn markdown_link(line: &str) -> Option<(String, String)> {
    let open = line.find('[')?;
    let close = line[open + 1..].find(']')? + open + 1;
    let rest = line.get(close + 1..)?.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    let end = rest[1..].find(')')? + 1;
    let title = line[open + 1..close].trim().to_string();
    let target = rest[1..end].trim().to_string();
    (!title.is_empty() && !target.is_empty()).then_some((title, target))
}

fn expand_text(
    text: &str,
    base_dir: &Path,
    book_root: &Path,
    active: &mut HashSet<PathBuf>,
    depth: usize,
) -> String {
    if depth >= MAX_INCLUDE_DEPTH {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        let directive = trimmed.trim_end_matches(['\r', '\n']);
        if let Some(body) = directive
            .strip_prefix("{{#include")
            .or_else(|| trimmed.strip_prefix("{{#rustdoc_include"))
            .or_else(|| trimmed.strip_prefix("{{#playground"))
            .and_then(|rest| rest.strip_suffix("}}"))
        {
            let spec = body.trim();
            if let Some(included) = read_include(spec, base_dir, book_root, active, depth) {
                for included_line in included.lines() {
                    out.push_str(indent);
                    out.push_str(included_line);
                    out.push('\n');
                }
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

fn read_include(
    spec: &str,
    base_dir: &Path,
    book_root: &Path,
    active: &mut HashSet<PathBuf>,
    depth: usize,
) -> Option<String> {
    let spec = spec.trim().trim_matches('"');
    if spec.is_empty() {
        return None;
    }
    let (relative, selector) = split_include_spec(spec);
    let path = base_dir.join(relative);
    let path = fs::canonicalize(&path).ok()?;
    if !path.is_file() || !path.starts_with(book_root) {
        return None;
    }
    if !active.insert(path.clone()) {
        return None;
    }
    let result = fs::metadata(&path).ok().and_then(|metadata| {
        (metadata.len() <= MAX_INCLUDE_BYTES as u64)
            .then(|| fs::read_to_string(&path).ok())
            .flatten()
    });
    let Some(text) = result else {
        active.remove(&path);
        return None;
    };
    let selected = selector
        .as_deref()
        .and_then(|selector| select_region(&text, selector))
        .unwrap_or(text);
    let expanded = expand_text(
        &selected,
        path.parent().unwrap_or(base_dir),
        book_root,
        active,
        depth + 1,
    );
    active.remove(&path);
    Some(expanded)
}

fn split_include_spec(spec: &str) -> (&str, Option<String>) {
    let mut parts = spec.rsplitn(3, ':');
    let last = parts.next().unwrap_or("");
    let middle = parts.next();
    let first = parts.next();
    if let (Some(first), Some(middle)) = (first, middle)
        && middle.chars().all(|ch| ch.is_ascii_digit())
        && last.chars().all(|ch| ch.is_ascii_digit())
    {
        return (first, Some(format!("{middle}:{last}")));
    }
    if let Some((path, anchor)) = spec.rsplit_once(':')
        && !path.is_empty()
        && !anchor.is_empty()
        && !anchor.chars().all(|ch| ch.is_ascii_digit())
    {
        return (path, Some(anchor.to_string()));
    }
    (spec, None)
}

fn select_region(text: &str, selector: &str) -> Option<String> {
    if let Some((start, end)) = selector.split_once(':')
        && let (Ok(start), Ok(end)) = (start.parse::<usize>(), end.parse::<usize>())
    {
        let lines: Vec<&str> = text.lines().collect();
        let start = start.saturating_sub(1).min(lines.len());
        let end = end.min(lines.len()).max(start);
        return Some(lines[start..end].join("\n"));
    }
    let start_marker = format!("ANCHOR: {selector}");
    let end_marker = format!("ANCHOR END: {selector}");
    let mut out = Vec::new();
    let mut active = false;
    for line in text.lines() {
        if line.contains(&start_marker) {
            active = true;
            continue;
        }
        if active && line.contains(&end_marker) {
            break;
        }
        if active {
            out.push(line);
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_book(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("md-rs-book-{tag}-{stamp}"));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("book.toml"), "[book]\nsrc = \"src\"\n").unwrap();
        fs::write(
            root.join("src/SUMMARY.md"),
            "# Summary\n\n- [Intro](README.md)\n  - [Nested](nested/ch.md)\n- [Other](other.md)\n",
        )
        .unwrap();
        fs::write(root.join("src/README.md"), "# Intro\n").unwrap();
        fs::create_dir_all(root.join("src/nested")).unwrap();
        fs::write(root.join("src/nested/ch.md"), "# Nested\n").unwrap();
        fs::write(root.join("src/other.md"), "# Other\n").unwrap();
        root
    }

    #[test]
    fn detects_book_and_summary_order() {
        let root = temp_book("detect");
        let book = detect(&root).unwrap();
        assert_eq!(book.chapters[0].title, "Intro");
        assert!(book.chapters[0].path.ends_with("README.md"));
        assert_eq!(book.chapters[1].level, 2);
        assert_eq!(book.chapters[2].title, "Other");
        assert_eq!(default_document(&root).unwrap(), root.join("src/README.md"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn honours_custom_src_directory() {
        let root = temp_book("custom");
        fs::rename(root.join("src"), root.join("content")).unwrap();
        fs::write(root.join("book.toml"), "[book]\nsrc = \"content\"\n").unwrap();
        let book = detect(&root).unwrap();
        assert_eq!(book.src_dir, root.join("content"));
        assert_eq!(
            default_document(&root).unwrap(),
            root.join("content/README.md")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn refuses_includes_outside_the_book() {
        let root = temp_book("escape");
        let outside = root.with_extension("outside.md");
        fs::write(&outside, "secret\n").unwrap();
        fs::write(
            root.join("src/README.md"),
            format!("# Intro\n\n{{{{#include {}}}}}\n", outside.display()),
        )
        .unwrap();
        let raw = fs::read_to_string(root.join("src/README.md")).unwrap();
        let expanded = expand_includes(&raw, &root.join("src"));
        assert!(!expanded.contains("secret"));
        assert!(expanded.contains("#include"));
        let _ = fs::remove_file(outside);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn finds_chapter_index_by_canonical_path() {
        let root = temp_book("index");
        let book = detect(&root).unwrap();
        let nested = root.join("src/nested/ch.md");
        assert_eq!(book.chapter_index(&nested), Some(1));
        assert_eq!(book.chapter_index(&root.join("src/README.md")), Some(0));
        assert_eq!(book.chapter_index(&root.join("src/missing.md")), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn expands_includes_and_line_ranges() {
        let root = temp_book("include");
        fs::write(
            root.join("src/README.md"),
            "# Intro\n\n{{#include code.rs:2:3}}\n\n{{#include snippet.md:part}}\n",
        )
        .unwrap();
        fs::write(root.join("src/code.rs"), "one\ntwo\nthree\nfour\n").unwrap();
        fs::write(
            root.join("src/snippet.md"),
            "before\nANCHOR: part\nincluded\nafter\nANCHOR END: part\n",
        )
        .unwrap();
        let raw = fs::read_to_string(root.join("src/README.md")).unwrap();
        let expanded = expand_includes(&raw, &root.join("src"));
        assert!(expanded.contains("two\nthree"));
        assert!(expanded.contains("included"));
        assert!(!expanded.contains("ANCHOR:"));
        let _ = fs::remove_dir_all(root);
    }
}
