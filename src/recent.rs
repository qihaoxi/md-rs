use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 20;

pub fn load() -> Vec<PathBuf> {
    load_from(&state_file())
}

pub fn touch(path: &Path) {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let file = state_file();
    let mut paths = load_from(&file);
    paths.retain(|existing| existing != &path);
    paths.insert(0, path);
    paths.truncate(MAX_RECENT);
    let _ = write_list(&file, &paths);
}

fn state_file() -> PathBuf {
    if let Some(dir) = std::env::var_os("MD_RS_STATE_DIR") {
        return PathBuf::from(dir).join("recent");
    }
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .or_else(dirs::cache_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("md-rs/recent")
}

fn load_from(file: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .filter(|path| seen.insert(path.clone()))
        .take(MAX_RECENT)
        .collect()
}

fn write_list(file: &Path, paths: &[PathBuf]) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = String::new();
    for path in paths {
        text.push_str(&path.to_string_lossy());
        text.push('\n');
    }
    fs::write(file, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn keeps_newest_unique_entries() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("md-rs-recent-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("recent");
        let first = dir.join("first.md");
        let second = dir.join("second.md");
        fs::write(&first, "first").unwrap();
        fs::write(&second, "second").unwrap();
        write_list(&file, &[first.clone(), second.clone(), first.clone()]).unwrap();
        let loaded = load_from(&file);
        assert_eq!(loaded, vec![first.clone(), second.clone()]);
        write_list(&file, &[second.clone(), first.clone()]).unwrap();
        assert_eq!(load_from(&file), vec![second, first]);
        let _ = fs::remove_dir_all(dir);
    }
}
