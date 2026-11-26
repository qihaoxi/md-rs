use std::fs;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

const MAX_BYTES: u64 = 10 * 1024 * 1024;

pub fn is_url(target: &str) -> bool {
    let target = target.to_ascii_lowercase();
    target.starts_with("http://") || target.starts_with("https://")
}

pub fn fetch(url: &str) -> Result<PathBuf> {
    if !is_url(url) {
        bail!("unsupported URL: {url}");
    }
    let dir = cache_dir();
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let digest = hex(&hasher.finalize());
    let path = dir.join(format!("{digest}.md"));
    let tmp = dir.join(format!(".{digest}.{}.tmp", std::process::id()));

    let max_size = MAX_BYTES.to_string();
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--max-time",
            "30",
        ])
        .arg("--max-filesize")
        .arg(&max_size)
        .args([
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "--user-agent",
            "md-rs",
            "--output",
        ])
        .arg(&tmp)
        .arg(url)
        .output()
        .context("cannot run curl; install curl to open URLs directly")?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp);
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("cannot fetch {url}: {}", stderr.trim());
    }
    let size = fs::metadata(&tmp)
        .with_context(|| format!("cannot inspect {}", tmp.display()))?
        .len();
    if size == 0 || size > MAX_BYTES {
        let _ = fs::remove_file(&tmp);
        bail!("remote document is empty or larger than 10 MiB");
    }
    fs::rename(&tmp, &path).with_context(|| format!("cannot store {}", path.display()))?;
    Ok(path)
}

/// Download a remote image into the image cache and return its local path.
pub fn fetch_image(url: &str) -> Result<PathBuf> {
    if !is_url(url) {
        bail!("unsupported image URL: {url}");
    }
    let dir = cache_dir().join("images");
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let digest = hex(&hasher.finalize());
    let extension = image_extension(url);
    let path = dir.join(format!("{digest}.{extension}"));
    if path.metadata().is_ok_and(|meta| meta.len() > 0) {
        return Ok(path);
    }
    let tmp = dir.join(format!(".{digest}.{}.tmp", std::process::id()));
    let max_size = 25_u64 * 1024 * 1024;
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--max-time",
            "30",
        ])
        .arg("--max-filesize")
        .arg(max_size.to_string())
        .args([
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "--user-agent",
            "md-rs",
            "--output",
        ])
        .arg(&tmp)
        .arg(url)
        .output()
        .context("cannot run curl; install curl to load remote images")?;
    if !output.status.success() {
        let _ = fs::remove_file(&tmp);
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("cannot fetch image {url}: {}", stderr.trim());
    }
    let size = fs::metadata(&tmp)
        .with_context(|| format!("cannot inspect {}", tmp.display()))?
        .len();
    if size == 0 || size > max_size {
        let _ = fs::remove_file(&tmp);
        bail!("remote image is empty or larger than 25 MiB");
    }
    fs::rename(&tmp, &path).with_context(|| format!("cannot store {}", path.display()))?;
    Ok(path)
}

fn image_extension(url: &str) -> &'static str {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    for (suffix, extension) in [
        (".png", "png"),
        (".jpg", "jpg"),
        (".jpeg", "jpg"),
        (".gif", "gif"),
        (".webp", "webp"),
        (".bmp", "bmp"),
        (".svg", "svg"),
        (".svgz", "svgz"),
    ] {
        if path.ends_with(suffix) {
            return extension;
        }
    }
    "img"
}

pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MD_RS_CACHE_DIR") {
        return PathBuf::from(dir).join("remote");
    }
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("md-rs")
        .join("remote")
}

/// Resolve a relative link in a remote document against its source URL.
pub fn join_url(base: &str, target: &str) -> String {
    if target.contains("://") || target.starts_with("mailto:") {
        return target.to_string();
    }
    let Some((scheme, rest)) = base.split_once("://") else {
        return target.to_string();
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let origin = format!("{scheme}://{host}");
    if target.starts_with("//") {
        return format!("{scheme}:{target}");
    }
    if target.starts_with('/') {
        return format!("{origin}{target}");
    }
    if target.starts_with('#') || target.starts_with('?') {
        let base = base.split('#').next().unwrap_or(base);
        return format!("{base}{target}");
    }
    let directory = match path.rfind('/') {
        Some(index) => &path[..=index],
        None => "",
    };
    let joined = format!("{directory}{target}");
    let normalized = normalize(&joined);
    format!("{origin}/{normalized}")
}

fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_http_urls() {
        assert!(is_url("http://example.com"));
        assert!(is_url("HTTPS://example.com/a"));
        assert!(!is_url("ftp://example.com"));
        assert!(!is_url("./README.md"));
    }

    #[test]
    fn derives_image_extensions() {
        assert_eq!(image_extension("https://x/a.png?raw=1"), "png");
        assert_eq!(image_extension("https://x/a.jpeg#frag"), "jpg");
        assert_eq!(image_extension("https://x/a"), "img");
    }

    #[test]
    fn joins_relative_urls() {
        let base = "https://example.com/docs/guide.md";
        assert_eq!(
            join_url(base, "other.md"),
            "https://example.com/docs/other.md"
        );
        assert_eq!(
            join_url(base, "../images/a.png"),
            "https://example.com/images/a.png"
        );
        assert_eq!(join_url(base, "/root.md"), "https://example.com/root.md");
        assert_eq!(
            join_url(base, "#section"),
            "https://example.com/docs/guide.md#section"
        );
        assert_eq!(
            join_url(base, "https://other.example/x"),
            "https://other.example/x"
        );
    }
}
