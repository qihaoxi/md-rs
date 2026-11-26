use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const CURRENT_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub line: usize,
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileState {
    #[serde(default)]
    pub scroll: usize,
    #[serde(default)]
    pub toc_selected: usize,
    #[serde(default)]
    pub explorer_open: Option<bool>,
    #[serde(default)]
    pub toc_open: Option<bool>,
    #[serde(default)]
    pub expanded: Vec<PathBuf>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    #[serde(default)]
    pub search: Option<SavedSearch>,
    #[serde(default)]
    pub selection: Option<SavedSelection>,
    #[serde(default)]
    pub code_scroll: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSearch {
    pub query: String,
    #[serde(default)]
    pub cursor: usize,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default)]
    pub regex: bool,
    #[serde(default)]
    pub workspace: bool,
    #[serde(default)]
    pub current: Option<SearchPosition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchPosition {
    pub line: usize,
    pub start: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSelection {
    pub anchor_line: usize,
    pub anchor_col: u16,
    pub cursor_line: usize,
    pub cursor_col: u16,
    #[serde(default)]
    pub exclusive_end: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub last_file: Option<PathBuf>,
    #[serde(default = "default_true")]
    pub explorer_open: bool,
    #[serde(default = "default_true")]
    pub toc_open: bool,
    #[serde(default)]
    pub files: HashMap<String, FileState>,
    #[serde(default)]
    pub open_files: Vec<PathBuf>,
    #[serde(default)]
    pub file_bookmarks: Vec<PathBuf>,
    /// Remote cache path -> source URL, so URLs survive tab/session switches.
    #[serde(default)]
    pub remote_aliases: HashMap<String, String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            last_file: None,
            explorer_open: true,
            toc_open: true,
            files: HashMap::new(),
            open_files: Vec::new(),
            file_bookmarks: Vec::new(),
            remote_aliases: HashMap::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

impl State {
    pub fn load() -> Self {
        Self::load_from(&state_file())
    }

    pub fn remote_alias(&self, path: &Path) -> Option<&str> {
        self.remote_aliases.get(&key(path)).map(String::as_str)
    }

    pub fn note_remote_alias(&mut self, path: &Path, url: &str) {
        self.remote_aliases.insert(key(path), url.to_string());
    }

    pub fn save(&self) {
        let _ = self.save_to(&state_file());
    }

    pub fn file_state(&self, path: &Path) -> Option<&FileState> {
        self.files.get(&key(path))
    }

    pub fn file_state_mut(&mut self, path: &Path) -> &mut FileState {
        self.files.entry(key(path)).or_default()
    }

    pub fn note_open_file(&mut self, path: &Path) {
        let path = canonical(path);
        if self.open_files.iter().any(|existing| existing == &path) {
            return;
        }
        if self.open_files.len() >= 32 {
            self.open_files.remove(0);
        }
        self.open_files.push(path);
    }

    pub fn forget_open_file(&mut self, path: &Path) {
        let path = canonical(path);
        self.open_files.retain(|existing| existing != &path);
    }

    /// Move an open tab to `to`, preserving the relative order of all others.
    pub fn move_open_file(&mut self, path: &Path, to: usize) {
        let path = canonical(path);
        let Some(from) = self.open_files.iter().position(|item| item == &path) else {
            return;
        };
        let item = self.open_files.remove(from);
        let to = to.min(self.open_files.len());
        self.open_files.insert(to, item);
    }

    fn load_from(file: &Path) -> Self {
        let Ok(text) = fs::read_to_string(file) else {
            return Self::default();
        };
        let Ok(mut value) = serde_json::from_str::<Value>(&text) else {
            return Self::default();
        };
        let version = value.get("version").and_then(Value::as_u64).unwrap_or(1) as u32;
        if version < 2 {
            migrate_v1_to_v2(&mut value);
        }
        let mut state: State = serde_json::from_value(value).unwrap_or_default();
        state.version = CURRENT_VERSION;
        state.normalize();
        state
    }

    fn normalize(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.open_files.retain(|path| seen.insert(path.clone()));
        if self.open_files.len() > 32 {
            let drop = self.open_files.len() - 32;
            self.open_files.drain(0..drop);
        }
        self.file_bookmarks.sort();
        self.file_bookmarks.dedup();
        self.remote_aliases
            .retain(|path, url| !path.is_empty() && !url.is_empty());
    }

    fn save_to(&self, file: &Path) -> std::io::Result<()> {
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = file.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        fs::write(&tmp, text)?;
        fs::rename(tmp, file)
    }
}

pub fn migrate_v1_to_v2(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    object.insert("version".to_string(), json!(2));
    object
        .entry("remote_aliases".to_string())
        .or_insert_with(|| json!({}));
}

pub fn key(path: &Path) -> String {
    canonical(path).to_string_lossy().into_owned()
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn state_file() -> PathBuf {
    if let Some(dir) = std::env::var_os("MD_RS_STATE_DIR") {
        return PathBuf::from(dir).join("state.json");
    }
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .or_else(dirs::cache_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("md-rs/state.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("md-rs-state-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trips_session_and_file_state() {
        let dir = temp_dir();
        let file = dir.join("state.json");
        let doc = dir.join("doc.md");
        fs::write(&doc, "# doc\n").unwrap();
        let mut state = State {
            last_file: Some(doc.clone()),
            ..State::default()
        };
        state.note_open_file(&doc);
        state.file_state_mut(&doc).scroll = 42;
        state.file_state_mut(&doc).bookmarks.push(Bookmark {
            line: 7,
            label: "section".to_string(),
        });
        state.file_state_mut(&doc).search = Some(SavedSearch {
            query: "needle".to_string(),
            cursor: 3,
            case_sensitive: true,
            whole_word: true,
            regex: false,
            workspace: false,
            current: Some(SearchPosition { line: 4, start: 2 }),
        });
        state.file_state_mut(&doc).selection = Some(SavedSelection {
            anchor_line: 1,
            anchor_col: 2,
            cursor_line: 3,
            cursor_col: 4,
            exclusive_end: true,
        });
        state.file_state_mut(&doc).code_scroll = 9;
        state.file_bookmarks.push(doc.clone());
        state.save_to(&file).unwrap();
        let loaded = State::load_from(&file);
        assert_eq!(loaded.last_file, Some(doc.clone()));
        assert_eq!(loaded.open_files.first(), Some(&doc));
        assert_eq!(loaded.file_state(&doc).unwrap().scroll, 42);
        assert_eq!(loaded.file_state(&doc).unwrap().bookmarks[0].line, 7);
        let saved = loaded.file_state(&doc).unwrap();
        assert_eq!(saved.search.as_ref().unwrap().query, "needle");
        assert_eq!(
            saved.search.as_ref().unwrap().current,
            Some(SearchPosition { line: 4, start: 2 })
        );
        assert_eq!(saved.selection.as_ref().unwrap().cursor_col, 4);
        assert!(saved.selection.as_ref().unwrap().exclusive_end);
        assert_eq!(saved.code_scroll, 9);
        assert_eq!(loaded.file_bookmarks, vec![doc]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn open_tabs_can_be_reordered() {
        let mut state = State::default();
        state.open_files = vec![
            PathBuf::from("/tmp/a.md"),
            PathBuf::from("/tmp/b.md"),
            PathBuf::from("/tmp/c.md"),
        ];
        state.move_open_file(Path::new("/tmp/c.md"), 0);
        assert_eq!(
            state.open_files,
            vec![
                PathBuf::from("/tmp/c.md"),
                PathBuf::from("/tmp/a.md"),
                PathBuf::from("/tmp/b.md")
            ]
        );
        state.move_open_file(Path::new("/tmp/a.md"), 99);
        assert_eq!(state.open_files.last(), Some(&PathBuf::from("/tmp/a.md")));
    }

    #[test]
    fn open_file_order_is_stable() {
        let mut state = State::default();
        state.note_open_file(Path::new("/tmp/a.md"));
        state.note_open_file(Path::new("/tmp/b.md"));
        state.note_open_file(Path::new("/tmp/a.md"));
        assert_eq!(state.open_files.len(), 2);
        assert_eq!(state.open_files[0], PathBuf::from("/tmp/a.md"));
        assert_eq!(state.open_files[1], PathBuf::from("/tmp/b.md"));
    }

    #[test]
    fn migrates_v1_state_and_preserves_file_data() {
        let dir = temp_dir();
        let file = dir.join("state.json");
        fs::write(
            &file,
            r#"{
                "version": 1,
                "last_file": "/tmp/legacy.md",
                "explorer_open": false,
                "open_files": ["/tmp/a.md", "/tmp/a.md", "/tmp/b.md"],
                "files": {
                    "/tmp/a.md": {"scroll": 12, "bookmarks": [{"line": 2, "label": "old"}]}
                }
            }"#,
        )
        .unwrap();
        let loaded = State::load_from(&file);
        assert_eq!(loaded.version, CURRENT_VERSION);
        assert!(!loaded.explorer_open);
        assert_eq!(loaded.open_files.len(), 2);
        assert_eq!(
            loaded.file_state(Path::new("/tmp/a.md")).unwrap().scroll,
            12
        );
        assert_eq!(
            loaded.file_state(Path::new("/tmp/a.md")).unwrap().bookmarks[0].label,
            "old"
        );
        assert!(loaded.remote_aliases.is_empty());
        assert_eq!(
            loaded
                .file_state(Path::new("/tmp/a.md"))
                .unwrap()
                .code_scroll,
            0
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn stores_remote_aliases_by_canonical_key() {
        let mut state = State::default();
        let path = Path::new("/tmp/remote-cache/hash.md");
        state.note_remote_alias(path, "https://example.com/doc.md");
        assert_eq!(state.remote_alias(path), Some("https://example.com/doc.md"));
    }

    #[test]
    fn defaults_sidebars_to_open() {
        let state = State::default();
        assert!(state.explorer_open);
        assert!(state.toc_open);
    }
}
