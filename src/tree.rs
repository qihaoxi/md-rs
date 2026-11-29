use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ignore::WalkBuilder;

const MAX_DEPTH: usize = 32;
/// Budget for on-demand recursive scans (filter, quick open, cross-file
/// search). The explorer itself only reads directories that are expanded.
const MAX_SCAN_ENTRIES: usize = 20_000;
const SCAN_TIME_BUDGET: Duration = Duration::from_millis(500);
const SKIP_DIRS: [&str; 10] = [
    "target",
    "node_modules",
    "build",
    "dist",
    "vendor",
    "out",
    "venv",
    "__pycache__",
    ".git",
    ".venv",
];

#[derive(Debug, Clone, Copy)]
pub struct TreeOptions {
    pub show_hidden: bool,
    pub respect_gitignore: bool,
    pub follow_symlinks: bool,
    /// Stop the directory walk after this many entries (default 20_000).
    pub max_entries: Option<usize>,
    /// Stop the directory walk after this much time (default 500 ms).
    pub scan_budget: Option<Duration>,
}

impl Default for TreeOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            respect_gitignore: true,
            follow_symlinks: false,
            max_entries: None,
            scan_budget: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    /// `Some(steps)` for synthetic `..` / `../..` navigation rows.
    pub parent_steps: Option<usize>,
}

pub struct FileTree {
    pub root: PathBuf,
    pub entries: Vec<TreeEntry>,
    pub selected: usize,
    pub expanded: HashSet<PathBuf>,
    pub current: Option<PathBuf>,
    pub filter: String,
    pub show_hidden: bool,
    pub respect_gitignore: bool,
    pub follow_symlinks: bool,
}

impl FileTree {
    #[cfg(test)]
    pub fn new(root: PathBuf, current: Option<PathBuf>) -> Self {
        Self::new_with_options(root, current, TreeOptions::default())
    }

    pub fn new_with_options(root: PathBuf, current: Option<PathBuf>, options: TreeOptions) -> Self {
        let mut expanded = HashSet::new();
        expanded.insert(root.clone());
        if let Some(path) = &current {
            let mut dir = path.parent();
            while let Some(parent) = dir {
                if !parent.starts_with(&root) {
                    break;
                }
                expanded.insert(parent.to_path_buf());
                if parent == root {
                    break;
                }
                dir = parent.parent();
            }
        }
        let mut tree = Self {
            root,
            entries: Vec::new(),
            selected: 0,
            expanded,
            current,
            filter: String::new(),
            show_hidden: options.show_hidden,
            respect_gitignore: options.respect_gitignore,
            follow_symlinks: options.follow_symlinks,
        };
        tree.refresh();
        tree.select_current();
        tree
    }

    pub fn options(&self) -> TreeOptions {
        TreeOptions {
            show_hidden: self.show_hidden,
            respect_gitignore: self.respect_gitignore,
            follow_symlinks: self.follow_symlinks,
            ..TreeOptions::default()
        }
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.to_string();
        self.refresh();
        self.select_current();
    }

    pub fn clear_filter(&mut self) {
        if !self.filter.is_empty() {
            self.filter.clear();
            self.refresh();
            self.select_current();
        }
    }

    pub fn documents(&self) -> Vec<PathBuf> {
        scan_documents(&self.root, self.options())
    }

    pub fn root_name(&self) -> String {
        self.root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.display().to_string())
    }

    pub fn refresh(&mut self) {
        let selected_path = self
            .entries
            .get(self.selected)
            .map(|entry| entry.path.clone());
        self.entries.clear();
        if !self.filter.trim().is_empty() {
            let filter = self.filter.trim().to_lowercase();
            for path in self.documents() {
                let display = path
                    .strip_prefix(&self.root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                if display.to_lowercase().contains(&filter) {
                    self.entries.push(TreeEntry {
                        path,
                        name: display,
                        depth: 0,
                        is_dir: false,
                        expanded: false,
                        parent_steps: None,
                    });
                }
            }
        } else {
            self.add_parent_entries();
            let entries = build_entries(&self.root, &self.expanded, self.options());
            self.entries.extend(entries);
        }
        if let Some(path) = selected_path
            && let Some(index) = self.entries.iter().position(|entry| entry.path == path)
        {
            self.selected = index;
        }
        self.clamp_selection();
    }

    pub fn restore_expanded(&mut self, dirs: &[PathBuf]) {
        for dir in dirs {
            if dir.is_dir() && dir.starts_with(&self.root) {
                self.expanded.insert(dir.clone());
            }
        }
        self.refresh();
        self.select_current();
    }

    pub fn set_current(&mut self, current: Option<PathBuf>) {
        self.current = current;
        if let Some(path) = &self.current {
            let mut dir = path.parent();
            while let Some(parent) = dir {
                if !parent.starts_with(&self.root) {
                    break;
                }
                self.expanded.insert(parent.to_path_buf());
                if parent == self.root.as_path() {
                    break;
                }
                dir = parent.parent();
            }
        }
        self.refresh();
        self.select_current();
    }

    fn add_parent_entries(&mut self) {
        let mut target = self.root.clone();
        for steps in 1..=2 {
            let Some(parent) = target.parent() else {
                break;
            };
            let name = if steps == 1 {
                "..".to_string()
            } else {
                "../..".to_string()
            };
            self.entries.push(TreeEntry {
                path: parent.to_path_buf(),
                name,
                depth: 0,
                is_dir: true,
                expanded: false,
                parent_steps: Some(steps),
            });
            target = parent.to_path_buf();
        }
    }

    pub fn selected_entry(&self) -> Option<&TreeEntry> {
        self.entries.get(self.selected)
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.entries.is_empty() {
            return;
        }
        let next = (self.selected as isize + delta).clamp(0, self.entries.len() as isize - 1);
        self.selected = next as usize;
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
    }

    pub fn select_last(&mut self) {
        self.selected = self.entries.len().saturating_sub(1);
    }

    /// Enter: toggle a directory or return a file to open.
    pub fn activate_selected(&mut self) -> Option<PathBuf> {
        let entry = self.selected_entry()?.clone();
        if let Some(steps) = entry.parent_steps {
            self.go_up(steps);
            None
        } else if entry.is_dir {
            self.toggle_directory(&entry.path);
            None
        } else {
            Some(entry.path)
        }
    }

    /// l / Right: expand a directory or return a file to open.
    pub fn expand_selected(&mut self) -> Option<PathBuf> {
        let entry = self.selected_entry()?.clone();
        if let Some(steps) = entry.parent_steps {
            self.go_up(steps);
            None
        } else if entry.is_dir {
            if !self.expanded.contains(&entry.path) {
                self.expanded.insert(entry.path.clone());
                self.refresh();
                self.select_path(&entry.path);
            }
            None
        } else {
            Some(entry.path)
        }
    }

    /// h / Left: collapse a directory, or move to the parent entry.
    pub fn collapse_selected(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            return;
        };
        if let Some(steps) = entry.parent_steps {
            self.go_up(steps);
            return;
        }
        if entry.is_dir && entry.expanded {
            self.expanded.remove(&entry.path);
            self.refresh();
            self.select_path(&entry.path);
        } else {
            self.select_parent();
        }
    }

    pub fn go_up(&mut self, steps: usize) {
        let old_root = self.root.clone();
        let mut new_root = old_root.clone();
        for _ in 0..steps {
            let Some(parent) = new_root.parent() else {
                break;
            };
            new_root = parent.to_path_buf();
        }
        if new_root == self.root {
            return;
        }
        self.root = new_root;
        self.expanded.insert(self.root.clone());
        if let Some(current) = &self.current {
            let mut dir = current.parent();
            while let Some(parent) = dir {
                if !parent.starts_with(&self.root) {
                    break;
                }
                self.expanded.insert(parent.to_path_buf());
                if parent == self.root {
                    break;
                }
                dir = parent.parent();
            }
        }
        let mut chain = Vec::new();
        let mut path = old_root.as_path();
        while path != self.root && path.starts_with(&self.root) {
            chain.push(path.to_path_buf());
            let Some(parent) = path.parent() else {
                break;
            };
            path = parent;
        }
        for dir in chain {
            self.expanded.insert(dir);
        }
        self.refresh();
        self.select_path(&old_root);
    }

    fn toggle_directory(&mut self, path: &Path) {
        if self.expanded.contains(path) {
            self.expanded.remove(path);
        } else {
            self.expanded.insert(path.to_path_buf());
        }
        self.refresh();
        self.select_path(path);
    }

    fn select_current(&mut self) {
        if let Some(current) = &self.current
            && let Some(index) = self.entries.iter().position(|entry| entry.path == *current)
        {
            self.selected = index;
            return;
        }
        self.clamp_selection();
    }

    fn select_path(&mut self, path: &Path) {
        if let Some(index) = self.entries.iter().position(|entry| entry.path == path) {
            self.selected = index;
        }
        self.clamp_selection();
    }

    fn select_parent(&mut self) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let depth = entry.depth;
        if depth == 0 {
            if let Some(index) = self
                .entries
                .iter()
                .position(|candidate| candidate.parent_steps.is_some())
            {
                self.selected = index;
            }
            return;
        }
        if let Some(index) = self.entries[..self.selected]
            .iter()
            .rposition(|candidate| candidate.depth < depth)
        {
            self.selected = index;
        }
    }

    fn clamp_selection(&mut self) {
        if self.entries.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.entries.len() - 1);
        }
    }
}

/// Build the visible tree by reading only the root and expanded directories.
fn build_entries(root: &Path, expanded: &HashSet<PathBuf>, options: TreeOptions) -> Vec<TreeEntry> {
    let mut out = Vec::new();
    emit_lazy(root, 0, expanded, options, &mut out);
    out
}

fn emit_lazy(
    dir: &Path,
    depth: usize,
    expanded: &HashSet<PathBuf>,
    options: TreeOptions,
    out: &mut Vec<TreeEntry>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for (path, is_dir) in read_children(dir, options) {
        if is_dir {
            dirs.push(path);
        } else if is_document(&path) {
            files.push(path);
        }
    }
    sort_paths(&mut dirs);
    sort_paths(&mut files);
    for path in dirs {
        let is_expanded = expanded.contains(&path);
        out.push(TreeEntry {
            name: file_name(&path),
            path: path.clone(),
            depth,
            is_dir: true,
            expanded: is_expanded,
            parent_steps: None,
        });
        if is_expanded {
            emit_lazy(&path, depth + 1, expanded, options, out);
        }
    }
    for path in files {
        out.push(TreeEntry {
            name: file_name(&path),
            path,
            depth,
            is_dir: false,
            expanded: false,
            parent_steps: None,
        });
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn sort_paths(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &b.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
}

/// Read one directory level, honouring hidden/gitignore/symlink options.
fn read_children(dir: &Path, options: TreeOptions) -> Vec<(PathBuf, bool)> {
    let mut builder = WalkBuilder::new(dir);
    builder
        .hidden(!options.show_hidden)
        .git_ignore(options.respect_gitignore)
        .git_global(options.respect_gitignore)
        .git_exclude(options.respect_gitignore)
        .ignore(options.respect_gitignore)
        .parents(options.respect_gitignore)
        .require_git(false)
        .follow_links(options.follow_symlinks)
        .max_depth(Some(1))
        .filter_entry(|entry| {
            !entry
                .file_type()
                .is_some_and(|file_type| file_type.is_dir())
                || !should_skip_dir(entry.path())
        });
    let mut children = Vec::new();
    for entry in builder.build().flatten() {
        if entry.path() == dir {
            continue;
        }
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            children.push((entry.path().to_path_buf(), true));
        } else if file_type.is_file() {
            children.push((entry.path().to_path_buf(), false));
        }
    }
    children
}

fn scan_documents(root: &Path, options: TreeOptions) -> Vec<PathBuf> {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(!options.show_hidden)
        .git_ignore(options.respect_gitignore)
        .git_global(options.respect_gitignore)
        .git_exclude(options.respect_gitignore)
        .ignore(options.respect_gitignore)
        .parents(options.respect_gitignore)
        .require_git(false)
        .follow_links(options.follow_symlinks)
        .max_depth(Some(MAX_DEPTH + 1))
        .filter_entry(|entry| {
            !entry
                .file_type()
                .is_some_and(|file_type| file_type.is_dir())
                || !should_skip_dir(entry.path())
        });
    let mut docs = Vec::new();
    let started = Instant::now();
    let max_entries = options.max_entries.unwrap_or(MAX_SCAN_ENTRIES);
    let budget = options.scan_budget.unwrap_or(SCAN_TIME_BUDGET);
    for (visited, entry) in builder.build().flatten().enumerate() {
        if visited >= max_entries || (visited % 128 == 0 && started.elapsed() >= budget) {
            break;
        }
        let path = entry.path();
        if path == root {
            continue;
        }
        if entry
            .file_type()
            .is_some_and(|file_type| file_type.is_file())
            && is_document(path)
        {
            docs.push(path.to_path_buf());
        }
    }
    docs.sort();
    docs
}

/// All readable Markdown/text documents under `root`, sorted by path.
#[cfg(test)]
pub fn collect_documents(root: &Path) -> Vec<PathBuf> {
    collect_documents_with(root, TreeOptions::default())
}

pub fn collect_documents_with(root: &Path, options: TreeOptions) -> Vec<PathBuf> {
    scan_documents(root, options)
}

/// Pick a sensible document for `md-rs <dir>`.
#[cfg(test)]
pub fn default_document(root: &Path) -> Option<PathBuf> {
    default_document_with_options(root, TreeOptions::default())
}

pub fn default_document_with_options(root: &Path, options: TreeOptions) -> Option<PathBuf> {
    for name in ["README.md", "readme.md", "index.md", "README.markdown"] {
        let candidate = root.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    collect_documents_with(root, options).into_iter().next()
}

fn should_skip_dir(path: &Path) -> bool {
    path.file_name()
        .map(|name| {
            let name = name.to_string_lossy().to_lowercase();
            SKIP_DIRS.iter().any(|skip| name == *skip)
        })
        .unwrap_or(false)
}

fn is_document(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        [
            "md", "markdown", "mdown", "mkd", "txt", "json", "jsonc", "yaml", "yml", "toml", "ini",
            "cfg", "conf", "xml", "csv", "log",
        ]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_tree_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("md-rs-tree-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(root.join("other")).unwrap();
        fs::write(root.join("a.md"), "# a\n").unwrap();
        fs::write(root.join("b.txt"), "b\n").unwrap();
        fs::write(root.join("data.json"), "{}\n").unwrap();
        fs::write(root.join("config.yaml"), "a: 1\n").unwrap();
        fs::write(root.join("settings.toml"), "[package]\n").unwrap();
        fs::write(root.join("ignore.png"), "not a document").unwrap();
        fs::write(root.join(".hidden.md"), "hidden\n").unwrap();
        fs::write(root.join("sub/c.md"), "# c\n").unwrap();
        root
    }

    #[test]
    fn collects_documents_recursively() {
        let root = temp_tree_root("collect");
        let docs = collect_documents(&root);
        assert!(docs.contains(&root.join("a.md")));
        assert!(docs.contains(&root.join("b.txt")));
        assert!(docs.contains(&root.join("data.json")));
        assert!(docs.contains(&root.join("config.yaml")));
        assert!(docs.contains(&root.join("settings.toml")));
        assert!(docs.contains(&root.join("sub/c.md")));
        assert!(!docs.iter().any(|path| path.ends_with(".hidden.md")));
        assert_eq!(default_document(&root), Some(root.join("a.md")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn document_scan_respects_entry_budget() {
        let root = temp_tree_root("budget");
        let options = TreeOptions {
            max_entries: Some(3),
            ..TreeOptions::default()
        };
        let docs = scan_documents(&root, options);
        assert!(!docs.is_empty());
        assert!(docs.len() <= 2, "visited budget was exceeded: {docs:?}");
        let exhausted = TreeOptions {
            scan_budget: Some(Duration::ZERO),
            ..TreeOptions::default()
        };
        assert!(scan_documents(&root, exhausted).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reveals_current_file_and_filters_entries() {
        let root = temp_tree_root("reveal");
        let current = root.join("sub/c.md");
        let tree = FileTree::new(root.clone(), Some(current.clone()));
        let selected = tree.selected_entry().expect("selection");
        assert_eq!(selected.path, current);
        assert!(tree.entries.iter().any(|entry| entry.name == "a.md"));
        assert!(tree.entries.iter().any(|entry| entry.name == "b.txt"));
        assert!(tree.entries.iter().any(|entry| entry.name == "data.json"));
        assert!(!tree.entries.iter().any(|entry| entry.name == "ignore.png"));
        assert!(!tree.entries.iter().any(|entry| entry.name == ".hidden.md"));
        // Directories are shown even when they contain no documents, but
        // their contents are only read after expanding them.
        assert!(tree.entries.iter().any(|entry| entry.name == "other"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn filters_documents_flat() {
        let root = temp_tree_root("filter");
        let mut tree = FileTree::new(root.clone(), None);
        tree.set_filter("c.md");
        assert_eq!(tree.entries.len(), 1);
        assert_eq!(tree.entries[0].path, root.join("sub/c.md"));
        assert_eq!(tree.entries[0].name, "sub/c.md");
        tree.set_filter("");
        assert!(tree.entries.iter().any(|entry| entry.name == "sub"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hidden_toggle_and_refresh() {
        let root = temp_tree_root("hidden");
        let mut tree = FileTree::new(root.clone(), None);
        assert!(!tree.entries.iter().any(|entry| entry.name == ".hidden.md"));
        tree.show_hidden = true;
        tree.refresh();
        assert!(tree.entries.iter().any(|entry| entry.name == ".hidden.md"));
        fs::write(root.join("new.md"), "# new\n").unwrap();
        tree.refresh();
        assert!(tree.entries.iter().any(|entry| entry.name == "new.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gitignore_can_be_toggled() {
        let root = temp_tree_root("gitignore");
        fs::write(root.join(".gitignore"), "ignored.md\n").unwrap();
        fs::write(root.join("ignored.md"), "# ignored\n").unwrap();
        let mut tree = FileTree::new(root.clone(), None);
        assert!(!tree.entries.iter().any(|entry| entry.name == "ignored.md"));
        tree.respect_gitignore = false;
        tree.refresh();
        assert!(tree.entries.iter().any(|entry| entry.name == "ignored.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_follow_toggle() {
        let root = temp_tree_root("symlink");
        std::os::unix::fs::symlink(root.join("a.md"), root.join("link.md")).unwrap();
        let mut tree = FileTree::new(root.clone(), None);
        assert!(!tree.entries.iter().any(|entry| entry.name == "link.md"));
        tree.follow_symlinks = true;
        tree.refresh();
        assert!(tree.entries.iter().any(|entry| entry.name == "link.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_reads_visible_directory_levels() {
        let root = temp_tree_root("lazy");
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::write(root.join("sub/deep/d.md"), "# d\n").unwrap();
        let mut tree = FileTree::new(root.clone(), None);
        assert!(
            tree.entries
                .iter()
                .any(|entry| entry.name == "sub" && !entry.expanded)
        );
        assert!(!tree.entries.iter().any(|entry| entry.name == "c.md"));
        let index = tree
            .entries
            .iter()
            .position(|entry| entry.name == "sub")
            .unwrap();
        tree.selected = index;
        tree.activate_selected();
        assert!(tree.entries.iter().any(|entry| entry.name == "c.md"));
        assert!(tree.entries.iter().any(|entry| entry.name == "deep"));
        assert!(!tree.entries.iter().any(|entry| entry.name == "d.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn toggles_directories() {
        let root = temp_tree_root("toggle");
        let mut tree = FileTree::new(root.clone(), None);
        let sub_index = tree
            .entries
            .iter()
            .position(|entry| entry.name == "sub")
            .unwrap();
        tree.selected = sub_index;
        assert!(!tree.selected_entry().is_some_and(|entry| entry.expanded));
        tree.activate_selected();
        assert!(tree.entries.iter().any(|entry| entry.name == "c.md"));
        tree.activate_selected();
        assert!(!tree.entries.iter().any(|entry| entry.name == "c.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parent_rows_rebase_the_tree() {
        let root = temp_tree_root("parent");
        let nested = root.join("sub");
        let mut tree = FileTree::new(nested.clone(), Some(nested.join("c.md")));
        let first = tree.entries.first().expect("parent row");
        assert_eq!(first.name, "..");
        assert_eq!(first.parent_steps, Some(1));
        tree.selected = 0;
        tree.activate_selected();
        assert_eq!(tree.root, nested.parent().unwrap());
        assert_eq!(
            tree.selected_entry().map(|entry| entry.path.as_path()),
            Some(nested.as_path())
        );
        assert!(tree.entries.iter().any(|entry| entry.name == "c.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sorts_directories_before_files() {
        let root = temp_tree_root("sort");
        let tree = FileTree::new(root.clone(), None);
        let first_file = tree.entries.iter().position(|entry| !entry.is_dir).unwrap();
        assert!(tree.entries[..first_file].iter().all(|entry| entry.is_dir));
        let _ = fs::remove_dir_all(&root);
    }
}
