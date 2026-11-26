use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};

pub const DEFAULT_MAX_MB: u64 = 512;
pub const DEFAULT_MAX_AGE_DAYS: u64 = 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub files: u64,
    pub bytes: u64,
    pub removed_files: u64,
    pub removed_bytes: u64,
}

impl CacheStats {
    pub fn human_bytes(bytes: u64) -> String {
        const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
        let mut value = bytes as f64;
        let mut unit = 0;
        while value >= 1024.0 && unit + 1 < UNITS.len() {
            value /= 1024.0;
            unit += 1;
        }
        if unit == 0 {
            format!("{bytes} {}", UNITS[unit])
        } else {
            format!("{value:.1} {}", UNITS[unit])
        }
    }
}

/// Cache root used by diagram and remote document caches.
pub fn root() -> PathBuf {
    if let Some(dir) = std::env::var_os("MD_RS_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("md-rs")
}

pub fn max_bytes() -> u64 {
    std::env::var("MD_RS_CACHE_MAX_MB")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MAX_MB)
        .saturating_mul(1024 * 1024)
}

pub fn max_age() -> Duration {
    let days = std::env::var("MD_RS_CACHE_MAX_AGE_DAYS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MAX_AGE_DAYS);
    Duration::from_secs(days.saturating_mul(24 * 60 * 60))
}

pub fn enforce_limits() -> Result<CacheStats> {
    enforce_limits_with(max_bytes(), max_age())
}

pub fn enforce_limits_with(max_bytes: u64, max_age: Duration) -> Result<CacheStats> {
    prune(root(), max_bytes, max_age, SystemTime::now())
}

pub fn enforce_limits_best_effort() {
    if std::env::var_os("MD_RS_NO_CACHE_PRUNE").is_some() {
        return;
    }
    let _ = enforce_limits();
}

pub fn stats() -> CacheStats {
    stats_root(&root())
}

pub fn stats_root(root: &Path) -> CacheStats {
    let mut stats = CacheStats::default();
    for path in collect_cache_files(root) {
        if let Ok(meta) = fs::metadata(&path) {
            stats.files += 1;
            stats.bytes = stats.bytes.saturating_add(meta.len());
        }
    }
    stats
}

pub fn prune(
    root: PathBuf,
    max_bytes: u64,
    max_age: Duration,
    now: SystemTime,
) -> Result<CacheStats> {
    prune_root(&root, max_bytes, max_age, now)
}

pub fn prune_root(
    root: &Path,
    max_bytes: u64,
    max_age: Duration,
    now: SystemTime,
) -> Result<CacheStats> {
    let mut files: Vec<(PathBuf, u64, SystemTime)> = collect_cache_files(root)
        .into_iter()
        .filter_map(|path| {
            let meta = fs::metadata(&path).ok()?;
            let modified = meta.modified().unwrap_or(now);
            Some((path, meta.len(), modified))
        })
        .collect();
    let mut stats = CacheStats {
        files: files.len() as u64,
        bytes: files.iter().map(|(_, size, _)| *size).sum(),
        ..CacheStats::default()
    };

    let mut keep = Vec::with_capacity(files.len());
    for entry in files.drain(..) {
        if now.duration_since(entry.2).unwrap_or_default() > max_age {
            remove_entry(&entry.0, entry.1, &mut stats)?;
        } else {
            keep.push(entry);
        }
    }
    keep.sort_by_key(|(_, _, modified)| *modified);
    let mut total: u64 = keep.iter().map(|(_, size, _)| *size).sum();
    for entry in keep {
        if total <= max_bytes {
            break;
        }
        remove_entry(&entry.0, entry.1, &mut stats)?;
        total = total.saturating_sub(entry.1);
    }
    stats.files = stats.files.saturating_sub(stats.removed_files);
    stats.bytes = stats.bytes.saturating_sub(stats.removed_bytes);
    Ok(stats)
}

fn remove_entry(path: &Path, size: u64, stats: &mut CacheStats) -> Result<()> {
    fs::remove_file(path).with_context(|| format!("cannot remove cached {}", path.display()))?;
    stats.removed_files += 1;
    stats.removed_bytes = stats.removed_bytes.saturating_add(size);
    Ok(())
}

fn collect_cache_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.join("diagrams"), root.join("remote")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() {
                out.push(path);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("md-rs-cache-{tag}-{stamp}"));
        fs::create_dir_all(root.join("diagrams")).unwrap();
        fs::create_dir_all(root.join("remote")).unwrap();
        root
    }

    #[test]
    fn prunes_old_files_and_size_limit() {
        let root = temp_root("prune");
        let old = root.join("diagrams/old.png");
        let new = root.join("remote/new.md");
        fs::write(&old, vec![0u8; 10]).unwrap();
        fs::write(&new, vec![0u8; 10]).unwrap();
        let now = SystemTime::now();
        let old_time = now - Duration::from_secs(40 * 24 * 60 * 60);
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(old_time))
            .unwrap();
        let stats = prune_root(&root, 15, Duration::from_secs(30 * 24 * 60 * 60), now).unwrap();
        assert!(!old.exists());
        assert!(new.exists());
        assert_eq!(stats.removed_files, 1);
        let stats = prune_root(&root, 0, Duration::from_secs(30 * 24 * 60 * 60), now).unwrap();
        assert!(!new.exists());
        assert_eq!(stats.files, 0);
        let _ = fs::remove_dir_all(root);
    }
}
