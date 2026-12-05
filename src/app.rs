use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use image::DynamicImage;
use ratatui::layout::Rect;
use ratatui_image::picker::{Picker, ProtocolType};
use regex::RegexBuilder;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::clipboard;
use crate::diagrams::{self, TextState};
use crate::doc::{DiagramKind, Document, SourceStyle};
use crate::highlight::Highlighter;
use crate::images::{self, Slot};
use crate::keymap::{Command, Keymap};
use crate::layout::{self, CodeBlockEntry, Layout, LayoutConfig, RenderMode};
use crate::links;
use crate::markdown::parse_document;
use crate::mdbook;
use crate::recent;
use crate::remote;
use crate::state::{self, Bookmark};
use crate::theme::Theme;
use crate::tree::{self, FileTree};
use crate::ui;

enum Job {
    Image {
        generation: u64,
        id: usize,
        path: PathBuf,
    },
    Diagram {
        generation: u64,
        id: usize,
        kind: DiagramKind,
        source: String,
    },
    DiagramText {
        generation: u64,
        id: usize,
        kind: DiagramKind,
        source: String,
    },
}

enum Outcome {
    Image(DynamicImage),
    Animation(Vec<(DynamicImage, Duration)>),
    Text(String),
}

#[derive(Clone, Copy)]
enum ResultKind {
    Image,
    Text,
}

pub struct JobResult {
    generation: u64,
    id: usize,
    kind: ResultKind,
    /// Diagram source for text jobs, so a failed text render can be retried
    /// as an image.
    diagram: Option<(DiagramKind, String)>,
    outcome: std::result::Result<Outcome, String>,
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Default)]
pub struct SearchState {
    pub query: String,
    /// Byte offset into `query`, always on a char boundary.
    pub cursor: usize,
    pub matches: Vec<SearchMatch>,
    pub current: Option<usize>,
    pub prompt: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub workspace: bool,
    pub error: Option<String>,
}

impl SearchState {
    pub fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn prompt_display(&self) -> String {
        let mut text = String::with_capacity(self.query.len() + 3);
        text.push_str(&self.query[..self.cursor]);
        text.push('▌');
        text.push_str(&self.query[self.cursor..]);
        text
    }

    pub fn flags(&self) -> String {
        let mut flags = String::new();
        if self.case_sensitive {
            flags.push_str("[Aa]");
        }
        if self.whole_word {
            flags.push_str("[W]");
        }
        if self.regex {
            flags.push_str("[.*]");
        }
        if self.workspace {
            flags.push_str("[ws]");
        }
        if flags.is_empty() {
            String::new()
        } else {
            format!(" {flags}")
        }
    }

    pub fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor = self.query[..self.cursor]
                .char_indices()
                .next_back()
                .map(|(index, _)| index)
                .unwrap_or(0);
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor < self.query.len() {
            self.cursor += self.query[self.cursor..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
        }
    }

    pub fn insert(&mut self, ch: char) {
        self.query.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    pub fn insert_str(&mut self, text: &str) {
        self.query.insert_str(self.cursor, text);
        self.cursor += text.len();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let previous = self.query[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.query.replace_range(previous..self.cursor, "");
        self.cursor = previous;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.query.len() {
            return;
        }
        let next = self.cursor
            + self.query[self.cursor..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
        self.query.replace_range(self.cursor..next, "");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    File,
    Workspace,
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub path: Option<PathBuf>,
    pub display: String,
    pub line: usize,
    pub preview: String,
    pub match_index: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct SearchResults {
    pub items: Vec<SearchResult>,
    pub selected: usize,
    pub scope: SearchScope,
    pub query: String,
    pub truncated: bool,
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct LinkItem {
    pub target: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct LinkPicker {
    pub items: Vec<LinkItem>,
    pub selected: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidthSide {
    ContentLeft,
    ContentRight,
    Explorer,
    Toc,
}

#[derive(Debug, Clone, Copy)]
pub struct WidthDrag {
    side: WidthSide,
    anchor: u16,
    start: u16,
}

#[derive(Debug, Clone)]
pub struct QuickFile {
    pub path: PathBuf,
    pub display: String,
    pub recent: bool,
}

#[derive(Debug, Clone)]
pub struct QuickOpen {
    pub items: Vec<QuickFile>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub query: String,
    pub recent_only: bool,
    pub tabs_only: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkKind {
    Document,
    Files,
}

#[derive(Debug, Clone)]
pub struct BookmarkPicker {
    pub kind: BookmarkKind,
    pub selected: usize,
    pub query: String,
    pub search_prompt: bool,
    pub rename: Option<String>,
}

#[derive(Debug, Clone)]
struct TabDrag {
    path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HistoryLocation {
    path: Option<PathBuf>,
    scroll: usize,
}

pub enum Action {
    None,
    Quit,
}

pub struct AppSettings {
    pub theme: Theme,
    /// Pre-resolved dark/light variants for runtime switching.
    pub theme_dark: Theme,
    pub theme_light: Theme,
    pub code_theme: Option<String>,
    pub explorer_open: Option<bool>,
    pub toc_open: Option<bool>,
    pub toc_max_level: u8,
    pub sticky_heading: bool,
    pub show_hidden: bool,
    pub respect_gitignore: bool,
    pub follow_symlinks: bool,
    pub code_labels: bool,
    pub code_line_numbers: bool,
    pub source_style: SourceStyle,
    pub keymap: Keymap,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::dark(),
            theme_dark: Theme::dark(),
            theme_light: Theme::light(),
            code_theme: None,
            explorer_open: None,
            toc_open: None,
            toc_max_level: 0,
            sticky_heading: true,
            show_hidden: false,
            respect_gitignore: true,
            follow_symlinks: false,
            code_labels: true,
            code_line_numbers: false,
            source_style: SourceStyle::default(),
            keymap: Keymap::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Help,
    Commands,
}

#[derive(Debug, Clone)]
pub struct Palette {
    pub mode: PaletteMode,
    pub query: String,
    pub selected: usize,
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub command: Option<Command>,
    pub label: &'static str,
    pub detail: String,
}

const HELP_TIPS: &[(&str, &str)] = &[
    ("Mouse: drag panel edges", "mouse"),
    ("Mouse: drag selection", "mouse"),
    ("Mouse: double-click word", "mouse"),
    ("Mouse: triple-click line", "mouse"),
    ("Mouse: Shift+click extends", "mouse"),
    ("Focus panels", "Tab / Shift-Tab"),
    ("File tree filter / hidden / refresh", "/ · H · R"),
    ("TOC fold / filter / depth", "←/→ · / · z"),
    ("Theme dark / light", "T"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Content,
    Explorer,
    Toc,
}

impl Focus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Content => "text",
            Self::Explorer => "files",
            Self::Toc => "toc",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionPoint {
    pub line: usize,
    pub col: u16,
}

#[derive(Debug, Clone, Copy)]
enum SelectionMovement {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Copy)]
pub struct Selection {
    pub anchor: SelectionPoint,
    pub cursor: SelectionPoint,
    pub dragging: bool,
    /// Whether releasing the mouse should copy automatically.
    pub auto_copy: bool,
    /// Keyboard/word/line selections use an exclusive end column.
    pub exclusive_end: bool,
}

impl Selection {
    pub fn ordered(&self) -> (SelectionPoint, SelectionPoint) {
        if (self.anchor.line, self.anchor.col) <= (self.cursor.line, self.cursor.col) {
            (self.anchor, self.cursor)
        } else {
            (self.cursor, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.cursor
    }

    /// Inclusive start column and exclusive end column for one rendered line.
    pub fn line_range(&self, line: usize) -> Option<(usize, Option<usize>)> {
        let (start, end) = self.ordered();
        if line < start.line || line > end.line {
            return None;
        }
        let end_adjust = usize::from(!self.exclusive_end);
        if start.line == end.line {
            if start.col >= end.col {
                return None;
            }
            Some((start.col as usize, Some(end.col as usize + end_adjust)))
        } else if line == start.line {
            Some((start.col as usize, None))
        } else if line == end.line {
            Some((0, Some(end.col as usize + end_adjust)))
        } else {
            Some((0, None))
        }
    }
}

pub struct App {
    pub doc: Document,
    pub slots: HashMap<usize, Slot>,
    pub layout: Layout,
    pub content_width: u16,
    pub content_width_override: Option<u16>,
    pub explorer_width_override: Option<u16>,
    pub toc_width_override: Option<u16>,
    pub width_drag: Option<WidthDrag>,
    last_width_click: Option<(Instant, WidthSide)>,
    pub terminal_width: u16,
    pub terminal_height: u16,
    pub viewport_height: u16,
    pub scroll: usize,
    pub theme: Theme,
    theme_dark: Theme,
    theme_light: Theme,
    pub keymap: Keymap,
    pub highlighter: Highlighter,
    pub picker: Picker,
    pub show_images: bool,
    pub palette: Option<Palette>,
    pub message: Option<String>,
    pub search: SearchState,
    pub link_picker: Option<LinkPicker>,
    pub quick_open: Option<QuickOpen>,
    pub bookmark_picker: Option<BookmarkPicker>,
    pub search_results: Option<SearchResults>,
    pub hover_link: Option<String>,
    pub texts: HashMap<usize, TextState>,
    pub ascii_diagrams: bool,
    pub code_wrap: bool,
    pub code_scroll: usize,
    pub table_scroll: usize,
    pub code_labels: bool,
    pub code_line_numbers: bool,
    pub source_style: SourceStyle,
    pub image_zoom: u16,
    pub image_pan: u16,
    pub explorer_open: bool,
    pub toc_open: bool,
    pub toc_selected: usize,
    pub toc_collapsed: HashSet<usize>,
    pub toc_filter: String,
    pub toc_filter_prompt: bool,
    pub tree_filter_prompt: bool,
    pub toc_max_level: u8,
    pub sticky_heading: bool,
    pub focus: Focus,
    pub selection: Option<Selection>,
    selection_cursor: SelectionPoint,
    last_click: Option<(Instant, u16, u16, u8)>,
    tab_drag: Option<TabDrag>,
    untracked_current: bool,
    pub file_tree: FileTree,
    pub source_label: String,
    state: state::State,
    source_aliases: HashMap<PathBuf, String>,
    stdin_text: Option<String>,
    history_back: Vec<HistoryLocation>,
    history_forward: Vec<HistoryLocation>,
    generation: u64,
    pending: usize,
    job_tx: mpsc::Sender<Job>,
    result_rx: mpsc::Receiver<JobResult>,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn load(
        path: PathBuf,
        root: Option<PathBuf>,
        picker: Picker,
        terminal_width: u16,
        terminal_height: u16,
        settings: AppSettings,
        show_images: bool,
        ascii_diagrams: bool,
    ) -> Result<Self> {
        let raw =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let (mut doc, source_label) = parse_path(&path, &raw)?;
        decorate_document(&mut doc, &path, settings.source_style);
        Self::from_document(
            doc,
            source_label,
            root,
            None,
            picker,
            terminal_width,
            terminal_height,
            settings,
            show_images,
            ascii_diagrams,
        )
    }

    pub fn load_stdin(
        raw: String,
        picker: Picker,
        terminal_width: u16,
        terminal_height: u16,
        settings: AppSettings,
        show_images: bool,
        ascii_diagrams: bool,
    ) -> Result<Self> {
        let base_dir = std::env::current_dir().context("cannot determine current directory")?;
        let doc = parse_document(&raw, None, base_dir.clone(), "stdin".to_string());
        Self::from_document(
            doc,
            "stdin".to_string(),
            Some(base_dir),
            Some(raw),
            picker,
            terminal_width,
            terminal_height,
            settings,
            show_images,
            ascii_diagrams,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn from_document(
        doc: Document,
        source_label: String,
        root_override: Option<PathBuf>,
        stdin_text: Option<String>,
        picker: Picker,
        terminal_width: u16,
        terminal_height: u16,
        settings: AppSettings,
        show_images: bool,
        ascii_diagrams: bool,
    ) -> Result<Self> {
        let AppSettings {
            theme,
            theme_dark,
            theme_light,
            code_theme,
            explorer_open: default_explorer_open,
            toc_open: default_toc_open,
            toc_max_level,
            sticky_heading,
            show_hidden,
            respect_gitignore,
            follow_symlinks,
            code_labels,
            code_line_numbers,
            source_style,
            keymap,
        } = settings;
        let mut state = state::State::load();
        let current = doc.path.clone();
        let saved = current
            .as_deref()
            .and_then(|path| state.file_state(path))
            .cloned();
        let explorer_open = saved
            .as_ref()
            .and_then(|saved| saved.explorer_open)
            .or(default_explorer_open)
            .unwrap_or(state.explorer_open);
        let toc_open = saved
            .as_ref()
            .and_then(|saved| saved.toc_open)
            .or(default_toc_open)
            .unwrap_or(state.toc_open);
        let content_width = ui::content_width_for(
            terminal_width,
            explorer_open,
            toc_open,
            ui::WidthOverrides::default(),
        );
        let viewport_height = terminal_height
            .saturating_sub(if sticky_heading { 4 } else { 3 })
            .max(1);
        let tree_root = root_override.unwrap_or_else(|| tree_root(current.as_deref()));
        let mut file_tree = FileTree::new_with_options(
            tree_root,
            current.clone(),
            tree::TreeOptions {
                show_hidden,
                respect_gitignore,
                follow_symlinks,
                ..tree::TreeOptions::default()
            },
        );
        if let Some(saved) = &saved {
            file_tree.restore_expanded(&saved.expanded);
        }
        if let Some(path) = &current {
            state.note_open_file(path);
            state.last_file = Some(path.clone());
        }

        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (result_tx, result_rx) = mpsc::channel::<JobResult>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..2 {
            let job_rx = Arc::clone(&job_rx);
            let result_tx = result_tx.clone();
            thread::Builder::new()
                .name("md-rs-render".to_string())
                .spawn(move || worker_loop(job_rx, result_tx))
                .context("cannot start render worker")?;
        }
        drop(result_tx);

        let highlighter = Highlighter::with_theme(theme.light, code_theme.as_deref());
        let mut app = Self {
            doc,
            slots: HashMap::new(),
            layout: Layout::default(),
            content_width: content_width.max(1),
            content_width_override: None,
            explorer_width_override: None,
            toc_width_override: None,
            width_drag: None,
            last_width_click: None,
            terminal_width,
            terminal_height,
            viewport_height,
            scroll: 0,
            theme,
            theme_dark,
            theme_light,
            keymap,
            highlighter,
            picker,
            show_images,
            palette: None,
            message: None,
            search: SearchState::default(),
            link_picker: None,
            quick_open: None,
            bookmark_picker: None,
            search_results: None,
            hover_link: None,
            texts: HashMap::new(),
            ascii_diagrams,
            code_wrap: true,
            code_scroll: 0,
            table_scroll: 0,
            code_labels,
            code_line_numbers,
            source_style,
            image_zoom: 100,
            image_pan: 0,
            explorer_open,
            toc_open,
            toc_selected: 0,
            toc_collapsed: HashSet::new(),
            toc_filter: String::new(),
            toc_filter_prompt: false,
            tree_filter_prompt: false,
            toc_max_level,
            sticky_heading,
            focus: Focus::Content,
            selection: None,
            selection_cursor: SelectionPoint { line: 0, col: 0 },
            last_click: None,
            tab_drag: None,
            untracked_current: false,
            file_tree,
            source_label,
            state,
            source_aliases: HashMap::new(),
            stdin_text,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            generation: 0,
            pending: 0,
            job_tx,
            result_rx,
        };
        if let Some(saved) = &saved {
            app.code_scroll = saved.code_scroll;
        }
        app.prepare_media();
        app.relayout();
        if let Some(saved) = &saved {
            app.scroll = saved.scroll;
            app.clamp_scroll();
            if !app.layout.outline.is_empty() {
                app.toc_selected = saved
                    .toc_selected
                    .min(app.layout.outline.len().saturating_sub(1));
            }
            app.sync_toc_selection();
            if let Some(search) = &saved.search {
                app.restore_search(search);
            }
            if let Some(selection) = &saved.selection {
                app.restore_selection(selection);
            }
        }
        app.save_progress();
        Ok(app)
    }

    pub fn protocol_name(&self) -> &'static str {
        protocol_name(&self.picker)
    }

    pub fn try_result(&self) -> Option<JobResult> {
        self.result_rx.try_recv().ok()
    }

    pub fn on_result(&mut self, result: JobResult) {
        if result.generation != self.generation {
            return;
        }
        self.pending = self.pending.saturating_sub(1);
        let mut fallback: Option<(DiagramKind, String)> = None;
        match (result.kind, result.outcome) {
            (ResultKind::Image, Ok(Outcome::Image(image))) => {
                if let Some(slot) = self.slots.get_mut(&result.id) {
                    slot.set_ready(image);
                }
            }
            (ResultKind::Image, Ok(Outcome::Animation(frames))) => {
                if let Some(slot) = self.slots.get_mut(&result.id) {
                    slot.set_animation(frames);
                }
            }
            (ResultKind::Text, Ok(Outcome::Text(text))) => {
                self.texts.insert(result.id, TextState::Ready(text));
            }
            (ResultKind::Image, Err(error)) => {
                if let Some(slot) = self.slots.get_mut(&result.id) {
                    slot.set_failed(error);
                }
            }
            (ResultKind::Text, Err(error)) => {
                let detail: String = error
                    .lines()
                    .next()
                    .unwrap_or("render failed")
                    .trim()
                    .chars()
                    .take(80)
                    .collect();
                self.texts
                    .insert(result.id, TextState::Failed(error.clone()));
                // Text rendering can fail on diagrams that raster rendering
                // handles fine (PlantUML's text backend has gaps), so queue
                // the image instead of leaving a wall of error text.
                if self.show_images
                    && let Some((kind, source)) = result.diagram.clone()
                    && !self
                        .slots
                        .get(&result.id)
                        .is_some_and(|slot| slot.is_ready())
                {
                    self.queue_diagram_image(result.id, kind, source, String::new());
                    fallback = Some((kind, detail));
                }
            }
            _ => {}
        }
        if let Some((kind, detail)) = fallback {
            self.message = Some(format!(
                "{} text failed ({detail}); showing the image",
                kind.label()
            ));
        } else if let Some(error) = match (result.kind, &self.slots.get(&result.id)) {
            (ResultKind::Image, Some(slot)) => slot.error().map(ToString::to_string),
            (ResultKind::Text, _) => match self.texts.get(&result.id) {
                Some(TextState::Failed(error)) => Some(error.clone()),
                _ => None,
            },
            _ => None,
        } {
            self.message = Some(
                error
                    .lines()
                    .next()
                    .unwrap_or("render failed")
                    .trim()
                    .to_string(),
            );
        }
        self.relayout();
    }

    pub fn tick_animation(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        for slot in self.slots.values_mut() {
            changed |= slot.advance_animation(now);
        }
        changed
    }

    pub fn width_overrides(&self) -> ui::WidthOverrides {
        ui::WidthOverrides {
            explorer: self.explorer_width_override,
            toc: self.toc_width_override,
            content: self.content_width_override,
        }
    }

    fn desired_content_width(&self, terminal_width: u16) -> u16 {
        let overrides = self.width_overrides();
        let default =
            ui::content_width_for(terminal_width, self.explorer_open, self.toc_open, overrides);
        let maximum =
            ui::max_content_width_for(terminal_width, self.explorer_open, self.toc_open, overrides);
        overrides
            .content
            .unwrap_or(default)
            .clamp(20, maximum.max(20))
    }

    /// Draggable edge under the pointer, with the width it currently has.
    fn drag_handle_at(&self, column: u16, row: u16) -> Option<(WidthSide, u16)> {
        if row < 1 {
            return None;
        }
        let body = ui::body_area(self.terminal_area());
        let chrome = ui::chrome(
            body,
            self.explorer_open,
            self.toc_open,
            self.width_overrides(),
        );
        if let Some(rect) = chrome.explorer
            && rect.width >= 4
            && row >= rect.y
            && row < rect.y.saturating_add(rect.height)
            && column == rect.x.saturating_add(rect.width).saturating_sub(1)
        {
            return Some((WidthSide::Explorer, rect.width));
        }
        if let Some(rect) = chrome.toc
            && rect.width >= 4
            && row >= rect.y
            && row < rect.y.saturating_add(rect.height)
            && column == rect.x
        {
            return Some((WidthSide::Toc, rect.width));
        }
        let (left, right) = ui::content_separators(chrome.content, body)?;
        if column == left {
            Some((WidthSide::ContentLeft, chrome.content.width))
        } else if column == right {
            Some((WidthSide::ContentRight, chrome.content.width))
        } else {
            None
        }
    }

    fn width_drag_move(&mut self, column: u16) {
        let Some(drag) = self.width_drag else {
            return;
        };
        let delta = i32::from(column) - i32::from(drag.anchor);
        match drag.side {
            WidthSide::ContentLeft | WidthSide::ContentRight => {
                let maximum = ui::max_content_width_for(
                    self.terminal_width,
                    self.explorer_open,
                    self.toc_open,
                    self.width_overrides(),
                );
                let width = width_from_drag(drag.side, drag.anchor, drag.start, column, maximum);
                self.content_width_override = Some(width);
                self.set_content_width(width);
            }
            WidthSide::Explorer | WidthSide::Toc => {
                let side = match drag.side {
                    WidthSide::Explorer => ui::SidebarSide::Explorer,
                    _ => ui::SidebarSide::Toc,
                };
                let (minimum, maximum) = ui::sidebar_width_range(
                    self.terminal_width,
                    self.explorer_open,
                    self.toc_open,
                    self.width_overrides(),
                    side,
                );
                let next = match drag.side {
                    WidthSide::Explorer => i32::from(drag.start) + delta,
                    _ => i32::from(drag.start) - delta,
                };
                let width = next.clamp(i32::from(minimum), i32::from(maximum.max(minimum))) as u16;
                match drag.side {
                    WidthSide::Explorer => self.explorer_width_override = Some(width),
                    _ => self.toc_width_override = Some(width),
                }
                let content = self.desired_content_width(self.terminal_width);
                self.set_content_width(content);
            }
        }
    }

    fn reset_width(&mut self, side: WidthSide) {
        match side {
            WidthSide::ContentLeft | WidthSide::ContentRight => {
                self.content_width_override = None;
                let width = self.desired_content_width(self.terminal_width);
                self.set_content_width(width);
                self.message = Some(format!("content width reset to {width}"));
            }
            WidthSide::Explorer => {
                self.explorer_width_override = None;
                let width = self.desired_content_width(self.terminal_width);
                self.set_content_width(width);
                self.message = Some("file tree width reset".to_string());
            }
            WidthSide::Toc => {
                self.toc_width_override = None;
                let width = self.desired_content_width(self.terminal_width);
                self.set_content_width(width);
                self.message = Some("TOC width reset".to_string());
            }
        }
    }

    pub fn resize(&mut self, terminal_width: u16, terminal_height: u16) {
        self.terminal_width = terminal_width;
        self.terminal_height = terminal_height;
        self.viewport_height = terminal_height
            .saturating_sub(if self.sticky_heading { 4 } else { 3 })
            .max(1);
        let width = self.desired_content_width(terminal_width);
        self.set_content_width(width);
        self.clamp_scroll();
        if self.focus == Focus::Content {
            self.sync_toc_selection();
        }
    }

    fn set_content_width(&mut self, width: u16) {
        let width = width.max(1);
        if width == self.content_width {
            return;
        }
        self.content_width = width;
        self.selection = None;
        for slot in self.slots.values_mut() {
            slot.invalidate_protocol();
        }
        self.relayout();
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        self.message = None;
        if self.palette.is_some() {
            return self.palette_key(key);
        }
        if self
            .search_results
            .as_ref()
            .is_some_and(|results| results.open)
        {
            return self.search_results_key(key);
        }
        if self.quick_open.is_some() {
            return self.quick_open_key(key);
        }
        if self.bookmark_picker.is_some() {
            return self.bookmark_picker_key(key);
        }
        if self.link_picker.is_some() {
            return self.link_picker_key(key);
        }
        if self.toc_filter_prompt {
            return self.toc_filter_key(key);
        }
        if self.tree_filter_prompt {
            return self.tree_filter_key(key);
        }
        if self.search.prompt {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                match key.code {
                    KeyCode::Char('c') => return Action::Quit,
                    KeyCode::Char('u') => {
                        self.search.query.clear();
                        self.search.cursor = 0;
                        self.recompute_search();
                    }
                    KeyCode::Char('a') => self.search.cursor = 0,
                    KeyCode::Char('e') => self.search.cursor = self.search.query.len(),
                    _ => {}
                }
                return Action::None;
            }
            if key.modifiers.contains(KeyModifiers::ALT) {
                match key.code {
                    KeyCode::Char('c') => self.search.case_sensitive = !self.search.case_sensitive,
                    KeyCode::Char('w') => self.search.whole_word = !self.search.whole_word,
                    KeyCode::Char('r') => self.search.regex = !self.search.regex,
                    _ => return Action::None,
                }
                self.recompute_search();
                return Action::None;
            }
            match key.code {
                KeyCode::Esc => self.clear_search(),
                KeyCode::Enter => {
                    if self.search.workspace {
                        self.run_workspace_search();
                    } else {
                        self.confirm_search();
                    }
                }
                KeyCode::Left => self.search.move_left(),
                KeyCode::Right => self.search.move_right(),
                KeyCode::Home => self.search.cursor = 0,
                KeyCode::End => self.search.cursor = self.search.query.len(),
                KeyCode::Backspace => {
                    self.search.backspace();
                    self.recompute_search();
                }
                KeyCode::Delete => {
                    self.search.delete();
                    self.recompute_search();
                }
                KeyCode::F(2) => {
                    self.search.case_sensitive = !self.search.case_sensitive;
                    self.recompute_search();
                }
                KeyCode::F(3) => {
                    self.search.whole_word = !self.search.whole_word;
                    self.recompute_search();
                }
                KeyCode::F(4) => {
                    self.search.regex = !self.search.regex;
                    self.recompute_search();
                }
                KeyCode::F(5) => {
                    self.search.workspace = !self.search.workspace;
                }
                KeyCode::Char(ch) => {
                    self.search.insert(ch);
                    self.recompute_search();
                }
                _ => {}
            }
            return Action::None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        if let Some(command) = self.keymap.command(&key) {
            return self.execute(command);
        }
        Action::None
    }

    fn open_palette(&mut self, mode: PaletteMode) {
        self.palette = Some(Palette {
            mode,
            query: String::new(),
            selected: 0,
        });
        self.message = None;
    }

    pub fn palette_items(&self) -> Vec<PaletteItem> {
        let (mode, query) = self
            .palette
            .as_ref()
            .map(|palette| (palette.mode, palette.query.to_lowercase()))
            .unwrap_or((PaletteMode::Commands, String::new()));
        let mut items = Vec::new();
        if mode == PaletteMode::Help {
            for (label, detail) in HELP_TIPS {
                if palette_matches(&query, label, detail) {
                    items.push(PaletteItem {
                        command: None,
                        label,
                        detail: (*detail).to_string(),
                    });
                }
            }
        }
        for command in Command::ALL {
            let label = command.label();
            let detail = self.keymap.key_labels(*command).join(" / ");
            if palette_matches(&query, label, &detail) {
                items.push(PaletteItem {
                    command: Some(*command),
                    label,
                    detail,
                });
            }
        }
        items
    }

    fn palette_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        match key.code {
            KeyCode::Esc => self.palette = None,
            KeyCode::Enter => {
                let selected = self
                    .palette
                    .as_ref()
                    .map(|palette| palette.selected)
                    .unwrap_or(0);
                let item = self.palette_items().into_iter().nth(selected);
                self.palette = None;
                if let Some(command) = item.and_then(|item| item.command) {
                    return self.execute(command);
                }
            }
            KeyCode::Up => self.palette_move(-1),
            KeyCode::Down => self.palette_move(1),
            KeyCode::PageUp => self.palette_move(-10),
            KeyCode::PageDown => self.palette_move(10),
            KeyCode::Home => self.palette_select(0),
            KeyCode::End => self.palette_select(usize::MAX),
            KeyCode::Backspace => {
                if let Some(palette) = &mut self.palette {
                    palette.query.pop();
                    palette.selected = 0;
                }
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(palette) = &mut self.palette {
                    palette.query.clear();
                    palette.selected = 0;
                }
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if let Some(palette) = &mut self.palette {
                    palette.query.push(ch);
                    palette.selected = 0;
                }
            }
            _ => {}
        }
        Action::None
    }

    fn palette_move(&mut self, delta: isize) {
        let count = self.palette_items().len();
        if count == 0 {
            return;
        }
        if let Some(palette) = &mut self.palette {
            palette.selected =
                (palette.selected as isize + delta).clamp(0, count as isize - 1) as usize;
        }
    }

    fn palette_select(&mut self, index: usize) {
        let count = self.palette_items().len();
        if count == 0 {
            return;
        }
        if let Some(palette) = &mut self.palette {
            palette.selected = index.min(count - 1);
        }
    }

    /// Context-specific key hints derived from the active keymap.
    pub fn context_hint(&self) -> Option<String> {
        let key = |command| {
            self.keymap
                .primary_key(command)
                .unwrap_or_else(|| "—".to_string())
        };
        match self.focus {
            Focus::Explorer => Some(format!(
                "{} open · {} filter · {} hidden · {} refresh",
                key(Command::Open),
                key(Command::Search),
                key(Command::ToggleHidden),
                key(Command::RefreshTree)
            )),
            Focus::Toc => Some(format!(
                "{} jump · ←/→ fold · {} filter · {} depth",
                key(Command::Open),
                key(Command::Search),
                key(Command::TocDepth)
            )),
            Focus::Content if self.selection.is_some() => Some(format!(
                "Shift-arrows extend · {} copy · Esc clear",
                key(Command::CopyCode)
            )),
            Focus::Content => None,
        }
    }

    pub fn window_title(&self) -> String {
        let label = if self.source_label.is_empty() {
            self.doc.title.as_str()
        } else {
            self.source_label.as_str()
        };
        format!("{} · md-rs", sanitize_title(label))
    }

    /// Always-visible bottom shortcuts, context-sensitive when possible.
    pub fn persistent_hint(&self) -> String {
        if let Some(hint) = self.context_hint() {
            return hint;
        }
        let key = |command| {
            self.keymap
                .primary_key(command)
                .unwrap_or_else(|| "—".to_string())
        };
        format!(
            "{}/{} scroll · {} search · {} panels · {} help · {} commands · {} quit",
            key(Command::MoveDown),
            key(Command::MoveUp),
            key(Command::Search),
            key(Command::FocusNext),
            key(Command::Help),
            key(Command::CommandPalette),
            key(Command::Quit),
        )
    }

    /// Route a bracketed-paste payload to the active single-line input.
    pub fn on_paste(&mut self, text: &str) -> bool {
        let text = single_line_paste(text);
        if text.is_empty() {
            return false;
        }
        if let Some(palette) = &mut self.palette {
            palette.query.push_str(&text);
            palette.selected = 0;
            return true;
        }
        if self.search.prompt {
            self.search.insert_str(&text);
            self.recompute_search();
            return true;
        }
        if let Some(open) = &mut self.quick_open {
            open.query.push_str(&text);
            self.refresh_quick_filter();
            return true;
        }
        if let Some(picker) = &mut self.bookmark_picker {
            if let Some(rename) = &mut picker.rename {
                rename.push_str(&text);
                return true;
            }
            if picker.search_prompt {
                picker.query.push_str(&text);
                picker.selected = 0;
                return true;
            }
            return false;
        }
        if self.toc_filter_prompt {
            self.toc_filter.push_str(&text);
            self.normalize_toc_selection();
            return true;
        }
        if self.tree_filter_prompt {
            let mut filter = self.file_tree.filter.clone();
            filter.push_str(&text);
            self.file_tree.set_filter(&filter);
            return true;
        }
        self.message = Some("paste ignored outside an input field".to_string());
        true
    }

    fn execute(&mut self, command: Command) -> Action {
        match command {
            Command::Quit => return Action::Quit,
            Command::Help => self.open_palette(PaletteMode::Help),
            Command::CommandPalette => self.open_palette(PaletteMode::Commands),
            Command::Search => match self.focus {
                Focus::Toc => self.start_toc_filter(),
                Focus::Explorer => self.start_tree_filter(),
                Focus::Content => self.start_search(),
            },
            Command::SearchNext => {
                if self.search.is_active() {
                    self.focus = Focus::Content;
                    self.search_next(true);
                }
            }
            Command::SearchPrev => {
                if self.search.is_active() {
                    self.focus = Focus::Content;
                    self.search_next(false);
                }
            }
            Command::SearchResults => self.open_search_results(),
            Command::ToggleExplorer => self.toggle_explorer(),
            Command::ToggleToc => self.toggle_toc(),
            Command::ToggleAscii => self.toggle_ascii_diagrams(),
            Command::ToggleTheme => self.toggle_theme(),
            Command::ThemeDark => self.set_theme(false),
            Command::ThemeLight => self.set_theme(true),
            Command::Reload => self.reload(),
            Command::Links => self.open_link_picker(),
            Command::CopyCode => {
                if self.selection.is_some() {
                    self.copy_selection();
                } else {
                    self.copy_code_block();
                }
            }
            Command::CopyHoveredLink => self.copy_hovered_link(),
            Command::ToggleCodeWrap => self.toggle_code_wrap(),
            Command::QuickOpen => self.open_quick_open(),
            Command::RecentFiles => self.open_recent_files(),
            Command::TabList => self.open_tabs(),
            Command::CloseTab => self.close_tab(),
            Command::CloseOtherTabs => self.close_other_tabs(),
            Command::CloseAllTabs => self.close_all_tabs(),
            Command::NextTab => self.switch_tab_relative(1),
            Command::PrevTab => self.switch_tab_relative(-1),
            Command::FileBookmarks => self.open_file_bookmarks(),
            Command::DocumentBookmark => self.toggle_document_bookmark(),
            Command::DocumentBookmarks => self.open_document_bookmarks(),
            Command::FileBookmark => self.toggle_file_bookmark(),
            Command::Back => self.go_back(),
            Command::Forward => self.go_forward(),
            Command::FocusNext => self.cycle_focus(true),
            Command::FocusPrev => self.cycle_focus(false),
            Command::Cancel => return self.cancel(),
            Command::MoveDown => match self.focus {
                Focus::Content => self.scroll_by(1),
                Focus::Explorer => self.file_tree.move_selection(1),
                Focus::Toc => self.toc_move(1),
            },
            Command::MoveUp => match self.focus {
                Focus::Content => self.scroll_by(-1),
                Focus::Explorer => self.file_tree.move_selection(-1),
                Focus::Toc => self.toc_move(-1),
            },
            Command::HalfPageDown => {
                if self.focus == Focus::Content {
                    self.scroll_by(self.half_page() as isize);
                }
            }
            Command::HalfPageUp => {
                if self.focus == Focus::Content {
                    self.scroll_by(-(self.half_page() as isize));
                }
            }
            Command::PageDown => match self.focus {
                Focus::Content => self.scroll_by(self.page() as isize),
                Focus::Explorer => self.file_tree.move_selection(10),
                Focus::Toc => self.toc_move(10),
            },
            Command::PageUp => match self.focus {
                Focus::Content => self.scroll_by(-(self.page() as isize)),
                Focus::Explorer => self.file_tree.move_selection(-10),
                Focus::Toc => self.toc_move(-10),
            },
            Command::Top => match self.focus {
                Focus::Content => self.scroll_by(-(self.scroll as isize)),
                Focus::Explorer => self.file_tree.select_first(),
                Focus::Toc => self.toc_select(true),
            },
            Command::Bottom => match self.focus {
                Focus::Content => {
                    self.scroll_by(self.max_scroll().saturating_sub(self.scroll) as isize)
                }
                Focus::Explorer => self.file_tree.select_last(),
                Focus::Toc => self.toc_select(false),
            },
            Command::PrevHeading => {
                if self.focus == Focus::Content {
                    self.jump_heading(false);
                }
            }
            Command::NextHeading => {
                if self.focus == Focus::Content {
                    self.jump_heading(true);
                }
            }
            Command::PrevChapter => self.jump_chapter(false),
            Command::NextChapter => self.jump_chapter(true),
            Command::ScrollLeft => match self.focus {
                Focus::Content => self.scroll_code_horizontal(-1),
                Focus::Explorer => self.file_tree.collapse_selected(),
                Focus::Toc => self.toc_collapse_selected(),
            },
            Command::ScrollRight => match self.focus {
                Focus::Content => self.scroll_code_horizontal(1),
                Focus::Explorer => self.explorer_activate(true),
                Focus::Toc => self.toc_expand_selected(),
            },
            Command::Expand => {
                if self.focus == Focus::Explorer {
                    self.explorer_activate(true);
                }
            }
            Command::Open => match self.focus {
                Focus::Content => {}
                Focus::Explorer => self.explorer_activate(false),
                Focus::Toc => self.toc_jump(),
            },
            Command::Parent => {
                if self.focus == Focus::Explorer {
                    self.file_tree.go_up(1);
                }
            }
            Command::TocDepth => {
                if self.focus == Focus::Toc {
                    self.toc_cycle_depth();
                }
            }
            Command::ToggleHidden => self.toggle_hidden_files(),
            Command::RefreshTree => self.refresh_file_tree(),
            Command::SelectLeft => self.extend_selection(SelectionMovement::Left),
            Command::SelectRight => self.extend_selection(SelectionMovement::Right),
            Command::SelectUp => self.extend_selection(SelectionMovement::Up),
            Command::SelectDown => self.extend_selection(SelectionMovement::Down),
            Command::SelectHome => self.extend_selection(SelectionMovement::Home),
            Command::SelectEnd => self.extend_selection(SelectionMovement::End),
            Command::SelectPageUp => self.extend_selection(SelectionMovement::PageUp),
            Command::SelectPageDown => self.extend_selection(SelectionMovement::PageDown),
            Command::CopySelection => {
                if self.selection.is_some() {
                    self.copy_selection();
                } else {
                    self.message = Some("no selection".to_string());
                }
            }
            Command::CopySection => self.copy_section(),
            Command::CopyDocument => self.copy_document(),
            Command::ZoomIn => self.zoom_image(25),
            Command::ZoomOut => self.zoom_image(-25),
            Command::PanLeft => self.pan_image(-4),
            Command::PanRight => self.pan_image(4),
        }
        Action::None
    }

    fn cancel(&mut self) -> Action {
        if self.selection.is_some() {
            self.selection = None;
        } else if self.focus == Focus::Toc && !self.toc_filter.is_empty() {
            self.toc_filter.clear();
            self.normalize_toc_selection();
        } else if self.focus == Focus::Explorer && !self.file_tree.filter.is_empty() {
            self.file_tree.clear_filter();
            self.tree_filter_prompt = false;
        } else if self.focus != Focus::Content {
            self.focus = Focus::Content;
        } else if self.search.is_active() {
            self.clear_search();
        } else {
            return Action::Quit;
        }
        Action::None
    }

    fn explorer_activate(&mut self, expand_only: bool) {
        let path = if expand_only {
            self.file_tree.expand_selected()
        } else {
            self.file_tree.activate_selected()
        };
        if let Some(path) = path {
            self.open_document(path);
        }
    }

    fn cycle_focus(&mut self, forward: bool) {
        let mut order = vec![Focus::Content];
        if self.explorer_open {
            order.push(Focus::Explorer);
        }
        if self.toc_open {
            order.push(Focus::Toc);
        }
        let position = order
            .iter()
            .position(|focus| *focus == self.focus)
            .unwrap_or(0);
        let next = if forward {
            (position + 1) % order.len()
        } else {
            (position + order.len() - 1) % order.len()
        };
        self.focus = order[next];
    }

    pub fn scroll_by(&mut self, delta: isize) {
        let max = self.max_scroll();
        let next = self.scroll as isize + delta;
        self.scroll = next.clamp(0, max as isize) as usize;
        if self.focus == Focus::Content {
            self.sync_toc_selection();
        }
    }

    pub fn mouse_scroll(&mut self, delta: isize) {
        match self.focus {
            Focus::Content => self.scroll_by(delta * 3),
            Focus::Explorer => self.file_tree.move_selection(delta),
            Focus::Toc => self.toc_move(delta),
        }
    }

    pub fn on_mouse(&mut self, event: MouseEvent) -> bool {
        if matches!(event.kind, MouseEventKind::Moved) {
            if self.width_drag.is_some() {
                self.width_drag_move(event.column);
                return true;
            }
            let link = if self.palette.is_some()
                || self.search.prompt
                || self.link_picker.is_some()
                || self.quick_open.is_some()
                || self.bookmark_picker.is_some()
                || self
                    .search_results
                    .as_ref()
                    .is_some_and(|results| results.open)
            {
                None
            } else {
                self.mouse_point(event.column, event.row, false)
                    .and_then(|point| self.link_at(point.line, point.col))
            };
            if link != self.hover_link {
                self.hover_link = link;
                return true;
            }
            return false;
        }
        if let Some(drag) = self.width_drag {
            match event.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    self.width_drag_move(event.column);
                    return true;
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    self.width_drag = None;
                    self.message = None;
                    return true;
                }
                _ => {}
            }
            let _ = drag;
        }
        if matches!(event.kind, MouseEventKind::Down(MouseButton::Left))
            && let Some((side, start)) = self.drag_handle_at(event.column, event.row)
        {
            let now = Instant::now();
            if self.last_width_click.is_some_and(|(when, previous)| {
                previous == side && now.duration_since(when) < Duration::from_millis(450)
            }) {
                self.last_width_click = None;
                self.width_drag = None;
                self.reset_width(side);
                return true;
            }
            self.last_width_click = Some((now, side));
            self.width_drag = Some(WidthDrag {
                side,
                anchor: event.column,
                start,
            });
            self.message = Some(format!(
                "dragging {} width · double-click to reset",
                width_label(side)
            ));
            return true;
        }
        if self.palette.is_some() {
            match event.kind {
                MouseEventKind::ScrollDown => self.palette_move(1),
                MouseEventKind::ScrollUp => self.palette_move(-1),
                _ => {}
            }
            return true;
        }
        if self.search.prompt {
            return false;
        }
        if self.tab_drag.is_some() {
            match event.kind {
                MouseEventKind::Drag(MouseButton::Left) => {
                    self.tab_drag_move(event.column, event.row);
                    return true;
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    self.tab_drag = None;
                    return true;
                }
                _ => {}
            }
        }
        if self
            .search_results
            .as_ref()
            .is_some_and(|results| results.open)
        {
            self.hover_link = None;
            match event.kind {
                MouseEventKind::ScrollDown => self.search_results_move(1),
                MouseEventKind::ScrollUp => self.search_results_move(-1),
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some(index) = self.search_results_click(event.column, event.row) {
                        self.search_results_select(index);
                        self.search_results_accept();
                    }
                }
                _ => {}
            }
            return true;
        }
        if self.quick_open.is_some() {
            self.hover_link = None;
            match event.kind {
                MouseEventKind::ScrollDown => self.quick_open_move(1),
                MouseEventKind::ScrollUp => self.quick_open_move(-1),
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some(index) = self.quick_open_click(event.column, event.row) {
                        self.quick_open_select(index);
                        self.quick_open_accept();
                    }
                }
                _ => {}
            }
            return true;
        }
        if self.bookmark_picker.is_some() {
            self.hover_link = None;
            match event.kind {
                MouseEventKind::ScrollDown => self.bookmark_picker_move(1),
                MouseEventKind::ScrollUp => self.bookmark_picker_move(-1),
                _ => {}
            }
            return true;
        }
        if self.link_picker.is_some() {
            self.hover_link = None;
            match event.kind {
                MouseEventKind::ScrollDown => self.link_picker_move(1),
                MouseEventKind::ScrollUp => self.link_picker_move(-1),
                _ => {}
            }
            return true;
        }
        if matches!(
            event.kind,
            MouseEventKind::ScrollDown
                | MouseEventKind::ScrollUp
                | MouseEventKind::Down(MouseButton::Left)
        ) {
            self.hover_link = None;
        }
        match event.kind {
            MouseEventKind::ScrollDown => self.mouse_scroll_at(1, event.column, event.row),
            MouseEventKind::ScrollUp => self.mouse_scroll_at(-1, event.column, event.row),
            MouseEventKind::Down(MouseButton::Left) => {
                if self.handle_tab_click(event.column, event.row) {
                    return true;
                }
                if self.handle_panel_click(event.column, event.row) {
                    return true;
                }
                if let Some(point) = self.mouse_point(event.column, event.row, false) {
                    let now = Instant::now();
                    let count = match self.last_click {
                        Some((when, column, row, count))
                            if now.duration_since(when) < Duration::from_millis(450)
                                && column == event.column
                                && row == event.row =>
                        {
                            count % 3 + 1
                        }
                        _ => 1,
                    };
                    self.last_click = Some((now, event.column, event.row, count));
                    self.focus = Focus::Content;
                    self.message = None;

                    if event.modifiers.contains(KeyModifiers::SHIFT) {
                        let anchor = self.selection.map(|selection| selection.anchor).unwrap_or(
                            SelectionPoint {
                                line: self.scroll,
                                col: 0,
                            },
                        );
                        let exclusive_end = self
                            .selection
                            .map(|selection| selection.exclusive_end)
                            .unwrap_or(false);
                        self.selection = Some(Selection {
                            anchor,
                            cursor: point,
                            dragging: false,
                            auto_copy: false,
                            exclusive_end,
                        });
                        self.selection_cursor = point;
                        self.scroll_cursor_into_view();
                        return true;
                    }
                    if count == 2 {
                        let text = self
                            .layout
                            .lines
                            .get(point.line)
                            .map(line_text)
                            .unwrap_or_default();
                        let (start, end) = word_range(&text, point.col);
                        self.selection = Some(Selection {
                            anchor: SelectionPoint {
                                line: point.line,
                                col: start,
                            },
                            cursor: SelectionPoint {
                                line: point.line,
                                col: end,
                            },
                            dragging: false,
                            auto_copy: true,
                            exclusive_end: true,
                        });
                        self.selection_cursor = SelectionPoint {
                            line: point.line,
                            col: end,
                        };
                        return true;
                    }
                    if count == 3 {
                        let width = self
                            .layout
                            .lines
                            .get(point.line)
                            .map(|line| UnicodeWidthStr::width(line_text(line).as_str()) as u16)
                            .unwrap_or(0);
                        self.selection = Some(Selection {
                            anchor: SelectionPoint {
                                line: point.line,
                                col: 0,
                            },
                            cursor: SelectionPoint {
                                line: point.line,
                                col: width,
                            },
                            dragging: false,
                            auto_copy: true,
                            exclusive_end: true,
                        });
                        self.selection_cursor = SelectionPoint {
                            line: point.line,
                            col: width,
                        };
                        return true;
                    }
                    if let Some(target) = self.link_at(point.line, point.col) {
                        self.open_link(&target);
                        return true;
                    }
                    self.selection = Some(Selection {
                        anchor: point,
                        cursor: point,
                        dragging: true,
                        auto_copy: true,
                        exclusive_end: false,
                    });
                    self.selection_cursor = point;
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.selection.is_some()
                    && let Some(point) = self.mouse_point(event.column, event.row, true)
                    && let Some(selection) = &mut self.selection
                {
                    selection.cursor = point;
                    selection.dragging = true;
                    selection.auto_copy = true;
                }
            }
            MouseEventKind::Up(MouseButton::Left) if self.selection.is_some() => {
                if self
                    .selection
                    .as_ref()
                    .is_some_and(|selection| selection.dragging)
                    && let Some(point) = self.mouse_point(event.column, event.row, true)
                    && let Some(selection) = &mut self.selection
                {
                    selection.cursor = point;
                    selection.dragging = false;
                }
                if self
                    .selection
                    .as_ref()
                    .is_some_and(|selection| selection.auto_copy)
                {
                    self.copy_selection();
                } else if self.selection.is_some() {
                    self.message = Some("selection ready · press y to copy".to_string());
                }
            }
            _ => {}
        }
        true
    }

    fn terminal_area(&self) -> Rect {
        Rect::new(0, 0, self.terminal_width, self.terminal_height)
    }

    fn content_rect(&self) -> Rect {
        let chrome = ui::chrome(
            self.body_area(),
            self.explorer_open,
            self.toc_open,
            self.width_overrides(),
        );
        ui::split_content(chrome.content, self.sticky_heading).1
    }

    fn body_area(&self) -> Rect {
        ui::body_area(self.terminal_area())
    }

    fn handle_panel_click(&mut self, column: u16, row: u16) -> bool {
        let chrome = ui::chrome(
            self.body_area(),
            self.explorer_open,
            self.toc_open,
            self.width_overrides(),
        );
        if let Some(rect) = chrome.explorer
            && point_in(rect, column, row)
        {
            self.focus = Focus::Explorer;
            self.selection = None;
            self.message = None;
            let inner = ui::panel_inner(rect);
            if point_in(inner, column, row) {
                let offset = ui::list_offset(
                    self.file_tree.selected,
                    self.file_tree.entries.len(),
                    inner.height as usize,
                );
                let index = offset + row.saturating_sub(inner.y) as usize;
                if index < self.file_tree.entries.len() {
                    self.file_tree.selected = index;
                    self.explorer_activate(false);
                }
            }
            return true;
        }
        if let Some(rect) = chrome.toc
            && point_in(rect, column, row)
        {
            self.focus = Focus::Toc;
            self.selection = None;
            self.message = None;
            let inner = ui::panel_inner(rect);
            if point_in(inner, column, row) {
                let visible = self.toc_visible();
                let selected = visible
                    .iter()
                    .position(|index| *index == self.toc_selected)
                    .unwrap_or(0);
                let offset = ui::list_offset(selected, visible.len(), inner.height as usize);
                let position = offset + row.saturating_sub(inner.y) as usize;
                if let Some(index) = visible.get(position) {
                    self.toc_selected = *index;
                    self.toc_jump();
                }
            }
            return true;
        }
        false
    }

    fn mouse_scroll_at(&mut self, delta: isize, column: u16, row: u16) {
        let chrome = ui::chrome(
            self.body_area(),
            self.explorer_open,
            self.toc_open,
            self.width_overrides(),
        );
        if chrome
            .explorer
            .is_some_and(|rect| point_in(rect, column, row))
        {
            self.file_tree.move_selection(delta);
        } else if chrome.toc.is_some_and(|rect| point_in(rect, column, row)) {
            self.toc_move(delta);
        } else if point_in(chrome.content, column, row) {
            self.scroll_by(delta * 3);
        } else {
            self.mouse_scroll(delta);
        }
    }

    fn mouse_point(&self, column: u16, row: u16, clamp: bool) -> Option<SelectionPoint> {
        if self.layout.lines.is_empty() {
            return None;
        }
        let content = self.content_rect();
        if content.width == 0 || content.height == 0 {
            return None;
        }
        let inside = column >= content.x
            && column < content.x.saturating_add(content.width)
            && row >= content.y
            && row < content.y.saturating_add(content.height);
        if !inside && !clamp {
            return None;
        }
        let mut line = self.scroll + row.saturating_sub(content.y) as usize;
        if line >= self.layout.lines.len() {
            if !clamp {
                return None;
            }
            line = self.layout.lines.len() - 1;
        }
        let mut col = column
            .saturating_sub(content.x)
            .min(content.width.saturating_sub(1));
        if let Some(table) = self
            .layout
            .tables
            .iter()
            .find(|table| line >= table.start && line < table.end)
        {
            let max = table.width.saturating_sub(content.width as usize);
            col = col.saturating_add(self.table_scroll.min(max) as u16);
        }
        Some(SelectionPoint { line, col })
    }

    fn scroll_cursor_into_view(&mut self) {
        let line = self.selection_cursor.line;
        let height = self.viewport_height as usize;
        if line < self.scroll {
            self.scroll = line;
        } else if line >= self.scroll.saturating_add(height) {
            self.scroll = line.saturating_add(1).saturating_sub(height);
        }
        self.clamp_scroll();
        self.sync_toc_selection();
    }

    fn extend_selection(&mut self, movement: SelectionMovement) {
        let empty = self.selection.is_none();
        if empty {
            let line = self.scroll.min(self.layout.lines.len().saturating_sub(1));
            self.selection_cursor = SelectionPoint { line, col: 0 };
            self.selection = Some(Selection {
                anchor: self.selection_cursor,
                cursor: self.selection_cursor,
                dragging: false,
                auto_copy: false,
                exclusive_end: true,
            });
        }
        let mut cursor = self
            .selection
            .as_ref()
            .map(|selection| selection.cursor)
            .unwrap_or(self.selection_cursor);
        let line_count = self.layout.lines.len();
        if line_count == 0 {
            return;
        }
        cursor.line = cursor.line.min(line_count.saturating_sub(1));
        let width = |line: usize| {
            self.layout
                .lines
                .get(line)
                .map(|line| UnicodeWidthStr::width(line_text(line).as_str()) as u16)
                .unwrap_or(0)
        };
        match movement {
            SelectionMovement::Left => {
                if cursor.col > 0 {
                    cursor.col -= 1;
                } else if cursor.line > 0 {
                    cursor.line -= 1;
                    cursor.col = width(cursor.line);
                }
            }
            SelectionMovement::Right => {
                if cursor.col < width(cursor.line) {
                    cursor.col = cursor.col.saturating_add(1);
                } else if cursor.line + 1 < line_count {
                    cursor.line += 1;
                    cursor.col = 0;
                }
            }
            SelectionMovement::Up => {
                if cursor.line > 0 {
                    cursor.line -= 1;
                    cursor.col = cursor.col.min(width(cursor.line));
                }
            }
            SelectionMovement::Down => {
                if cursor.line + 1 < line_count {
                    cursor.line += 1;
                    cursor.col = cursor.col.min(width(cursor.line));
                }
            }
            SelectionMovement::Home => cursor.col = 0,
            SelectionMovement::End => cursor.col = width(cursor.line),
            SelectionMovement::PageUp => {
                cursor.line = cursor.line.saturating_sub(self.viewport_height as usize);
                cursor.col = cursor.col.min(width(cursor.line));
            }
            SelectionMovement::PageDown => {
                cursor.line =
                    (cursor.line + self.viewport_height as usize).min(line_count.saturating_sub(1));
                cursor.col = cursor.col.min(width(cursor.line));
            }
        }
        self.selection_cursor = cursor;
        if let Some(selection) = &mut self.selection {
            selection.cursor = cursor;
            selection.dragging = false;
            selection.auto_copy = false;
            selection.exclusive_end = true;
        }
        self.scroll_cursor_into_view();
    }

    fn copy_text(&mut self, text: &str, label: &str) {
        match clipboard::copy(text) {
            Ok(()) => {
                self.message = Some(format!("copied {label} ({} chars)", text.chars().count()));
            }
            Err(error) => self.message = Some(format!("copy failed: {error}")),
        }
    }

    fn copy_section(&mut self) {
        if self.layout.outline.is_empty() {
            self.message = Some("no headings in document".to_string());
            return;
        }
        let index = self
            .selection
            .map(|selection| selection.cursor.line)
            .unwrap_or(self.scroll);
        let Some(current) = self
            .layout
            .outline
            .iter()
            .rposition(|entry| entry.line <= index)
        else {
            self.message = Some("not inside a section".to_string());
            return;
        };
        let entry = &self.layout.outline[current];
        let end = self.layout.outline[current + 1..]
            .iter()
            .find(|next| next.level <= entry.level)
            .map(|next| next.line)
            .unwrap_or(self.layout.lines.len());
        let text = self.layout.lines[entry.line..end]
            .iter()
            .map(line_text)
            .collect::<Vec<_>>()
            .join("\n");
        let text = text.trim_end().to_string();
        if text.is_empty() {
            self.message = Some("empty section".to_string());
        } else {
            self.copy_text(&text, "section");
        }
    }

    fn copy_document(&mut self) {
        let text = self
            .layout
            .lines
            .iter()
            .map(line_text)
            .collect::<Vec<_>>()
            .join("\n");
        let text = text.trim_end().to_string();
        if text.is_empty() {
            self.message = Some("empty document".to_string());
        } else {
            self.copy_text(&text, "document");
        }
    }

    fn zoom_image(&mut self, delta: i16) {
        let next = (self.image_zoom as i16 + delta).clamp(50, 200) as u16;
        if next == self.image_zoom {
            self.message = Some(format!("image zoom {next}%"));
            return;
        }
        self.image_zoom = next;
        self.image_pan = 0;
        self.relayout();
        self.message = Some(format!("image zoom {next}%"));
    }

    fn pan_image(&mut self, delta: isize) {
        let viewport_end = self.scroll.saturating_add(self.viewport_height as usize);
        let max = self
            .layout
            .images
            .iter()
            .filter(|image| image.y + image.height as usize > self.scroll && image.y < viewport_end)
            .map(|image| image.width.saturating_sub(self.content_width) as usize)
            .max()
            .unwrap_or(0);
        if max == 0 {
            self.message = Some("no pannable image in view".to_string());
            return;
        }
        let next = (self.image_pan as isize + delta).clamp(0, max as isize) as u16;
        if next == self.image_pan {
            self.message = Some(format!("image pan {next}/{max}"));
            return;
        }
        self.image_pan = next;
        self.message = Some(format!("image pan {next}/{max}"));
    }

    fn copy_selection(&mut self) {
        let Some(text) = self.selection_text() else {
            self.selection = None;
            return;
        };
        match clipboard::copy(&text) {
            Ok(()) => {
                self.message = Some(format!("copied {} chars", text.chars().count()));
            }
            Err(error) => {
                self.message = Some(format!("copy failed: {error}"));
            }
        }
    }

    pub fn selection_text(&self) -> Option<String> {
        let selection = self.selection?;
        if selection.is_empty() {
            return None;
        }
        let (start, end) = selection.ordered();
        let mut lines = Vec::new();
        for index in start.line..=end.line {
            let Some(line) = self.layout.lines.get(index) else {
                break;
            };
            let (from, to) = selection.line_range(index)?;
            let text = line_text(line);
            let slice = slice_display_columns(&text, from, to);
            lines.push(slice.trim_end().to_string());
        }
        let text = lines.join("\n");
        if text.trim().is_empty() {
            None
        } else {
            Some(text)
        }
    }

    pub fn max_scroll(&self) -> usize {
        self.layout
            .lines
            .len()
            .saturating_sub(self.viewport_height as usize)
    }

    fn page(&self) -> usize {
        (self.viewport_height as usize).saturating_sub(1).max(1)
    }

    fn half_page(&self) -> usize {
        (self.viewport_height as usize / 2).max(1)
    }

    fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.min(self.max_scroll());
    }

    pub fn progress_percent(&self) -> u16 {
        let max = self.max_scroll();
        self.scroll
            .min(max)
            .saturating_mul(100)
            .checked_div(max)
            .unwrap_or(100) as u16
    }

    pub fn current_section(&self) -> Option<&str> {
        self.layout
            .outline
            .iter()
            .rev()
            .find(|entry| entry.line <= self.scroll)
            .map(|entry| entry.title.as_str())
    }

    pub fn pending(&self) -> usize {
        self.pending
    }

    pub fn start_search(&mut self) {
        self.selection = None;
        self.search_results = None;
        self.search = SearchState {
            prompt: true,
            case_sensitive: self.search.case_sensitive,
            whole_word: self.search.whole_word,
            regex: self.search.regex,
            workspace: self.search.workspace,
            ..SearchState::default()
        };
    }

    pub fn clear_search(&mut self) {
        self.search = SearchState {
            case_sensitive: self.search.case_sensitive,
            whole_word: self.search.whole_word,
            regex: self.search.regex,
            workspace: self.search.workspace,
            ..SearchState::default()
        };
        self.search_results = None;
    }

    pub fn confirm_search(&mut self) {
        if self.search.query.is_empty() {
            self.clear_search();
            return;
        }
        self.search.prompt = false;
        self.recompute_search();
        if self.search.matches.is_empty() {
            self.search.prompt = true;
            self.search.current = None;
            return;
        }
        let index = self.search.current.unwrap_or_else(|| self.nearest_match());
        self.search.current = Some(index);
        self.focus = Focus::Content;
        self.jump_to_match(index);
    }

    pub fn search_next(&mut self, forward: bool) {
        if self.search.matches.is_empty() {
            self.recompute_search();
        }
        let len = self.search.matches.len();
        if len == 0 {
            self.message = Some("no search matches".to_string());
            return;
        }
        let current = self.search.current.unwrap_or_else(|| self.nearest_match());
        let next = if forward {
            (current + 1) % len
        } else {
            (current + len - 1) % len
        };
        self.search.current = Some(next);
        self.focus = Focus::Content;
        self.jump_to_match(next);
    }

    fn nearest_match(&self) -> usize {
        self.search
            .matches
            .iter()
            .position(|item| item.line >= self.scroll)
            .unwrap_or(0)
    }

    fn jump_to_match(&mut self, index: usize) {
        if let Some(item) = self.search.matches.get(index) {
            self.scroll = item
                .line
                .saturating_sub((self.viewport_height as usize) / 3);
            self.clamp_scroll();
            self.sync_toc_selection();
        }
    }

    fn recompute_search(&mut self) {
        let query = self.search.query.clone();
        let prompt = self.search.prompt;
        let previous = self
            .search
            .current
            .and_then(|index| self.search.matches.get(index))
            .map(|item| (item.line, item.start));
        let matcher = if query.is_empty() {
            None
        } else {
            match SearchMatcher::build(
                &query,
                self.search.case_sensitive,
                self.search.whole_word,
                self.search.regex,
            ) {
                Ok(matcher) => Some(matcher),
                Err(error) => {
                    self.search.error = Some(error);
                    self.search.matches.clear();
                    self.search.current = None;
                    return;
                }
            }
        };
        self.search.error = None;
        let mut matches = Vec::new();
        if let Some(matcher) = matcher {
            for (line_index, line) in self.layout.lines.iter().enumerate() {
                let text = line_text(line);
                for (start, end) in matcher.find(&text) {
                    matches.push(SearchMatch {
                        line: line_index,
                        start,
                        end,
                    });
                }
            }
        }
        self.search.matches = matches;
        self.search.current = if prompt || self.search.matches.is_empty() {
            None
        } else {
            previous
                .and_then(|(line, start)| {
                    self.search
                        .matches
                        .iter()
                        .position(|item| item.line == line && item.start == start)
                })
                .or_else(|| Some(self.nearest_match()))
        };
    }

    pub fn open_search_results(&mut self) {
        if let Some(results) = &mut self.search_results {
            results.open = true;
            return;
        }
        if self.search.query.is_empty() {
            self.message = Some("search first with /".to_string());
            return;
        }
        if self.search.matches.is_empty() {
            self.recompute_search();
        }
        if self.search.matches.is_empty() {
            self.message = Some("no search matches".to_string());
            return;
        }
        let items: Vec<SearchResult> = self
            .search
            .matches
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let preview = self
                    .layout
                    .lines
                    .get(item.line)
                    .map(line_text)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                SearchResult {
                    path: self.doc.path.clone(),
                    display: self.source_label.clone(),
                    line: item.line,
                    preview,
                    match_index: Some(index),
                }
            })
            .collect();
        let selected = self
            .search
            .current
            .unwrap_or(0)
            .min(items.len().saturating_sub(1));
        self.search_results = Some(SearchResults {
            items,
            selected,
            scope: SearchScope::File,
            query: self.search.query.clone(),
            truncated: false,
            open: true,
        });
    }

    fn run_workspace_search(&mut self) {
        let query = self.search.query.clone();
        if query.is_empty() {
            self.clear_search();
            return;
        }
        let matcher = match SearchMatcher::build(
            &query,
            self.search.case_sensitive,
            self.search.whole_word,
            self.search.regex,
        ) {
            Ok(matcher) => matcher,
            Err(error) => {
                self.search.error = Some(error);
                return;
            }
        };
        let (mut items, truncated) = self.workspace_results(&matcher);
        if items.is_empty() {
            self.search.prompt = true;
            self.message = Some("no workspace matches".to_string());
            return;
        }
        items.sort_by(|a, b| a.display.cmp(&b.display).then_with(|| a.line.cmp(&b.line)));
        self.search.prompt = false;
        self.search.error = None;
        self.recompute_search();
        self.search_results = Some(SearchResults {
            items,
            selected: 0,
            scope: SearchScope::Workspace,
            query,
            truncated,
            open: true,
        });
        self.focus = Focus::Content;
    }

    fn workspace_results(&self, matcher: &SearchMatcher) -> (Vec<SearchResult>, bool) {
        if let Some(result) = self.ripgrep_results(matcher) {
            return result;
        }
        let root = &self.file_tree.root;
        let mut documents = self.file_tree.documents();
        if let Some(path) = &self.doc.path
            && is_document_path(path)
            && !path.starts_with(remote::cache_dir())
            && !documents.contains(path)
        {
            documents.push(path.clone());
        }
        let mut items = Vec::new();
        let mut truncated = false;
        'files: for path in documents {
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            for (line_index, line) in text.lines().enumerate() {
                for _ in matcher.find(line) {
                    if items.len() >= MAX_SEARCH_RESULTS {
                        truncated = true;
                        break 'files;
                    }
                    items.push(SearchResult {
                        path: Some(path.clone()),
                        display: quick_display(&path, root),
                        line: line_index,
                        preview: line.trim().to_string(),
                        match_index: None,
                    });
                }
            }
        }
        (items, truncated)
    }

    fn ripgrep_results(&self, matcher: &SearchMatcher) -> Option<(Vec<SearchResult>, bool)> {
        let root = &self.file_tree.root;
        let mut command = ProcessCommand::new("rg");
        command.args([
            "--vimgrep",
            "--color",
            "never",
            "--no-messages",
            "--max-count",
            "50",
        ]);
        match matcher {
            SearchMatcher::Literal {
                case_sensitive,
                whole_word,
                ..
            } => {
                let SearchMatcher::Literal { needle, .. } = matcher else {
                    unreachable!()
                };
                if !case_sensitive {
                    command.arg("-i");
                }
                if *whole_word {
                    command.arg("-w");
                }
                command.arg("-F").arg("-e").arg(needle);
            }
            SearchMatcher::Regex(_) => {
                let query = &self.search.query;
                if !self.search.case_sensitive {
                    command.arg("-i");
                }
                if self.search.whole_word {
                    command.arg("-w");
                }
                command.arg("-e").arg(query);
            }
        }
        for glob in ["*.md", "*.markdown", "*.mdown", "*.mkd", "*.txt"] {
            command.arg("-g").arg(glob);
        }
        command.arg(root);
        let output = command.output().ok()?;
        if !output.status.success() && output.status.code() != Some(1) {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut items = Vec::new();
        let mut truncated = false;
        for line in stdout.lines() {
            let mut parts = line.splitn(4, ':');
            let Some(path) = parts.next() else {
                continue;
            };
            let Some(line_number) = parts.next().and_then(|value| value.parse::<usize>().ok())
            else {
                continue;
            };
            let _column = parts.next();
            let preview = parts.next().unwrap_or("").trim().to_string();
            if items.len() >= MAX_SEARCH_RESULTS {
                truncated = true;
                break;
            }
            let path = PathBuf::from(path);
            let path = if path.is_absolute() {
                path
            } else {
                root.join(path)
            };
            items.push(SearchResult {
                display: quick_display(&path, root),
                path: Some(path),
                line: line_number.saturating_sub(1),
                preview,
                match_index: None,
            });
        }
        Some((items, truncated))
    }

    fn search_results_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                if let Some(results) = &mut self.search_results {
                    results.open = false;
                }
            }
            KeyCode::Enter => self.search_results_accept(),
            KeyCode::Char('j') | KeyCode::Down => self.search_results_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.search_results_move(-1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.search_results_move(10),
            KeyCode::PageUp | KeyCode::Char('b') => self.search_results_move(-10),
            KeyCode::Char('g') | KeyCode::Home => self.search_results_select(0),
            KeyCode::Char('G') | KeyCode::End => self.search_results_select(usize::MAX),
            KeyCode::Char('/') => {
                if let Some(results) = &mut self.search_results {
                    results.open = false;
                }
                self.start_search();
            }
            _ => {}
        }
        Action::None
    }

    fn search_results_move(&mut self, delta: isize) {
        let Some(results) = &mut self.search_results else {
            return;
        };
        if results.items.is_empty() {
            return;
        }
        results.selected =
            (results.selected as isize + delta).clamp(0, results.items.len() as isize - 1) as usize;
    }

    fn search_results_select(&mut self, index: usize) {
        let Some(results) = &mut self.search_results else {
            return;
        };
        if results.items.is_empty() {
            return;
        }
        results.selected = index.min(results.items.len() - 1);
    }

    fn search_results_click(&self, column: u16, row: u16) -> Option<usize> {
        let results = self.search_results.as_ref()?;
        if !results.open {
            return None;
        }
        let list = ui::search_results_list_rect(self.terminal_area());
        if list.height == 0 || !point_in(list, column, row) {
            return None;
        }
        let offset = ui::list_offset(results.selected, results.items.len(), list.height as usize);
        let index = offset + row.saturating_sub(list.y) as usize;
        (index < results.items.len()).then_some(index)
    }

    fn search_results_accept(&mut self) {
        let Some(results) = self.search_results.as_ref() else {
            return;
        };
        let Some(item) = results.items.get(results.selected).cloned() else {
            return;
        };
        let scope = results.scope;
        let query = results.query.clone();
        if let Some(results) = &mut self.search_results {
            results.open = false;
        }
        match scope {
            SearchScope::File => {
                if let Some(index) = item.match_index
                    && index < self.search.matches.len()
                {
                    self.search.current = Some(index);
                    self.focus = Focus::Content;
                    self.jump_to_match(index);
                }
            }
            SearchScope::Workspace => self.jump_to_workspace_result(item, &query),
        }
    }

    fn jump_to_workspace_result(&mut self, item: SearchResult, query: &str) {
        let case_sensitive = self.search.case_sensitive;
        let whole_word = self.search.whole_word;
        let regex = self.search.regex;
        let Some(path) = item.path.clone() else {
            return;
        };
        if self.doc.path.as_deref() != Some(path.as_path()) {
            self.navigate_to(path.clone(), None);
            if self.doc.path.as_deref() != Some(path.as_path()) {
                return;
            }
        }
        self.search = SearchState {
            query: query.to_string(),
            prompt: false,
            case_sensitive,
            whole_word,
            regex,
            workspace: true,
            ..SearchState::default()
        };
        self.recompute_search();
        let target = find_layout_line(&self.layout.lines, &item.preview)
            .or_else(|| self.search.matches.first().map(|matched| matched.line));
        if let Some(line) = target {
            self.scroll = line.saturating_sub((self.viewport_height as usize) / 3);
            self.clamp_scroll();
            self.search.current = self
                .search
                .matches
                .iter()
                .position(|matched| matched.line == line);
        }
        self.focus = Focus::Content;
        self.message = Some(format!("{}:{}", item.display, item.line + 1));
    }

    pub fn toggle_explorer(&mut self) {
        self.explorer_open = !self.explorer_open;
        if self.explorer_open {
            self.focus = Focus::Explorer;
            self.file_tree.refresh();
        } else if self.focus == Focus::Explorer {
            self.focus = Focus::Content;
        }
        let width = self.desired_content_width(self.terminal_width);
        self.set_content_width(width);
    }

    pub fn toggle_toc(&mut self) {
        self.toc_open = !self.toc_open;
        if self.toc_open {
            self.toc_selected = self.current_heading_index().unwrap_or(0);
            self.focus = Focus::Toc;
        } else if self.focus == Focus::Toc {
            self.focus = Focus::Content;
        }
        let width = self.desired_content_width(self.terminal_width);
        self.set_content_width(width);
    }

    fn current_heading_index(&self) -> Option<usize> {
        self.layout
            .outline
            .iter()
            .rposition(|entry| entry.line <= self.scroll)
    }

    fn toc_parents(&self) -> Vec<Option<usize>> {
        let mut parents = vec![None; self.layout.outline.len()];
        let mut stack: Vec<usize> = Vec::new();
        for (index, entry) in self.layout.outline.iter().enumerate() {
            while let Some(&parent) = stack.last() {
                if self.layout.outline[parent].level >= entry.level {
                    stack.pop();
                } else {
                    break;
                }
            }
            parents[index] = stack.last().copied();
            stack.push(index);
        }
        parents
    }

    pub fn toc_has_children(&self, index: usize) -> bool {
        self.layout
            .outline
            .get(index + 1)
            .is_some_and(|next| next.level > self.layout.outline[index].level)
    }

    pub fn toc_visible(&self) -> Vec<usize> {
        let outline = &self.layout.outline;
        if outline.is_empty() {
            return Vec::new();
        }
        let max_level = self.toc_max_level;
        let filter = self.toc_filter.trim().to_lowercase();
        if !filter.is_empty() {
            let parents = self.toc_parents();
            let mut include = HashSet::new();
            for (index, entry) in outline.iter().enumerate() {
                if max_level != 0 && entry.level > max_level {
                    continue;
                }
                if !entry.title.to_lowercase().contains(&filter) {
                    continue;
                }
                include.insert(index);
                let mut parent = parents[index];
                while let Some(index) = parent {
                    include.insert(index);
                    parent = parents[index];
                }
            }
            return (0..outline.len())
                .filter(|index| {
                    include.contains(index)
                        && (max_level == 0 || outline[*index].level <= max_level)
                })
                .collect();
        }

        let mut visible = Vec::new();
        let mut skip_above = 0u8;
        for (index, entry) in outline.iter().enumerate() {
            if skip_above != 0 && entry.level > skip_above {
                continue;
            }
            skip_above = 0;
            if max_level != 0 && entry.level > max_level {
                skip_above = entry.level;
                continue;
            }
            visible.push(index);
            if self.toc_collapsed.contains(&index) {
                skip_above = entry.level;
            }
        }
        visible
    }

    fn normalize_toc_selection(&mut self) {
        let visible = self.toc_visible();
        if visible.is_empty() {
            return;
        }
        if !visible.contains(&self.toc_selected) {
            let selected = self.toc_selected;
            self.toc_selected = visible
                .iter()
                .copied()
                .min_by_key(|index| index.abs_diff(selected))
                .unwrap_or(visible[0]);
        }
    }

    fn reveal_toc_ancestors(&mut self, index: usize) {
        let parents = self.toc_parents();
        let mut parent = parents.get(index).copied().flatten();
        while let Some(current) = parent {
            self.toc_collapsed.remove(&current);
            parent = parents.get(current).copied().flatten();
        }
    }

    fn sync_toc_selection(&mut self) {
        if let Some(index) = self.current_heading_index() {
            self.reveal_toc_ancestors(index);
            self.toc_selected = index;
            self.normalize_toc_selection();
        }
    }

    fn toc_collapse_selected(&mut self) {
        if self.layout.outline.is_empty() {
            return;
        }
        self.normalize_toc_selection();
        let index = self.toc_selected;
        if self.toc_has_children(index) && !self.toc_collapsed.contains(&index) {
            self.toc_collapsed.insert(index);
            self.normalize_toc_selection();
            self.message = Some("TOC collapsed".to_string());
        } else {
            let parents = self.toc_parents();
            if let Some(parent) = parents.get(index).copied().flatten() {
                self.toc_selected = parent;
            }
        }
    }

    fn toc_expand_selected(&mut self) {
        if self.layout.outline.is_empty() {
            return;
        }
        self.normalize_toc_selection();
        let index = self.toc_selected;
        if self.toc_collapsed.remove(&index) {
            self.message = Some("TOC expanded".to_string());
            return;
        }
        if self.toc_has_children(index) {
            let visible = self.toc_visible();
            if let Some(position) = visible.iter().position(|entry| *entry == index)
                && let Some(next) = visible.get(position + 1)
            {
                self.toc_selected = *next;
            }
        }
    }

    fn toc_cycle_depth(&mut self) {
        self.toc_max_level = match self.toc_max_level {
            0 => 3,
            3 => 2,
            _ => 0,
        };
        self.normalize_toc_selection();
        self.message = Some(match self.toc_max_level {
            0 => "TOC depth: all".to_string(),
            level => format!("TOC depth: H{level}"),
        });
    }

    fn start_tree_filter(&mut self) {
        self.selection = None;
        self.focus = Focus::Explorer;
        self.tree_filter_prompt = true;
    }

    fn tree_filter_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => return Action::Quit,
                KeyCode::Char('u') => self.file_tree.clear_filter(),
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Esc => {
                self.file_tree.clear_filter();
                self.tree_filter_prompt = false;
            }
            KeyCode::Enter => self.tree_filter_prompt = false,
            KeyCode::Backspace => {
                let mut filter = self.file_tree.filter.clone();
                filter.pop();
                self.file_tree.set_filter(&filter);
            }
            KeyCode::Char(ch) => {
                let mut filter = self.file_tree.filter.clone();
                filter.push(ch);
                self.file_tree.set_filter(&filter);
            }
            _ => {}
        }
        Action::None
    }

    fn toggle_hidden_files(&mut self) {
        self.file_tree.show_hidden = !self.file_tree.show_hidden;
        self.file_tree.refresh();
        self.message = Some(if self.file_tree.show_hidden {
            "hidden files: shown".to_string()
        } else {
            "hidden files: hidden".to_string()
        });
    }

    fn refresh_file_tree(&mut self) {
        self.file_tree.refresh();
        self.message = Some("file tree refreshed".to_string());
    }

    fn start_toc_filter(&mut self) {
        self.selection = None;
        self.focus = Focus::Toc;
        self.toc_filter_prompt = true;
        self.normalize_toc_selection();
    }

    fn toc_filter_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => return Action::Quit,
                KeyCode::Char('u') => {
                    self.toc_filter.clear();
                    self.normalize_toc_selection();
                }
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Esc => {
                self.toc_filter.clear();
                self.toc_filter_prompt = false;
                self.normalize_toc_selection();
            }
            KeyCode::Enter => self.toc_filter_prompt = false,
            KeyCode::Backspace => {
                self.toc_filter.pop();
                self.normalize_toc_selection();
            }
            KeyCode::Char(ch) => {
                self.toc_filter.push(ch);
                self.normalize_toc_selection();
            }
            _ => {}
        }
        Action::None
    }

    pub fn toc_move(&mut self, delta: isize) {
        let visible = self.toc_visible();
        if visible.is_empty() {
            return;
        }
        let position = visible
            .iter()
            .position(|index| *index == self.toc_selected)
            .unwrap_or(0);
        let next = (position as isize + delta).clamp(0, visible.len() as isize - 1) as usize;
        self.toc_selected = visible[next];
    }

    pub fn toc_select(&mut self, first: bool) {
        let visible = self.toc_visible();
        if visible.is_empty() {
            return;
        }
        self.toc_selected = if first {
            visible[0]
        } else {
            *visible.last().unwrap_or(&visible[0])
        };
    }

    pub fn toc_jump(&mut self) {
        let Some(entry) = self.layout.outline.get(self.toc_selected).cloned() else {
            return;
        };
        let before = self.location();
        self.scroll = entry.line;
        self.clamp_scroll();
        self.message = Some(format!("H{} · {}", entry.level, entry.title));
        self.remember_before(before);
    }

    fn current_book(&self) -> Option<mdbook::Book> {
        self.doc.path.as_deref().and_then(mdbook::detect)
    }

    fn jump_chapter(&mut self, forward: bool) {
        let Some(path) = self.doc.path.clone() else {
            self.message = Some("no document path".to_string());
            return;
        };
        let Some(book) = mdbook::detect(&path) else {
            self.message = Some("not inside a mdBook".to_string());
            return;
        };
        let Some(index) = book.chapter_index(&path) else {
            self.message = Some("current file is not a SUMMARY chapter".to_string());
            return;
        };
        let target = if forward {
            book.chapters.get(index + 1)
        } else {
            index
                .checked_sub(1)
                .and_then(|prev| book.chapters.get(prev))
        };
        let Some(chapter) = target else {
            self.message = Some(if forward {
                "last chapter".to_string()
            } else {
                "first chapter".to_string()
            });
            return;
        };
        let path = chapter.path.clone();
        if !path.is_file() {
            self.message = Some(format!("chapter missing: {}", path.display()));
            return;
        }
        self.navigate_to(path, None);
    }

    fn jump_heading(&mut self, forward: bool) {
        let target = if forward {
            self.layout
                .outline
                .iter()
                .find(|entry| entry.line > self.scroll)
        } else {
            self.layout
                .outline
                .iter()
                .rev()
                .find(|entry| entry.line < self.scroll)
        };
        if let Some(entry) = target {
            self.scroll = entry.line;
            self.message = Some(format!("H{} · {}", entry.level, entry.title));
            self.clamp_scroll();
            self.sync_toc_selection();
        }
    }

    fn reload(&mut self) {
        let Some(path) = self.doc.path.clone() else {
            self.message = Some("this document cannot be reloaded".to_string());
            return;
        };
        match self.load_path(&path) {
            Ok(()) => self.message = Some("reloaded".to_string()),
            Err(error) => self.message = Some(format!("reload failed: {error:#}")),
        }
    }

    fn open_document(&mut self, path: PathBuf) {
        self.navigate_to(path, None);
    }

    fn navigate_to(&mut self, path: PathBuf, fragment: Option<String>) {
        let before = self.location();
        if self.doc.path.as_deref() == Some(path.as_path()) {
            if let Some(fragment) = fragment.as_deref() {
                if self.apply_anchor(fragment) {
                    self.remember_before(before);
                }
            } else {
                self.scroll = 0;
                self.clamp_scroll();
                self.toc_selected = 0;
                self.focus = Focus::Content;
                self.selection = None;
                self.remember_before(before);
            }
            return;
        }
        match self.load_path(&path) {
            Ok(()) => {
                self.focus = Focus::Content;
                self.selection = None;
                if let Some(fragment) = fragment.as_deref() {
                    self.apply_anchor(fragment);
                }
                self.remember_before(before);
            }
            Err(error) => self.message = Some(format!("open failed: {error:#}")),
        }
    }

    fn location(&self) -> HistoryLocation {
        HistoryLocation {
            path: self.doc.path.clone(),
            scroll: self.scroll,
        }
    }

    fn remember_before(&mut self, before: HistoryLocation) {
        if before != self.location() {
            self.history_back.push(before);
            self.history_forward.clear();
        }
    }

    fn go_back(&mut self) {
        let Some(target) = self.history_back.pop() else {
            self.message = Some("no previous location".to_string());
            return;
        };
        let current = self.location();
        match self.restore_location(&target) {
            Ok(()) => {
                self.history_forward.push(current);
                self.message = Some(format!("back: {}", self.source_label));
            }
            Err(error) => {
                self.history_back.push(target);
                self.message = Some(format!("back failed: {error:#}"));
            }
        }
    }

    fn go_forward(&mut self) {
        let Some(target) = self.history_forward.pop() else {
            self.message = Some("no next location".to_string());
            return;
        };
        let current = self.location();
        match self.restore_location(&target) {
            Ok(()) => {
                self.history_back.push(current);
                self.message = Some(format!("forward: {}", self.source_label));
            }
            Err(error) => {
                self.history_forward.push(target);
                self.message = Some(format!("forward failed: {error:#}"));
            }
        }
    }

    fn restore_location(&mut self, target: &HistoryLocation) -> Result<()> {
        if self.doc.path != target.path {
            match target.path.clone() {
                Some(path) => self.load_path(&path)?,
                None => {
                    let Some(raw) = self.stdin_text.clone() else {
                        anyhow::bail!("history entry has no file");
                    };
                    self.load_stdin_text(&raw)?;
                }
            }
        }
        self.scroll = target.scroll;
        self.clamp_scroll();
        self.toc_selected = self.current_heading_index().unwrap_or(0);
        self.focus = Focus::Content;
        self.selection = None;
        self.link_picker = None;
        Ok(())
    }

    fn apply_anchor(&mut self, fragment: &str) -> bool {
        let Some(index) = links::anchor_index(&self.layout.outline, fragment) else {
            self.message = Some(format!("heading not found: #{fragment}"));
            return false;
        };
        let entry = &self.layout.outline[index];
        let (line, level, title) = (entry.line, entry.level, entry.title.clone());
        self.scroll = line;
        self.clamp_scroll();
        self.toc_selected = index;
        self.focus = Focus::Content;
        self.selection = None;
        self.message = Some(format!("H{level} · {title}"));
        true
    }

    fn jump_anchor(&mut self, fragment: &str) {
        let before = self.location();
        if self.apply_anchor(fragment) {
            self.remember_before(before);
        }
    }

    pub fn set_source_alias(&mut self, label: String) {
        if let Some(path) = self.doc.path.clone() {
            self.source_aliases.insert(path.clone(), label.clone());
            self.state.note_remote_alias(&path, &label);
            self.state.save();
        }
        self.source_label = label;
    }

    pub fn record_recent(&self) {
        if let Some(path) = &self.doc.path {
            recent::touch(path);
        }
    }

    fn remote_base(&self) -> Option<String> {
        let path = self.doc.path.as_ref()?;
        self.source_aliases.get(path).cloned()
    }

    fn open_link(&mut self, target: &str) {
        self.focus = Focus::Content;
        self.selection = None;
        let target = target.trim();
        if target.is_empty() {
            self.message = Some("empty link".to_string());
            return;
        }
        if !target.starts_with('#')
            && let Some(base) = self.remote_base()
            && links::scheme(target).is_none()
        {
            let url = remote::join_url(&base, target);
            self.open_external(&url);
            return;
        }
        if let Some(scheme) = links::scheme(target) {
            match scheme.to_ascii_lowercase().as_str() {
                "http" | "https" | "mailto" => self.open_external(target),
                "file" => {
                    let (url, fragment) = links::split_fragment(target);
                    let path = PathBuf::from(links::file_url_path(url));
                    self.navigate_local(path, fragment.map(str::to_string));
                }
                other => {
                    self.message = Some(format!("unsupported link scheme: {other}"));
                }
            }
            return;
        }

        let (raw_path, fragment) = links::split_fragment(target);
        let path_part = raw_path.split('?').next().unwrap_or(raw_path);
        let path_part = links::percent_decode(path_part);
        if path_part.trim().is_empty() {
            if let Some(fragment) = fragment {
                self.jump_anchor(fragment);
            } else {
                self.message = Some("empty link".to_string());
            }
            return;
        }
        let path = PathBuf::from(path_part);
        let path = if path.is_absolute() {
            path
        } else {
            self.document_dir().join(path)
        };
        self.navigate_local(path, fragment.map(str::to_string));
    }

    fn navigate_local(&mut self, path: PathBuf, fragment: Option<String>) {
        let path = fs::canonicalize(&path).unwrap_or(path);
        let path = if path.is_dir() {
            let mut found = None;
            for name in ["README.md", "readme.md", "index.md"] {
                let candidate = path.join(name);
                if candidate.is_file() {
                    found = Some(candidate);
                    break;
                }
            }
            let Some(candidate) = found else {
                self.message = Some(format!("link points to a directory: {}", path.display()));
                return;
            };
            candidate
        } else {
            path
        };
        if !path.exists() {
            self.message = Some(format!("link target not found: {}", path.display()));
            return;
        }
        if is_document_path(&path) {
            self.navigate_to(path, fragment);
        } else {
            match links::open_path(&path) {
                Ok(()) => self.message = Some(format!("opened {}", path.display())),
                Err(error) => self.message = Some(format!("open failed: {error}")),
            }
        }
    }

    fn open_external(&mut self, target: &str) {
        match links::open_external(target) {
            Ok(()) => self.message = Some(format!("opened {target}")),
            Err(error) => self.message = Some(format!("open failed: {error}")),
        }
    }

    fn document_dir(&self) -> PathBuf {
        self.doc
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn link_at(&self, line: usize, column: u16) -> Option<String> {
        self.layout
            .links
            .iter()
            .find(|link| link.line == line && column >= link.start && column < link.end)
            .map(|link| link.destination.clone())
    }

    fn open_link_picker(&mut self) {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut items: Vec<LinkItem> = Vec::new();
        for link in &self.layout.links {
            if let Some(index) = seen.get(&link.destination) {
                if link.label.len() > items[*index].label.len() {
                    items[*index].label = link.label.clone();
                }
            } else {
                seen.insert(link.destination.clone(), items.len());
                items.push(LinkItem {
                    target: link.destination.clone(),
                    label: link.label.clone(),
                });
            }
        }
        if items.is_empty() {
            self.message = Some("no links in document".to_string());
            return;
        }
        self.palette = None;
        self.selection = None;
        self.link_picker = Some(LinkPicker { items, selected: 0 });
    }

    fn link_picker_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.link_picker = None,
            KeyCode::Char('j') | KeyCode::Down => self.link_picker_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.link_picker_move(-1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.link_picker_move(10),
            KeyCode::PageUp | KeyCode::Char('b') => self.link_picker_move(-10),
            KeyCode::Char('g') | KeyCode::Home => self.link_picker_select(0),
            KeyCode::Char('G') | KeyCode::End => self.link_picker_select(usize::MAX),
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                let target = self
                    .link_picker
                    .as_ref()
                    .and_then(|picker| picker.items.get(picker.selected))
                    .map(|item| item.target.clone());
                if let Some(target) = target {
                    self.copy_link_target(&target);
                }
            }
            KeyCode::Enter => {
                let target = self
                    .link_picker
                    .as_ref()
                    .and_then(|picker| picker.items.get(picker.selected))
                    .map(|item| item.target.clone());
                self.link_picker = None;
                if let Some(target) = target {
                    self.open_link(&target);
                }
            }
            _ => {}
        }
        Action::None
    }

    fn link_picker_move(&mut self, delta: isize) {
        let Some(picker) = &mut self.link_picker else {
            return;
        };
        if picker.items.is_empty() {
            return;
        }
        picker.selected =
            (picker.selected as isize + delta).clamp(0, picker.items.len() as isize - 1) as usize;
    }

    fn link_picker_select(&mut self, index: usize) {
        let Some(picker) = &mut self.link_picker else {
            return;
        };
        if picker.items.is_empty() {
            return;
        }
        picker.selected = index.min(picker.items.len() - 1);
    }

    fn bookmarkable_current(&self) -> Option<PathBuf> {
        let path = self.doc.path.clone()?;
        if path.starts_with(remote::cache_dir()) || self.source_aliases.contains_key(&path) {
            None
        } else {
            Some(path)
        }
    }

    pub fn current_bookmarks(&self) -> Vec<Bookmark> {
        let Some(path) = self.bookmarkable_current() else {
            return Vec::new();
        };
        self.state
            .file_state(&path)
            .map(|saved| saved.bookmarks.clone())
            .unwrap_or_default()
    }

    pub fn bookmarked_files(&self) -> Vec<PathBuf> {
        self.state.file_bookmarks.clone()
    }

    fn toggle_document_bookmark(&mut self) {
        let Some(path) = self.bookmarkable_current() else {
            self.message = Some("bookmarks need a local file".to_string());
            return;
        };
        let line = self.scroll;
        let label = self
            .current_section()
            .map(str::to_string)
            .unwrap_or_else(|| "bookmark".to_string());
        let saved = self.state.file_state_mut(&path);
        if let Some(index) = saved.bookmarks.iter().position(|item| item.line == line) {
            saved.bookmarks.remove(index);
            self.message = Some("bookmark removed".to_string());
        } else {
            saved.bookmarks.push(Bookmark {
                line,
                label: format!("{label} · L{}", line + 1),
            });
            saved.bookmarks.sort_by_key(|item| item.line);
            self.message = Some("bookmark added".to_string());
        }
        self.state.last_file = Some(path);
        self.state.save();
    }

    fn toggle_file_bookmark(&mut self) {
        let Some(path) = self.bookmarkable_current() else {
            self.message = Some("bookmarks need a local file".to_string());
            return;
        };
        if let Some(index) = self
            .state
            .file_bookmarks
            .iter()
            .position(|item| item == &path)
        {
            self.state.file_bookmarks.remove(index);
            self.message = Some("file bookmark removed".to_string());
        } else {
            self.state.file_bookmarks.push(path);
            self.state.file_bookmarks.sort();
            self.message = Some("file bookmark added".to_string());
        }
        self.state.save();
    }

    fn open_document_bookmarks(&mut self) {
        if self.current_bookmarks().is_empty() {
            self.message = Some("no document bookmarks".to_string());
            return;
        }
        self.palette = None;
        self.link_picker = None;
        self.quick_open = None;
        self.selection = None;
        self.bookmark_picker = Some(BookmarkPicker {
            kind: BookmarkKind::Document,
            selected: 0,
            query: String::new(),
            search_prompt: false,
            rename: None,
        });
    }

    fn open_file_bookmarks(&mut self) {
        if self.state.file_bookmarks.is_empty() {
            self.message = Some("no file bookmarks".to_string());
            return;
        }
        self.palette = None;
        self.link_picker = None;
        self.quick_open = None;
        self.selection = None;
        self.bookmark_picker = Some(BookmarkPicker {
            kind: BookmarkKind::Files,
            selected: 0,
            query: String::new(),
            search_prompt: false,
            rename: None,
        });
    }

    fn bookmark_picker_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        let rename = self
            .bookmark_picker
            .as_ref()
            .is_some_and(|picker| picker.rename.is_some());
        if rename {
            match key.code {
                KeyCode::Esc => {
                    if let Some(picker) = &mut self.bookmark_picker {
                        picker.rename = None;
                    }
                }
                KeyCode::Enter => self.commit_bookmark_rename(),
                KeyCode::Backspace => {
                    if let Some(picker) = &mut self.bookmark_picker
                        && let Some(text) = &mut picker.rename
                    {
                        text.pop();
                    }
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(picker) = &mut self.bookmark_picker
                        && let Some(text) = &mut picker.rename
                    {
                        text.clear();
                    }
                }
                KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if let Some(picker) = &mut self.bookmark_picker
                        && let Some(text) = &mut picker.rename
                    {
                        text.push(ch);
                    }
                }
                _ => {}
            }
            return Action::None;
        }
        let searching = self
            .bookmark_picker
            .as_ref()
            .is_some_and(|picker| picker.search_prompt);
        if searching {
            match key.code {
                KeyCode::Esc => {
                    if let Some(picker) = &mut self.bookmark_picker {
                        picker.query.clear();
                        picker.search_prompt = false;
                        picker.selected = 0;
                    }
                }
                KeyCode::Enter => {
                    if let Some(picker) = &mut self.bookmark_picker {
                        picker.search_prompt = false;
                    }
                }
                KeyCode::Backspace => {
                    if let Some(picker) = &mut self.bookmark_picker {
                        picker.query.pop();
                        picker.selected = 0;
                    }
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(picker) = &mut self.bookmark_picker {
                        picker.query.clear();
                        picker.selected = 0;
                    }
                }
                KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if let Some(picker) = &mut self.bookmark_picker {
                        picker.query.push(ch);
                        picker.selected = 0;
                    }
                }
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.bookmark_picker = None,
            KeyCode::Enter => self.bookmark_picker_accept(),
            KeyCode::Char('j') | KeyCode::Down => self.bookmark_picker_move(1),
            KeyCode::Char('k') | KeyCode::Up => self.bookmark_picker_move(-1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.bookmark_picker_move(10),
            KeyCode::PageUp | KeyCode::Char('b') => self.bookmark_picker_move(-10),
            KeyCode::Char('g') | KeyCode::Home => self.bookmark_picker_select(0),
            KeyCode::Char('G') | KeyCode::End => self.bookmark_picker_select(usize::MAX),
            KeyCode::Char('d') | KeyCode::Delete => self.bookmark_picker_delete(),
            KeyCode::Char('/') => {
                if let Some(picker) = &mut self.bookmark_picker {
                    picker.search_prompt = true;
                }
            }
            KeyCode::Char('r') => self.begin_bookmark_rename(),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(picker) = &mut self.bookmark_picker {
                    picker.query.clear();
                    picker.selected = 0;
                }
            }
            _ => {}
        }
        Action::None
    }

    pub fn filtered_bookmark_indices(&self) -> Vec<usize> {
        let Some(picker) = &self.bookmark_picker else {
            return Vec::new();
        };
        let query = picker.query.to_lowercase();
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
        match picker.kind {
            BookmarkKind::Document => self
                .current_bookmarks()
                .iter()
                .enumerate()
                .filter(|(_, item)| matches(&item.label) || matches(&format!("L{}", item.line + 1)))
                .map(|(index, _)| index)
                .collect(),
            BookmarkKind::Files => self
                .bookmarked_files()
                .iter()
                .enumerate()
                .filter(|(_, path)| {
                    matches(&path.to_string_lossy())
                        || path
                            .file_name()
                            .is_some_and(|name| matches(&name.to_string_lossy()))
                })
                .map(|(index, _)| index)
                .collect(),
        }
    }

    fn bookmark_total_count(&self) -> usize {
        match self.bookmark_picker.as_ref().map(|picker| picker.kind) {
            Some(BookmarkKind::Document) => self.current_bookmarks().len(),
            Some(BookmarkKind::Files) => self.state.file_bookmarks.len(),
            None => 0,
        }
    }

    fn begin_bookmark_rename(&mut self) {
        let Some(picker) = &self.bookmark_picker else {
            return;
        };
        if picker.kind != BookmarkKind::Document {
            self.message = Some("rename applies to document bookmarks".to_string());
            return;
        }
        let filtered = self.filtered_bookmark_indices();
        let Some(index) = filtered.get(picker.selected).copied() else {
            return;
        };
        let Some(item) = self.current_bookmarks().get(index).cloned() else {
            return;
        };
        if let Some(picker) = &mut self.bookmark_picker {
            picker.rename = Some(item.label);
        }
    }

    fn commit_bookmark_rename(&mut self) {
        let Some(picker) = &self.bookmark_picker else {
            return;
        };
        let Some(name) = picker.rename.clone() else {
            return;
        };
        let name = name.trim().to_string();
        if name.is_empty() {
            self.message = Some("bookmark name cannot be empty".to_string());
            return;
        }
        let filtered = self.filtered_bookmark_indices();
        let Some(index) = filtered.get(picker.selected).copied() else {
            return;
        };
        let Some(path) = self.bookmarkable_current() else {
            return;
        };
        let saved = self.state.file_state_mut(&path);
        if let Some(item) = saved.bookmarks.get_mut(index) {
            item.label = name.clone();
            self.state.save();
            self.message = Some(format!("bookmark renamed: {name}"));
        }
        if let Some(picker) = &mut self.bookmark_picker {
            picker.rename = None;
        }
    }

    fn bookmark_count(&self) -> usize {
        self.filtered_bookmark_indices().len()
    }

    fn bookmark_picker_move(&mut self, delta: isize) {
        let count = self.bookmark_count();
        let Some(picker) = &mut self.bookmark_picker else {
            return;
        };
        if count == 0 {
            return;
        }
        picker.selected = (picker.selected as isize + delta).clamp(0, count as isize - 1) as usize;
    }

    fn bookmark_picker_select(&mut self, index: usize) {
        let count = self.bookmark_count();
        let Some(picker) = &mut self.bookmark_picker else {
            return;
        };
        if count == 0 {
            return;
        }
        picker.selected = index.min(count - 1);
    }

    fn bookmark_picker_accept(&mut self) {
        let Some(picker) = self.bookmark_picker.take() else {
            return;
        };
        let filtered = self.filtered_bookmark_indices();
        let Some(index) = filtered.get(picker.selected).copied() else {
            return;
        };
        match picker.kind {
            BookmarkKind::Document => {
                let Some(item) = self.current_bookmarks().get(index).cloned() else {
                    return;
                };
                self.scroll = item.line;
                self.clamp_scroll();
                self.sync_toc_selection();
                self.focus = Focus::Content;
                self.message = Some(format!("bookmark · {}", item.label));
            }
            BookmarkKind::Files => {
                let Some(path) = self.state.file_bookmarks.get(index).cloned() else {
                    return;
                };
                self.navigate_to(path, None);
            }
        }
    }

    fn bookmark_picker_delete(&mut self) {
        let Some(picker) = self.bookmark_picker.as_ref().map(|picker| picker.kind) else {
            return;
        };
        let selected = self
            .bookmark_picker
            .as_ref()
            .map(|picker| picker.selected)
            .unwrap_or(0);
        let filtered = self.filtered_bookmark_indices();
        let Some(index) = filtered.get(selected).copied() else {
            return;
        };
        match picker {
            BookmarkKind::Document => {
                let Some(path) = self.bookmarkable_current() else {
                    return;
                };
                let saved = self.state.file_state_mut(&path);
                if index < saved.bookmarks.len() {
                    saved.bookmarks.remove(index);
                    self.state.save();
                }
            }
            BookmarkKind::Files => {
                if index < self.state.file_bookmarks.len() {
                    self.state.file_bookmarks.remove(index);
                    self.state.save();
                }
            }
        }
        let total = self.bookmark_total_count();
        let count = self.bookmark_count();
        if total == 0 {
            self.bookmark_picker = None;
            self.message = Some("bookmarks empty".to_string());
        } else if let Some(picker) = &mut self.bookmark_picker {
            picker.selected = picker.selected.min(count.saturating_sub(1));
        }
    }

    pub fn open_quick_open(&mut self) {
        let root = self.file_tree.root.clone();
        let book = self.current_book();
        let chapter_display = |path: &Path| {
            let relative = self.display_target(path, &root);
            book.as_ref()
                .and_then(|book| {
                    book.chapter_index(path)
                        .map(|index| book.chapters[index].title.clone())
                })
                .map(|title| format!("{title}  ·  {relative}"))
                .unwrap_or(relative)
        };
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::new();
        for path in recent::load() {
            if seen.insert(path.clone()) {
                let display = chapter_display(&path);
                items.push(QuickFile {
                    display,
                    path,
                    recent: true,
                });
            }
        }
        if let Some(book) = &book {
            for chapter in &book.chapters {
                let path = fs::canonicalize(&chapter.path).unwrap_or_else(|_| chapter.path.clone());
                if !path.is_file() || !seen.insert(path.clone()) {
                    continue;
                }
                let relative = self.display_target(&path, &root);
                items.push(QuickFile {
                    display: format!("{}  ·  {relative}", chapter.title),
                    path,
                    recent: false,
                });
            }
        }
        for path in self.file_tree.documents() {
            if seen.insert(path.clone()) {
                items.push(QuickFile {
                    display: self.display_target(&path, &root),
                    path,
                    recent: false,
                });
            }
        }
        if items.is_empty() {
            self.message = Some(format!("no Markdown files under {}", root.display()));
            return;
        }
        self.palette = None;
        self.link_picker = None;
        self.selection = None;
        self.quick_open = Some(QuickOpen {
            filtered: (0..items.len()).collect(),
            items,
            selected: 0,
            query: String::new(),
            recent_only: false,
            tabs_only: false,
        });
    }

    pub fn open_recent_files(&mut self) {
        let root = self.file_tree.root.clone();
        let items: Vec<QuickFile> = recent::load()
            .into_iter()
            .map(|path| QuickFile {
                display: self.display_target(&path, &root),
                path,
                recent: true,
            })
            .collect();
        if items.is_empty() {
            self.message = Some("no recent files".to_string());
            return;
        }
        self.palette = None;
        self.link_picker = None;
        self.selection = None;
        self.quick_open = Some(QuickOpen {
            filtered: (0..items.len()).collect(),
            items,
            selected: 0,
            query: String::new(),
            recent_only: true,
            tabs_only: false,
        });
    }

    pub fn open_tabs(&mut self) {
        let root = self.file_tree.root.clone();
        let current = self.doc.path.clone();
        let items: Vec<QuickFile> = self
            .state
            .open_files
            .iter()
            .filter(|path| path.is_file())
            .map(|path| {
                let mut display = self.display_target(path, &root);
                if current.as_deref() == Some(path.as_path()) {
                    display.push_str("  (current)");
                }
                QuickFile {
                    display,
                    path: path.clone(),
                    recent: false,
                }
            })
            .collect();
        if items.is_empty() {
            self.message = Some("no open tabs".to_string());
            return;
        }
        self.palette = None;
        self.link_picker = None;
        self.selection = None;
        self.quick_open = Some(QuickOpen {
            filtered: (0..items.len()).collect(),
            items,
            selected: 0,
            query: String::new(),
            recent_only: false,
            tabs_only: true,
        });
    }

    fn switch_tab(&mut self, path: PathBuf) {
        if self.doc.path.as_deref() == Some(path.as_path()) {
            self.quick_open = None;
            self.focus = Focus::Content;
            return;
        }
        match self.load_path(&path) {
            Ok(()) => {
                self.focus = Focus::Content;
                self.message = Some(format!("tab: {}", self.source_label));
            }
            Err(error) => self.message = Some(format!("tab failed: {error:#}")),
        }
    }

    fn close_tab(&mut self) {
        let Some(current) = self.doc.path.clone() else {
            self.message = Some("this tab has no file".to_string());
            return;
        };
        let tabs = self.tab_paths();
        if tabs.len() <= 1 {
            self.message = Some("last tab".to_string());
            return;
        }
        let next = tabs
            .iter()
            .position(|path| path == &current)
            .and_then(|index| {
                tabs.get(index + 1)
                    .or_else(|| index.checked_sub(1).and_then(|prev| tabs.get(prev)))
            })
            .cloned()
            .or_else(|| tabs.iter().find(|path| **path != current).cloned());
        let Some(next) = next else {
            self.message = Some("last tab".to_string());
            return;
        };
        self.switch_tab(next);
        if self.doc.path.as_deref() != Some(current.as_path()) {
            self.state.forget_open_file(&current);
            self.state.save();
        }
    }

    fn close_other_tabs(&mut self) {
        let Some(current) = self.doc.path.clone() else {
            self.message = Some("this tab has no file".to_string());
            return;
        };
        let before = self.state.open_files.len();
        self.state.open_files.retain(|path| path == &current);
        if self.state.open_files.len() == before {
            self.message = Some("no other tabs".to_string());
            return;
        }
        let closed = before - self.state.open_files.len();
        self.state.save();
        self.message = Some(format!("closed {closed} other tabs"));
    }

    fn close_all_tabs(&mut self) {
        let before = self.state.open_files.len();
        if before == 0 {
            self.message = Some("no open tabs".to_string());
            return;
        }
        self.state.open_files.clear();
        self.state.save();
        self.untracked_current = true;
        self.message = Some(format!("closed {before} tabs · current view kept"));
    }

    pub fn tab_paths(&self) -> Vec<PathBuf> {
        self.state
            .open_files
            .iter()
            .filter(|path| path.is_file())
            .cloned()
            .collect()
    }

    fn switch_tab_relative(&mut self, delta: isize) {
        let tabs = self.tab_paths();
        if tabs.len() < 2 {
            return;
        }
        let current = self.doc.path.as_ref();
        let index = current
            .and_then(|path| tabs.iter().position(|tab| tab == path))
            .unwrap_or(0) as isize;
        let next = (index + delta).rem_euclid(tabs.len() as isize) as usize;
        self.switch_tab(tabs[next].clone());
    }

    fn handle_tab_click(&mut self, column: u16, row: u16) -> bool {
        self.tab_drag = None;
        if row != 0 {
            return false;
        }
        let tabs = self.tab_paths();
        let labels = self.tab_labels();
        match ui::tab_hit(
            self.terminal_area(),
            &tabs,
            &labels,
            self.doc.path.as_deref(),
            column,
            row,
        ) {
            Some(ui::TabHit::Tab(path)) => {
                self.switch_tab(path.clone());
                self.tab_drag = Some(TabDrag { path });
                true
            }
            Some(ui::TabHit::Close(path)) => {
                self.close_tab_at(path);
                true
            }
            None => false,
        }
    }

    fn tab_drag_move(&mut self, column: u16, row: u16) {
        if row != 0 {
            return;
        }
        let some_path = self.tab_drag.as_ref().map(|drag| drag.path.clone());
        let Some(path) = some_path else {
            return;
        };
        let tabs = self.tab_paths();
        let labels = self.tab_labels();
        let target = ui::tab_hit(
            self.terminal_area(),
            &tabs,
            &labels,
            self.doc.path.as_deref(),
            column,
            row,
        )
        .map(|hit| match hit {
            ui::TabHit::Tab(path) | ui::TabHit::Close(path) => path,
        });
        let Some(target) = target else {
            return;
        };
        if target == path {
            return;
        }
        let Some(to) = tabs.iter().position(|item| item == &target) else {
            return;
        };
        self.state.move_open_file(&path, to);
        self.state.save();
    }

    fn close_tab_at(&mut self, path: PathBuf) {
        if self.tab_paths().len() <= 1 {
            self.message = Some("last tab".to_string());
            return;
        }
        if self.doc.path.as_deref() == Some(path.as_path()) {
            self.close_tab();
            return;
        }
        self.state.forget_open_file(&path);
        self.state.save();
        self.message = Some("tab closed".to_string());
    }

    pub fn tab_position(&self) -> Option<(usize, usize)> {
        let current = self.doc.path.as_ref()?;
        let tabs = self.tab_paths();
        let total = tabs.len();
        let index = tabs.iter().position(|path| path == current)?;
        (total > 0).then_some((index + 1, total))
    }

    fn quick_open_click(&self, column: u16, row: u16) -> Option<usize> {
        let open = self.quick_open.as_ref()?;
        let list = ui::quick_open_list_rect(self.terminal_area());
        if list.height == 0 || !point_in(list, column, row) {
            return None;
        }
        let offset = ui::list_offset(open.selected, open.filtered.len(), list.height as usize);
        let index = offset + row.saturating_sub(list.y) as usize;
        (index < open.filtered.len()).then_some(index)
    }

    fn quick_open_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => return Action::Quit,
                KeyCode::Char('p') | KeyCode::Up => self.quick_open_move(-1),
                KeyCode::Char('n') | KeyCode::Down => self.quick_open_move(1),
                KeyCode::Char('u') => {
                    if let Some(open) = &mut self.quick_open {
                        open.query.clear();
                        self.refresh_quick_filter();
                    }
                }
                _ => {}
            }
            return Action::None;
        }
        match key.code {
            KeyCode::Esc => self.quick_open = None,
            KeyCode::Enter => self.quick_open_accept(),
            KeyCode::Backspace => {
                if let Some(open) = &mut self.quick_open {
                    open.query.pop();
                }
                self.refresh_quick_filter();
            }
            KeyCode::Up => self.quick_open_move(-1),
            KeyCode::Down => self.quick_open_move(1),
            KeyCode::PageUp => self.quick_open_move(-10),
            KeyCode::PageDown => self.quick_open_move(10),
            KeyCode::Home => self.quick_open_select(0),
            KeyCode::End => self.quick_open_select(usize::MAX),
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::ALT) => {
                if let Some(open) = &mut self.quick_open {
                    open.query.push(ch);
                }
                self.refresh_quick_filter();
            }
            _ => {}
        }
        Action::None
    }

    fn refresh_quick_filter(&mut self) {
        let Some(open) = &mut self.quick_open else {
            return;
        };
        if open.query.is_empty() {
            open.filtered = (0..open.items.len()).collect();
            open.selected = 0;
            return;
        }
        let query = open.query.clone();
        let mut matches: Vec<(i32, usize)> = open
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let mut score = fuzzy_score(&query, &item.display)?;
                if item.recent {
                    score += 10;
                }
                Some((score, index))
            })
            .collect();
        matches.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| open.items[a.1].display.cmp(&open.items[b.1].display))
        });
        open.filtered = matches.into_iter().map(|(_, index)| index).collect();
        open.selected = 0;
    }

    fn quick_open_move(&mut self, delta: isize) {
        let Some(open) = &mut self.quick_open else {
            return;
        };
        if open.filtered.is_empty() {
            return;
        }
        open.selected =
            (open.selected as isize + delta).clamp(0, open.filtered.len() as isize - 1) as usize;
    }

    fn quick_open_select(&mut self, index: usize) {
        let Some(open) = &mut self.quick_open else {
            return;
        };
        if open.filtered.is_empty() {
            return;
        }
        open.selected = index.min(open.filtered.len() - 1);
    }

    fn quick_open_accept(&mut self) {
        let Some(open) = self.quick_open.as_ref() else {
            return;
        };
        let Some(index) = open.filtered.get(open.selected).copied() else {
            return;
        };
        let Some(item) = open.items.get(index) else {
            return;
        };
        let path = item.path.clone();
        let tabs_only = open.tabs_only;
        self.quick_open = None;
        if tabs_only {
            self.switch_tab(path);
        } else {
            self.navigate_to(path, None);
        }
    }

    fn copy_hovered_link(&mut self) {
        let Some(target) = self.hover_link.clone() else {
            self.message = Some("hover a link to copy its URL".to_string());
            return;
        };
        self.copy_link_target(&target);
    }

    fn copy_link_target(&mut self, target: &str) {
        match clipboard::copy(target) {
            Ok(()) => self.message = Some(format!("copied URL: {target}")),
            Err(error) => self.message = Some(format!("copy failed: {error}")),
        }
    }

    fn toggle_code_wrap(&mut self) {
        self.code_wrap = !self.code_wrap;
        self.code_scroll = 0;
        self.relayout();
        self.message = Some(if self.code_wrap {
            "code wrap: on".to_string()
        } else {
            "code wrap: off (←/→ scroll)".to_string()
        });
    }

    fn max_code_scroll(&self) -> usize {
        let max = self
            .layout
            .code_blocks
            .iter()
            .flat_map(|block| block.text.lines())
            .map(UnicodeWidthStr::width)
            .max()
            .unwrap_or(0);
        let visible = self.content_width.saturating_sub(2).max(1) as usize;
        max.saturating_sub(visible)
    }

    fn scroll_code_horizontal(&mut self, delta: isize) {
        let code_visible = code_block_in_view(
            &self.layout.code_blocks,
            self.scroll,
            self.viewport_height as usize,
        )
        .is_some();
        if !self.code_wrap && code_visible {
            if self.layout.code_blocks.is_empty() {
                self.message = Some("no code blocks".to_string());
                return;
            }
            let max = self.max_code_scroll();
            let step = 4isize;
            let next = (self.code_scroll as isize + delta * step).clamp(0, max as isize) as usize;
            if next == self.code_scroll {
                self.message = Some(format!("code column {next}/{max}"));
                return;
            }
            self.code_scroll = next;
            self.relayout();
            self.message = Some(format!("code column {next}/{max}"));
            return;
        }
        if let Some(max) = self.max_table_scroll() {
            let step = 4isize;
            let next = (self.table_scroll as isize + delta * step).clamp(0, max as isize) as usize;
            if next == self.table_scroll {
                self.message = Some(format!("table column {next}/{max}"));
                return;
            }
            self.table_scroll = next;
            self.message = Some(format!("table column {next}/{max}"));
            return;
        }
        if self.code_wrap {
            self.message = Some("code wrap is on; press w to enable horizontal scroll".to_string());
        } else {
            self.message = Some("no code block or table in view".to_string());
        }
    }

    fn max_table_scroll(&self) -> Option<usize> {
        let viewport_end = self.scroll.saturating_add(self.viewport_height as usize);
        let table = self
            .layout
            .tables
            .iter()
            .find(|table| table.end > self.scroll && table.start < viewport_end)?;
        let max = table.width.saturating_sub(self.content_width as usize);
        (max > 0).then_some(max)
    }

    fn copy_code_block(&mut self) {
        let block = code_block_in_view(
            &self.layout.code_blocks,
            self.scroll,
            self.viewport_height as usize,
        )
        .cloned();
        let Some(block) = block else {
            self.message = Some("no code block in view".to_string());
            return;
        };
        match clipboard::copy(&block.text) {
            Ok(()) => {
                let lang = block.lang.as_deref().unwrap_or("code");
                self.message = Some(format!(
                    "copied {lang} block ({} lines)",
                    block.text.lines().count().max(1)
                ));
            }
            Err(error) => self.message = Some(format!("copy failed: {error}")),
        }
    }

    fn load_path(&mut self, path: &Path) -> Result<()> {
        let raw =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        let (mut doc, label) = parse_path(path, &raw)?;
        decorate_document(&mut doc, path, self.source_style);
        self.apply_document(doc, label, None)?;
        if let Some(url) = self.state.remote_alias(path).map(str::to_string) {
            self.set_source_alias(url);
        }
        recent::touch(path);
        Ok(())
    }

    fn load_stdin_text(&mut self, raw: &str) -> Result<()> {
        let base_dir = std::env::current_dir().context("cannot determine current directory")?;
        let doc = parse_document(raw, None, base_dir.clone(), "stdin".to_string());
        self.apply_document(doc, "stdin".to_string(), Some(base_dir))
    }

    pub fn save_progress(&mut self) {
        let path = self.doc.path.clone();
        if let Some(path) = path {
            let expanded: Vec<PathBuf> = self.file_tree.expanded.iter().cloned().collect();
            let search = self.search_snapshot();
            let selection = self.selection_snapshot();
            let saved = self.state.file_state_mut(&path);
            saved.scroll = self.scroll;
            saved.toc_selected = self.toc_selected;
            saved.explorer_open = Some(self.explorer_open);
            saved.toc_open = Some(self.toc_open);
            saved.expanded = expanded;
            saved.search = search;
            saved.selection = selection;
            saved.code_scroll = self.code_scroll;
            self.state.last_file = Some(path.clone());
            if let Some(url) = self.source_aliases.get(&path).cloned() {
                self.state.note_remote_alias(&path, &url);
            }
            if !self.untracked_current {
                self.state.note_open_file(&path);
            }
        }
        self.state.explorer_open = self.explorer_open;
        self.state.toc_open = self.toc_open;
        self.state.save();
    }

    fn search_snapshot(&self) -> Option<state::SavedSearch> {
        if self.search.query.is_empty() {
            return None;
        }
        Some(state::SavedSearch {
            query: self.search.query.clone(),
            cursor: self.search.cursor,
            case_sensitive: self.search.case_sensitive,
            whole_word: self.search.whole_word,
            regex: self.search.regex,
            workspace: self.search.workspace,
            current: self.search.current.and_then(|index| {
                self.search
                    .matches
                    .get(index)
                    .map(|item| state::SearchPosition {
                        line: item.line,
                        start: item.start,
                    })
            }),
        })
    }

    fn selection_snapshot(&self) -> Option<state::SavedSelection> {
        let selection = self.selection?;
        if selection.is_empty() {
            return None;
        }
        Some(state::SavedSelection {
            anchor_line: selection.anchor.line,
            anchor_col: selection.anchor.col,
            cursor_line: selection.cursor.line,
            cursor_col: selection.cursor.col,
            exclusive_end: selection.exclusive_end,
        })
    }

    fn restore_search(&mut self, saved: &state::SavedSearch) {
        let mut cursor = saved.cursor.min(saved.query.len());
        while !saved.query.is_char_boundary(cursor) {
            cursor = cursor.saturating_sub(1);
        }
        self.search = SearchState {
            query: saved.query.clone(),
            cursor,
            matches: Vec::new(),
            current: None,
            prompt: false,
            case_sensitive: saved.case_sensitive,
            whole_word: saved.whole_word,
            regex: saved.regex,
            workspace: saved.workspace,
            error: None,
        };
        self.recompute_search();
        if let Some(position) = saved.current {
            self.search.current = self
                .search
                .matches
                .iter()
                .position(|item| item.line == position.line && item.start == position.start)
                .or_else(|| self.search.matches.first().map(|_| 0));
        }
    }

    fn restore_selection(&mut self, saved: &state::SavedSelection) {
        let line_count = self.layout.lines.len();
        if line_count == 0 {
            return;
        }
        let point = |line: usize, col: u16| {
            let line = line.min(line_count - 1);
            let width = self
                .layout
                .lines
                .get(line)
                .map(|line| UnicodeWidthStr::width(line_text(line).as_str()) as u16)
                .unwrap_or(0);
            SelectionPoint {
                line,
                col: col.min(width),
            }
        };
        let anchor = point(saved.anchor_line, saved.anchor_col);
        let cursor = point(saved.cursor_line, saved.cursor_col);
        self.selection_cursor = cursor;
        self.selection = Some(Selection {
            anchor,
            cursor,
            dragging: false,
            auto_copy: false,
            exclusive_end: saved.exclusive_end,
        });
    }

    fn apply_document(
        &mut self,
        doc: Document,
        label: String,
        root_override: Option<PathBuf>,
    ) -> Result<()> {
        self.save_progress();
        let label = doc
            .path
            .as_ref()
            .and_then(|path| self.source_aliases.get(path))
            .cloned()
            .unwrap_or(label);
        let remote_path = doc.path.as_ref().is_some_and(|path| {
            self.source_aliases.contains_key(path) || path.starts_with(remote::cache_dir())
        });
        let saved = doc
            .path
            .as_ref()
            .and_then(|path| self.state.file_state(path))
            .cloned();
        self.doc = doc;
        self.source_label = label;
        if let Some(saved) = &saved {
            if let Some(open) = saved.explorer_open {
                self.explorer_open = open;
            }
            if let Some(open) = saved.toc_open {
                self.toc_open = open;
            }
        }
        self.content_width = self.desired_content_width(self.terminal_width);
        self.slots.clear();
        self.texts.clear();
        self.pending = 0;
        self.scroll = 0;
        self.search = SearchState::default();
        self.link_picker = None;
        self.quick_open = None;
        self.bookmark_picker = None;
        self.search_results = None;
        self.hover_link = None;
        self.selection = None;
        self.selection_cursor = SelectionPoint { line: 0, col: 0 };
        self.last_click = None;
        self.tab_drag = None;
        self.code_scroll = 0;
        self.table_scroll = 0;
        self.untracked_current = false;
        self.toc_selected = 0;
        self.toc_collapsed.clear();
        self.toc_filter.clear();
        self.toc_filter_prompt = false;
        self.tree_filter_prompt = false;
        self.file_tree.clear_filter();
        let current = self.doc.path.clone();
        let inside_tree = current
            .as_deref()
            .is_some_and(|path| path.starts_with(&self.file_tree.root));
        let root = root_override.unwrap_or_else(|| {
            if remote_path {
                std::env::current_dir().unwrap_or_else(|_| tree_root(current.as_deref()))
            } else if inside_tree {
                self.file_tree.root.clone()
            } else {
                tree_root(current.as_deref())
            }
        });
        if root == self.file_tree.root {
            self.file_tree.set_current(current.clone());
        } else {
            self.file_tree =
                FileTree::new_with_options(root, current.clone(), self.file_tree.options());
        }
        if let Some(saved) = &saved {
            self.file_tree.restore_expanded(&saved.expanded);
            self.code_scroll = saved.code_scroll;
        }
        self.prepare_media();
        self.relayout();
        if let Some(saved) = &saved {
            self.scroll = saved.scroll;
            self.clamp_scroll();
            if !self.layout.outline.is_empty() {
                self.toc_selected = saved
                    .toc_selected
                    .min(self.layout.outline.len().saturating_sub(1));
            }
            self.sync_toc_selection();
            if let Some(search) = &saved.search {
                self.restore_search(search);
            }
            if let Some(selection) = &saved.selection {
                self.restore_selection(selection);
            }
        }
        if let Some(path) = current {
            self.state.last_file = Some(path);
        }
        self.save_progress();
        Ok(())
    }

    fn prepare_media(&mut self) {
        let images = if self.show_images {
            self.doc.images()
        } else {
            Vec::new()
        };
        for image in images {
            let alt = if image.alt.is_empty() {
                image.title.clone()
            } else {
                image.alt.clone()
            };
            let source = image.destination.clone();
            if (source.starts_with("http://") || source.starts_with("https://"))
                && let Ok(path) = remote::fetch_image(&source)
            {
                self.slots
                    .insert(image.id, Slot::loading(alt, source, None, None));
                if self
                    .job_tx
                    .send(Job::Image {
                        generation: self.generation,
                        id: image.id,
                        path,
                    })
                    .is_ok()
                {
                    self.pending += 1;
                }
                continue;
            }
            if let Some(error) = &image.error {
                let error = if source.starts_with("http://") || source.starts_with("https://") {
                    "cannot download remote image".to_string()
                } else {
                    error.clone()
                };
                self.slots
                    .insert(image.id, Slot::failed(alt, source, None, error));
                continue;
            }
            let Some(path) = image.path.clone() else {
                self.slots.insert(
                    image.id,
                    Slot::failed(alt, source, None, "cannot resolve image path".to_string()),
                );
                continue;
            };
            self.slots
                .insert(image.id, Slot::loading(alt, source, None, image.dimensions));
            if self
                .job_tx
                .send(Job::Image {
                    generation: self.generation,
                    id: image.id,
                    path,
                })
                .is_ok()
            {
                self.pending += 1;
            }
        }
        for (id, kind, source, forced_ascii, alt) in self.doc.diagrams() {
            let mermaid_fallback = kind == DiagramKind::Mermaid && !diagrams::mermaid_available();
            if self.ascii_diagrams || (self.show_images && forced_ascii) || mermaid_fallback {
                self.queue_diagram_text(id, kind, source);
            } else if self.show_images {
                self.queue_diagram_image(id, kind, source, alt);
            }
        }
    }

    fn queue_diagram_image(&mut self, id: usize, kind: DiagramKind, source: String, alt: String) {
        self.slots
            .entry(id)
            .or_insert_with(|| Slot::loading(alt, String::new(), Some(kind), None));
        if self
            .job_tx
            .send(Job::Diagram {
                generation: self.generation,
                id,
                kind,
                source,
            })
            .is_ok()
        {
            self.pending += 1;
        }
    }

    fn queue_diagram_text(&mut self, id: usize, kind: DiagramKind, source: String) {
        self.texts.insert(id, TextState::Loading);
        if self
            .job_tx
            .send(Job::DiagramText {
                generation: self.generation,
                id,
                kind,
                source,
            })
            .is_ok()
        {
            self.pending += 1;
        }
    }

    /// Switch between the dark and light palettes at runtime, keeping any
    /// `[theme]` color overrides and `NO_COLOR` from the configuration.
    pub fn set_theme(&mut self, light: bool) {
        if self.theme.light == light {
            return;
        }
        self.theme = if light {
            self.theme_light.clone()
        } else {
            self.theme_dark.clone()
        };
        self.highlighter.set_light(light);
        self.relayout();
        self.message = Some(if light {
            "theme: light".to_string()
        } else {
            "theme: dark".to_string()
        });
    }

    fn toggle_theme(&mut self) {
        self.set_theme(!self.theme.light);
    }

    pub fn toggle_ascii_diagrams(&mut self) {
        self.ascii_diagrams = !self.ascii_diagrams;
        let diagrams = self.doc.diagrams();
        for (id, kind, source, forced_ascii, alt) in diagrams {
            let want_text = self.ascii_diagrams
                || forced_ascii
                || (kind == DiagramKind::Mermaid && !diagrams::mermaid_available());
            if want_text {
                let ready = matches!(
                    self.texts.get(&id),
                    Some(TextState::Ready(_)) | Some(TextState::Loading)
                );
                if !ready {
                    self.queue_diagram_text(id, kind, source);
                }
            } else if self.show_images && !self.slots.contains_key(&id) {
                self.queue_diagram_image(id, kind, source, alt);
            }
        }
        self.message = Some(if self.ascii_diagrams {
            "diagrams: ASCII text".to_string()
        } else {
            "diagrams: images".to_string()
        });
        self.relayout();
    }

    fn relayout(&mut self) {
        self.hover_link = None;
        let old_images = std::mem::take(&mut self.layout.images);
        let old_scroll = self.scroll;
        let above: HashMap<usize, u16> = old_images
            .iter()
            .filter(|image| image.y + image.height as usize <= old_scroll)
            .map(|image| (image.slot_id, image.height))
            .collect();

        self.layout = layout::layout_document(
            &self.doc,
            LayoutConfig {
                width: self.content_width,
                mode: RenderMode::Tui,
                font: self.picker.font_size(),
                images: self.show_images,
                ascii_diagrams: self.ascii_diagrams,
                allow_forced_ascii: self.show_images || self.ascii_diagrams,
                mermaid_text_fallback: !diagrams::mermaid_available(),
                wrap_code: self.code_wrap,
                image_zoom: self.image_zoom,
                code_scroll: self.code_scroll,
                code_labels: self.code_labels,
                code_line_numbers: self.code_line_numbers,
            },
            &self.slots,
            &self.texts,
            &self.theme,
            &self.highlighter,
        );

        let mut delta: i64 = 0;
        for image in &self.layout.images {
            if let Some(old_height) = above.get(&image.slot_id) {
                delta += i64::from(image.height) - i64::from(*old_height);
            }
        }
        if delta != 0 {
            let next = old_scroll as i64 + delta;
            self.scroll = next.max(0) as usize;
        }
        self.clamp_scroll();
        if self.layout.outline.is_empty() {
            self.toc_selected = 0;
            self.toc_collapsed.clear();
        } else {
            self.toc_selected = self.toc_selected.min(self.layout.outline.len() - 1);
            self.toc_collapsed
                .retain(|index| *index < self.layout.outline.len());
            self.normalize_toc_selection();
        }
        self.recompute_search();
        if self.focus == Focus::Content {
            self.sync_toc_selection();
        }
    }
}

const MAX_SEARCH_RESULTS: usize = 500;

fn find_layout_line(lines: &[ratatui::text::Line<'static>], preview: &str) -> Option<usize> {
    let preview = preview.trim();
    if preview.is_empty() {
        return None;
    }
    let chars: Vec<char> = preview.chars().collect();
    for start in [0usize, 16, 32, 48] {
        if start >= chars.len() {
            break;
        }
        let end = (start + 16).min(chars.len());
        let needle: String = chars[start..end].iter().collect();
        if let Some(index) = lines
            .iter()
            .position(|line| line_text(line).contains(&needle))
        {
            return Some(index);
        }
    }
    None
}

impl App {
    fn display_target(&self, path: &Path, root: &Path) -> String {
        self.state
            .remote_alias(path)
            .map(str::to_string)
            .unwrap_or_else(|| quick_display(path, root))
    }

    fn tab_label(&self, path: &Path) -> String {
        self.state
            .remote_alias(path)
            .map(compact_url)
            .unwrap_or_else(|| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            })
    }

    pub fn tab_labels(&self) -> Vec<String> {
        self.tab_paths()
            .iter()
            .map(|path| self.tab_label(path))
            .collect()
    }
}

fn compact_url(url: &str) -> String {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    if UnicodeWidthStr::width(without_scheme) <= 34 {
        without_scheme.to_string()
    } else {
        let tail: String = without_scheme.chars().take(32).collect();
        format!("…{tail}")
    }
}

fn quick_display(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let query: Vec<char> = query.to_lowercase().chars().collect();
    let candidate: Vec<char> = candidate.to_lowercase().chars().collect();
    let mut position = 0usize;
    let mut score = 0i32;
    let mut last: Option<usize> = None;
    for needle in query {
        let mut found = None;
        while position < candidate.len() {
            if candidate[position] == needle {
                found = Some(position);
                break;
            }
            position += 1;
        }
        let index = found?;
        score += 8;
        if index == 0 || matches!(candidate[index - 1], '/' | '\\' | '-' | '_' | '.' | ' ') {
            score += 12;
        }
        if last == Some(index.saturating_sub(1)) {
            score += 6;
        }
        last = Some(index);
        position = index + 1;
    }
    score -= (candidate.len() as i32 / 10).min(20);
    Some(score)
}

fn is_document_path(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        ["md", "markdown", "mdown", "mkd", "txt"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

fn code_block_in_view(
    blocks: &[CodeBlockEntry],
    scroll: usize,
    viewport_height: usize,
) -> Option<&CodeBlockEntry> {
    let bottom = scroll.saturating_add(viewport_height.max(1));
    blocks
        .iter()
        .find(|block| block.end > scroll && block.start < bottom)
}

fn tree_root(current: Option<&Path>) -> PathBuf {
    if let Some(path) = current
        && let Some(book) = mdbook::detect(path)
    {
        return book.src_dir;
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match current {
        Some(path) if path.starts_with(&cwd) => cwd,
        Some(path) => path.parent().map(Path::to_path_buf).unwrap_or(cwd),
        None => cwd,
    }
}

fn point_in(rect: Rect, column: u16, row: u16) -> bool {
    column >= rect.x
        && column < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

fn single_line_paste(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch == '\r' || ch == '\n' || ch == '\t' || ch.is_control() {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn sanitize_title(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(120)
        .collect()
}

fn palette_matches(query: &str, label: &str, detail: &str) -> bool {
    query.is_empty()
        || label.to_lowercase().contains(query)
        || detail.to_lowercase().contains(query)
}

fn word_range(text: &str, column: u16) -> (u16, u16) {
    let mut chars = Vec::new();
    let mut cell = 0usize;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
        chars.push((ch, cell, cell + width));
        cell += width;
    }
    if chars.is_empty() {
        return (0, 0);
    }
    let index = chars
        .iter()
        .position(|(_, start, end)| column as usize >= *start && (column as usize) < *end)
        .unwrap_or(chars.len() - 1);
    let class = |ch: char| {
        if ch.is_alphanumeric() || ch == '_' {
            0u8
        } else if ch.is_whitespace() {
            1u8
        } else {
            2u8
        }
    };
    let kind = class(chars[index].0);
    let mut start = index;
    let mut end = index + 1;
    if kind != 2 {
        while start > 0 && class(chars[start - 1].0) == kind {
            start -= 1;
        }
        while end < chars.len() && class(chars[end].0) == kind {
            end += 1;
        }
    }
    (chars[start].1 as u16, chars[end - 1].2 as u16)
}

fn slice_display_columns(text: &str, from: usize, to: Option<usize>) -> String {
    let to = to.unwrap_or(usize::MAX);
    if from >= to {
        return String::new();
    }
    let mut out = String::new();
    let mut cell = 0usize;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
        let start = cell;
        let end = cell + width;
        if start < to && end > from {
            out.push(ch);
        }
        cell = end;
        if cell >= to {
            break;
        }
    }
    out
}

fn line_text(line: &ratatui::text::Line<'_>) -> String {
    let mut out = String::new();
    for span in &line.spans {
        out.push_str(span.content.as_ref());
    }
    out
}

#[derive(Debug)]
enum SearchMatcher {
    Literal {
        needle: String,
        case_sensitive: bool,
        whole_word: bool,
    },
    Regex(regex::Regex),
}

impl SearchMatcher {
    fn build(
        query: &str,
        case_sensitive: bool,
        whole_word: bool,
        regex: bool,
    ) -> Result<Self, String> {
        if regex {
            let pattern = if whole_word {
                format!(r"\b(?:{query})\b")
            } else {
                query.to_string()
            };
            return RegexBuilder::new(&pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map(Self::Regex)
                .map_err(|error| {
                    let message = error.to_string();
                    let detail = message
                        .lines()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or("bad pattern")
                        .trim();
                    format!("invalid regex: {detail}")
                });
        }
        Ok(Self::Literal {
            needle: if case_sensitive {
                query.to_string()
            } else {
                query.to_lowercase()
            },
            case_sensitive,
            whole_word,
        })
    }

    fn find(&self, text: &str) -> Vec<(usize, usize)> {
        match self {
            Self::Literal {
                needle,
                case_sensitive,
                whole_word,
            } => {
                if needle.is_empty() {
                    return Vec::new();
                }
                let (haystack, needle): (Cow<'_, str>, Cow<'_, str>) = if *case_sensitive {
                    (Cow::Borrowed(text), Cow::Borrowed(needle.as_str()))
                } else {
                    let lower_text = text.to_lowercase();
                    let lower_needle = needle.to_lowercase();
                    if lower_text.len() == text.len() && lower_needle.len() == needle.len() {
                        (Cow::Owned(lower_text), Cow::Owned(lower_needle))
                    } else {
                        (Cow::Borrowed(text), Cow::Borrowed(needle.as_str()))
                    }
                };
                let mut found = Vec::new();
                for (start, matched) in haystack.match_indices(needle.as_ref()) {
                    let end = start + matched.len();
                    if *whole_word && !word_bounds(text, start, end) {
                        continue;
                    }
                    found.push((start, end));
                }
                found
            }
            Self::Regex(regex) => regex
                .find_iter(text)
                .filter(|matched| matched.start() != matched.end())
                .map(|matched| (matched.start(), matched.end()))
                .collect(),
        }
    }
}

fn word_bounds(text: &str, start: usize, end: usize) -> bool {
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return false;
    }
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    before.is_none_or(|ch| !is_word_char(ch)) && after.is_none_or(|ch| !is_word_char(ch))
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

#[cfg(test)]
fn find_occurrences(haystack: &str, needle: &str) -> Vec<(usize, usize)> {
    let matcher = SearchMatcher::Literal {
        needle: needle.to_string(),
        case_sensitive: false,
        whole_word: false,
    };
    matcher.find(haystack)
}

fn worker_loop(job_rx: Arc<Mutex<mpsc::Receiver<Job>>>, result_tx: mpsc::Sender<JobResult>) {
    loop {
        let job = {
            let Ok(receiver) = job_rx.lock() else {
                break;
            };
            receiver.recv()
        };
        let Ok(job) = job else {
            break;
        };
        let message = match job {
            Job::Image {
                generation,
                id,
                path,
            } => JobResult {
                generation,
                id,
                kind: ResultKind::Image,
                diagram: None,
                outcome: (if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
                {
                    images::load_animation(&path).map(Outcome::Animation)
                } else {
                    images::load_image(&path).map(Outcome::Image)
                })
                .map_err(|err| format!("{err:#}")),
            },
            Job::Diagram {
                generation,
                id,
                kind,
                source,
            } => {
                let outcome = diagrams::render(kind, &source)
                    .and_then(|path| images::load_image(&path))
                    .map(Outcome::Image)
                    .map_err(|err| format!("{err:#}"));
                JobResult {
                    generation,
                    id,
                    kind: ResultKind::Image,
                    diagram: None,
                    outcome,
                }
            }
            Job::DiagramText {
                generation,
                id,
                kind,
                source,
            } => JobResult {
                generation,
                id,
                kind: ResultKind::Text,
                diagram: Some((kind, source.clone())),
                outcome: diagrams::render_text(kind, &source)
                    .map(Outcome::Text)
                    .map_err(|err| format!("{err:#}")),
            },
        };
        if result_tx.send(message).is_err() {
            break;
        }
    }
}

fn protocol_name(picker: &Picker) -> &'static str {
    match picker.protocol_type() {
        ProtocolType::Halfblocks => "halfblocks",
        ProtocolType::Sixel => "sixel",
        ProtocolType::Kitty => "kitty",
        ProtocolType::Iterm2 => "iterm2",
    }
}

fn width_label(side: WidthSide) -> &'static str {
    match side {
        WidthSide::ContentLeft | WidthSide::ContentRight => "content",
        WidthSide::Explorer => "file tree",
        WidthSide::Toc => "TOC",
    }
}

fn width_from_drag(side: WidthSide, anchor: u16, start: u16, column: u16, maximum: u16) -> u16 {
    // The content column is centred, so growing it by N moves each edge by
    // N/2. Doubling the delta keeps the separator under the pointer instead of
    // drifting away at half speed.
    let delta = (i32::from(column) - i32::from(anchor)) * 2;
    let next = match side {
        WidthSide::ContentLeft => i32::from(start) - delta,
        _ => i32::from(start) + delta,
    };
    next.clamp(20, i32::from(maximum.max(20))) as u16
}

fn decorate_document(doc: &mut Document, path: &Path, style: SourceStyle) {
    if crate::markdown::language_for(path).is_some() {
        doc.source_style = style;
        doc.source_changes = crate::git::changed_lines(path);
    }
}

fn parse_path(path: &Path, raw: &str) -> Result<(Document, String)> {
    let absolute = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let base_dir = absolute
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let fallback = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "untitled".to_string());
    let source_label = path
        .strip_prefix(std::env::current_dir().unwrap_or_default())
        .unwrap_or(path)
        .display()
        .to_string();
    let expanded = if mdbook::detect(&absolute).is_some() {
        Cow::Owned(mdbook::expand_includes(raw, &base_dir))
    } else {
        Cow::Borrowed(raw)
    };
    let prepared = crate::markdown::prepare_source(&expanded, path);
    let mut doc = parse_document(&prepared, Some(absolute), base_dir, fallback);
    crate::markdown::mark_source_document(&mut doc, path);
    Ok((doc, source_label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matches_subsequences_case_insensitively() {
        assert!(fuzzy_score("rme", "README.md").is_some());
        assert!(fuzzy_score("SRC", "docs/src/main.md").is_some());
        assert!(fuzzy_score("xyz", "README.md").is_none());
        assert!(
            fuzzy_score("read", "README.md").unwrap()
                > fuzzy_score("read", "docs/readme-old.md").unwrap()
        );
    }

    #[test]
    fn quick_display_is_relative_to_root() {
        let root = Path::new("/work");
        assert_eq!(
            quick_display(Path::new("/work/docs/a.md"), root),
            "docs/a.md"
        );
        assert_eq!(quick_display(Path::new("/other/a.md"), root), "/other/a.md");
    }

    #[test]
    fn code_block_in_view_prefers_visible_block() {
        let blocks = vec![
            CodeBlockEntry {
                start: 1,
                end: 5,
                lang: Some("rust".to_string()),
                text: "fn main() {}".to_string(),
            },
            CodeBlockEntry {
                start: 8,
                end: 12,
                lang: None,
                text: "later".to_string(),
            },
        ];
        assert_eq!(
            code_block_in_view(&blocks, 2, 4).map(|block| block.start),
            Some(1)
        );
        assert_eq!(
            code_block_in_view(&blocks, 8, 4).map(|block| block.start),
            Some(8)
        );
        assert!(code_block_in_view(&blocks, 20, 4).is_none());
    }

    #[test]
    fn width_drag_resizes_from_either_separator() {
        // The dragged edge tracks the pointer one column per column.
        assert_eq!(
            width_from_drag(WidthSide::ContentRight, 20, 160, 21, 196),
            162
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentLeft, 20, 160, 21, 196),
            158
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentRight, 20, 160, 30, 196),
            180
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentLeft, 20, 160, 30, 196),
            140
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentRight, 20, 160, 10, 196),
            140
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentRight, 20, 160, 190, 196),
            196
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentLeft, 20, 160, 1, 196),
            196
        );
        assert_eq!(
            width_from_drag(WidthSide::ContentLeft, 20, 160, 190, 196),
            20
        );
    }

    #[test]
    fn point_in_uses_half_open_bounds() {
        let rect = Rect::new(10, 5, 20, 10);
        assert!(point_in(rect, 10, 5));
        assert!(point_in(rect, 29, 14));
        assert!(!point_in(rect, 9, 5));
        assert!(!point_in(rect, 30, 14));
        assert!(!point_in(rect, 10, 15));
    }

    #[test]
    fn search_cursor_edits_at_char_boundaries() {
        let mut search = SearchState {
            query: "abc".to_string(),
            cursor: 3,
            ..SearchState::default()
        };
        search.move_left();
        search.insert('X');
        assert_eq!(search.query, "abXc");
        assert_eq!(search.cursor, 3);
        search.delete();
        assert_eq!(search.query, "abX");
        search.backspace();
        assert_eq!(search.query, "ab");
        assert_eq!(search.cursor, 2);
        search.move_left();
        assert_eq!(search.prompt_display(), "a▌b");
    }

    #[test]
    fn search_modes_match_literals_and_regex() {
        let case = SearchMatcher::build("Foo", true, false, false).unwrap();
        assert_eq!(case.find("foo Foo FOO"), vec![(4, 7)]);
        let word = SearchMatcher::build("foo", false, true, false).unwrap();
        assert_eq!(word.find("foo food foo_bar foo"), vec![(0, 3), (17, 20)]);
        let regex = SearchMatcher::build(r"f(o+)", false, false, true).unwrap();
        assert_eq!(regex.find("foo fOO"), vec![(0, 3), (4, 7)]);
        let word_regex = SearchMatcher::build(r"\bfoo\b", false, true, true).unwrap();
        assert_eq!(
            word_regex.find("foo food foo_bar foo"),
            vec![(0, 3), (17, 20)]
        );
        let error = SearchMatcher::build("(", false, false, true).unwrap_err();
        assert!(error.contains("invalid regex"), "error={error}");
    }

    #[test]
    fn finds_workspace_result_lines_by_preview() {
        let lines = vec![
            ratatui::text::Line::from("first unrelated line"),
            ratatui::text::Line::from("target foo bar baz"),
            ratatui::text::Line::from("another line"),
        ];
        assert_eq!(find_layout_line(&lines, "  target foo bar baz  "), Some(1));
        assert_eq!(find_layout_line(&lines, "missing text"), None);
    }

    #[test]
    fn search_flags_are_visible() {
        let search = SearchState {
            case_sensitive: true,
            whole_word: true,
            regex: true,
            ..SearchState::default()
        };
        assert_eq!(search.flags(), " [Aa][W][.*]");
    }

    #[test]
    fn finds_case_insensitive_occurrences() {
        assert_eq!(
            find_occurrences("Hello hello", "HELLO"),
            vec![(0, 5), (6, 11)]
        );
    }

    #[test]
    fn finds_cjk_occurrences() {
        assert_eq!(find_occurrences("中文中文", "中文"), vec![(0, 6), (6, 12)]);
    }

    #[test]
    fn selection_line_ranges_are_normalized() {
        let selection = Selection {
            anchor: SelectionPoint { line: 2, col: 3 },
            cursor: SelectionPoint { line: 0, col: 2 },
            dragging: false,
            auto_copy: false,
            exclusive_end: false,
        };
        assert_eq!(selection.line_range(0), Some((2, None)));
        assert_eq!(selection.line_range(1), Some((0, None)));
        assert_eq!(selection.line_range(2), Some((0, Some(4))));
        assert_eq!(selection.line_range(3), None);

        let same_line = Selection {
            anchor: SelectionPoint { line: 1, col: 4 },
            cursor: SelectionPoint { line: 1, col: 1 },
            dragging: false,
            auto_copy: false,
            exclusive_end: false,
        };
        assert_eq!(same_line.line_range(1), Some((1, Some(5))));
        assert_eq!(same_line.line_range(0), None);
    }

    #[test]
    fn sanitizes_titles_and_paste_payloads() {
        assert_eq!(sanitize_title("a\u{1b}]0;evil\u{7}b"), "a ]0;evil b");
        assert_eq!(single_line_paste("  foo\nbar\tb  "), "foo bar b");
        assert_eq!(single_line_paste("\n\t"), "");
    }

    #[test]
    fn compacts_remote_url_labels_for_tabs() {
        assert_eq!(compact_url("https://example.com/a.md"), "example.com/a.md");
        assert_eq!(compact_url("http://example.com"), "example.com");
        assert!(
            compact_url("https://example.com/very/long/path/to/a/document.md").starts_with('…')
        );
    }

    #[test]
    fn palette_search_matches_labels_details_and_keys() {
        assert!(palette_matches("copy", "Copy selection", "Ctrl-Y"));
        assert!(palette_matches("ctrl-y", "Copy selection", "Ctrl-Y"));
        assert!(palette_matches("", "anything", ""));
        assert!(!palette_matches("mouse", "Copy selection", "Ctrl-Y"));
    }

    #[test]
    fn word_ranges_use_display_columns() {
        assert_eq!(word_range("foo bar", 1), (0, 3));
        assert_eq!(word_range("foo bar", 5), (4, 7));
        assert_eq!(word_range("中文 abc", 2), (0, 4));
        assert_eq!(word_range("a-b", 1), (1, 2));
    }

    #[test]
    fn exclusive_selection_ends_before_cursor() {
        let selection = Selection {
            anchor: SelectionPoint { line: 1, col: 1 },
            cursor: SelectionPoint { line: 1, col: 4 },
            dragging: false,
            auto_copy: false,
            exclusive_end: true,
        };
        assert_eq!(selection.line_range(1), Some((1, Some(4))));
    }

    #[test]
    fn exclusive_selection_spans_to_cursor_line() {
        let selection = Selection {
            anchor: SelectionPoint { line: 0, col: 2 },
            cursor: SelectionPoint { line: 2, col: 3 },
            dragging: false,
            auto_copy: false,
            exclusive_end: true,
        };
        assert_eq!(selection.line_range(0), Some((2, None)));
        assert_eq!(selection.line_range(1), Some((0, None)));
        assert_eq!(selection.line_range(2), Some((0, Some(3))));
        assert_eq!(selection.line_range(3), None);
    }

    #[test]
    fn slices_text_by_display_columns() {
        assert_eq!(slice_display_columns("abcdef", 1, Some(3)), "bc");
        assert_eq!(slice_display_columns("abcdef", 0, None), "abcdef");
        assert_eq!(slice_display_columns("中文abc", 0, Some(4)), "中文");
        assert_eq!(slice_display_columns("中文abc", 2, Some(5)), "文a");
        assert_eq!(slice_display_columns("abc", 2, Some(2)), "");
    }

    #[test]
    fn falls_back_when_lowercasing_changes_byte_length() {
        assert_eq!(find_occurrences("İstanbul", "İstanbul"), vec![(0, 9)]);
    }
}
