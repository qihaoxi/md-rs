use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    Quit,
    Help,
    CommandPalette,
    Search,
    SearchNext,
    SearchPrev,
    SearchResults,
    ToggleExplorer,
    ToggleToc,
    ToggleAscii,
    ToggleTheme,
    ThemeDark,
    ThemeLight,
    Reload,
    Links,
    CopyCode,
    CopyHoveredLink,
    ToggleCodeWrap,
    QuickOpen,
    RecentFiles,
    TabList,
    CloseTab,
    CloseOtherTabs,
    CloseAllTabs,
    NextTab,
    PrevTab,
    FileBookmarks,
    DocumentBookmark,
    DocumentBookmarks,
    FileBookmark,
    Back,
    Forward,
    FocusNext,
    FocusPrev,
    Cancel,
    MoveDown,
    MoveUp,
    HalfPageDown,
    HalfPageUp,
    PageDown,
    PageUp,
    Top,
    Bottom,
    PrevHeading,
    NextHeading,
    PrevChapter,
    NextChapter,
    ScrollLeft,
    ScrollRight,
    Expand,
    Open,
    Parent,
    TocDepth,
    ToggleHidden,
    RefreshTree,
    SelectLeft,
    SelectRight,
    SelectUp,
    SelectDown,
    SelectHome,
    SelectEnd,
    SelectPageUp,
    SelectPageDown,
    CopySelection,
    CopySection,
    CopyDocument,
    ZoomIn,
    ZoomOut,
    PanLeft,
    PanRight,
}

impl Command {
    pub const ALL: &'static [Command] = &[
        Self::Quit,
        Self::Help,
        Self::CommandPalette,
        Self::Search,
        Self::SearchNext,
        Self::SearchPrev,
        Self::SearchResults,
        Self::ToggleExplorer,
        Self::ToggleToc,
        Self::ToggleAscii,
        Self::ToggleTheme,
        Self::ThemeDark,
        Self::ThemeLight,
        Self::Reload,
        Self::Links,
        Self::CopyCode,
        Self::CopyHoveredLink,
        Self::ToggleCodeWrap,
        Self::QuickOpen,
        Self::RecentFiles,
        Self::TabList,
        Self::CloseTab,
        Self::CloseOtherTabs,
        Self::CloseAllTabs,
        Self::NextTab,
        Self::PrevTab,
        Self::FileBookmarks,
        Self::DocumentBookmark,
        Self::DocumentBookmarks,
        Self::FileBookmark,
        Self::Back,
        Self::Forward,
        Self::FocusNext,
        Self::FocusPrev,
        Self::Cancel,
        Self::MoveDown,
        Self::MoveUp,
        Self::HalfPageDown,
        Self::HalfPageUp,
        Self::PageDown,
        Self::PageUp,
        Self::Top,
        Self::Bottom,
        Self::PrevHeading,
        Self::NextHeading,
        Self::PrevChapter,
        Self::NextChapter,
        Self::ScrollLeft,
        Self::ScrollRight,
        Self::Expand,
        Self::Open,
        Self::Parent,
        Self::TocDepth,
        Self::ToggleHidden,
        Self::RefreshTree,
        Self::SelectLeft,
        Self::SelectRight,
        Self::SelectUp,
        Self::SelectDown,
        Self::SelectHome,
        Self::SelectEnd,
        Self::SelectPageUp,
        Self::SelectPageDown,
        Self::CopySelection,
        Self::CopySection,
        Self::CopyDocument,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::PanLeft,
        Self::PanRight,
    ];

    /// Human-readable command name for the command palette and searchable help.
    pub fn label(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
            Self::Help => "Help / searchable key bindings",
            Self::CommandPalette => "Command palette",
            Self::Search => "Search in document",
            Self::SearchNext => "Next search match",
            Self::SearchPrev => "Previous search match",
            Self::SearchResults => "Search results panel",
            Self::ToggleExplorer => "Toggle file tree",
            Self::ToggleToc => "Toggle table of contents",
            Self::ToggleAscii => "Toggle PlantUML image/text",
            Self::ToggleTheme => "Toggle dark/light theme",
            Self::ThemeDark => "Theme: dark",
            Self::ThemeLight => "Theme: light",
            Self::Reload => "Reload document",
            Self::Links => "Link list",
            Self::CopyCode => "Copy selection or code block",
            Self::CopyHoveredLink => "Copy hovered link URL",
            Self::ToggleCodeWrap => "Toggle code wrapping",
            Self::QuickOpen => "Quick open file",
            Self::RecentFiles => "Recent files",
            Self::TabList => "Tab list",
            Self::CloseTab => "Close current tab",
            Self::CloseOtherTabs => "Close other tabs",
            Self::CloseAllTabs => "Close all tabs (keep current view)",
            Self::NextTab => "Next tab",
            Self::PrevTab => "Previous tab",
            Self::FileBookmarks => "File bookmarks",
            Self::DocumentBookmark => "Toggle document bookmark",
            Self::DocumentBookmarks => "Document bookmark list",
            Self::FileBookmark => "Toggle file bookmark",
            Self::Back => "Go back",
            Self::Forward => "Go forward",
            Self::FocusNext => "Next panel",
            Self::FocusPrev => "Previous panel",
            Self::Cancel => "Cancel / clear selection",
            Self::MoveDown => "Scroll down / select next",
            Self::MoveUp => "Scroll up / select previous",
            Self::HalfPageDown => "Half page down",
            Self::HalfPageUp => "Half page up",
            Self::PageDown => "Page down",
            Self::PageUp => "Page up",
            Self::Top => "Go to top",
            Self::Bottom => "Go to bottom",
            Self::PrevHeading => "Previous heading",
            Self::NextHeading => "Next heading",
            Self::PrevChapter => "Previous mdBook chapter",
            Self::NextChapter => "Next mdBook chapter",
            Self::ScrollLeft => "Scroll code left",
            Self::ScrollRight => "Scroll code right",
            Self::Expand => "Expand directory / fold",
            Self::Open => "Open file, link or heading",
            Self::Parent => "Parent directory",
            Self::TocDepth => "Cycle TOC depth",
            Self::ToggleHidden => "Toggle hidden files",
            Self::RefreshTree => "Refresh file tree",
            Self::SelectLeft => "Extend selection left",
            Self::SelectRight => "Extend selection right",
            Self::SelectUp => "Extend selection up",
            Self::SelectDown => "Extend selection down",
            Self::SelectHome => "Extend selection to line start",
            Self::SelectEnd => "Extend selection to line end",
            Self::SelectPageUp => "Extend selection page up",
            Self::SelectPageDown => "Extend selection page down",
            Self::CopySelection => "Copy selection",
            Self::CopySection => "Copy current section",
            Self::CopyDocument => "Copy whole document",
            Self::ZoomIn => "Zoom image in",
            Self::ZoomOut => "Zoom image out",
            Self::PanLeft => "Pan image left",
            Self::PanRight => "Pan image right",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "quit" => Self::Quit,
            "help" => Self::Help,
            "command_palette" => Self::CommandPalette,
            "search" => Self::Search,
            "search_next" => Self::SearchNext,
            "search_prev" => Self::SearchPrev,
            "search_results" => Self::SearchResults,
            "toggle_explorer" => Self::ToggleExplorer,
            "toggle_toc" => Self::ToggleToc,
            "toggle_ascii" => Self::ToggleAscii,
            "toggle_theme" => Self::ToggleTheme,
            "theme_dark" => Self::ThemeDark,
            "theme_light" => Self::ThemeLight,
            "reload" => Self::Reload,
            "links" => Self::Links,
            "copy_code" => Self::CopyCode,
            "copy_hovered_link" => Self::CopyHoveredLink,
            "toggle_code_wrap" => Self::ToggleCodeWrap,
            "quick_open" => Self::QuickOpen,
            "recent_files" => Self::RecentFiles,
            "tab_list" => Self::TabList,
            "close_tab" => Self::CloseTab,
            "close_other_tabs" => Self::CloseOtherTabs,
            "close_all_tabs" => Self::CloseAllTabs,
            "next_tab" => Self::NextTab,
            "prev_tab" => Self::PrevTab,
            "file_bookmarks" => Self::FileBookmarks,
            "document_bookmark" => Self::DocumentBookmark,
            "document_bookmarks" => Self::DocumentBookmarks,
            "file_bookmark" => Self::FileBookmark,
            "back" => Self::Back,
            "forward" => Self::Forward,
            "focus_next" => Self::FocusNext,
            "focus_prev" => Self::FocusPrev,
            "cancel" => Self::Cancel,
            "move_down" => Self::MoveDown,
            "move_up" => Self::MoveUp,
            "half_page_down" => Self::HalfPageDown,
            "half_page_up" => Self::HalfPageUp,
            "page_down" => Self::PageDown,
            "page_up" => Self::PageUp,
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "prev_heading" => Self::PrevHeading,
            "next_heading" => Self::NextHeading,
            "prev_chapter" => Self::PrevChapter,
            "next_chapter" => Self::NextChapter,
            "scroll_left" => Self::ScrollLeft,
            "scroll_right" => Self::ScrollRight,
            "expand" => Self::Expand,
            "open" => Self::Open,
            "parent" => Self::Parent,
            "toc_depth" => Self::TocDepth,
            "toggle_hidden" => Self::ToggleHidden,
            "refresh_tree" => Self::RefreshTree,
            "select_left" => Self::SelectLeft,
            "select_right" => Self::SelectRight,
            "select_up" => Self::SelectUp,
            "select_down" => Self::SelectDown,
            "select_home" => Self::SelectHome,
            "select_end" => Self::SelectEnd,
            "select_page_up" => Self::SelectPageUp,
            "select_page_down" => Self::SelectPageDown,
            "copy_selection" => Self::CopySelection,
            "copy_section" => Self::CopySection,
            "copy_document" => Self::CopyDocument,
            "zoom_in" => Self::ZoomIn,
            "zoom_out" => Self::ZoomOut,
            "pan_left" => Self::PanLeft,
            "pan_right" => Self::PanRight,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: HashMap<String, Command>,
}

impl Default for Keymap {
    fn default() -> Self {
        let mut bindings = HashMap::new();
        for (keys, command) in DEFAULTS {
            for key in keys.split(',') {
                let key = key.trim();
                if let Some(canonical) = parse_key(key).ok() {
                    bindings.insert(canonical, *command);
                }
            }
        }
        Self { bindings }
    }
}

impl Keymap {
    pub fn with_overrides(overrides: &HashMap<String, Vec<String>>) -> Result<Self, String> {
        let mut configured: Vec<(Command, Vec<String>)> = Vec::new();
        let mut claimed: HashMap<String, String> = HashMap::new();
        for (name, keys) in overrides {
            let command = Command::from_name(name)
                .ok_or_else(|| format!("unknown keymap action `{name}`"))?;
            let mut canonical_keys = Vec::new();
            for key in keys {
                let canonical = parse_key(key)
                    .map_err(|error| format!("invalid key `{key}` for `{name}`: {error}"))?;
                if let Some(previous) = claimed.insert(canonical.clone(), name.clone())
                    && &previous != name
                {
                    return Err(format!(
                        "key `{key}` is assigned to both `{previous}` and `{name}`"
                    ));
                }
                canonical_keys.push(canonical);
            }
            configured.push((command, canonical_keys));
        }

        let mut bindings = Self::default().bindings;
        for (command, _) in &configured {
            bindings.retain(|_, bound| bound != command);
        }
        for (command, keys) in configured {
            for key in keys {
                bindings.insert(key, command);
            }
        }
        Ok(Self { bindings })
    }

    pub fn command(&self, key: &KeyEvent) -> Option<Command> {
        self.bindings.get(&event_key(key)).copied()
    }

    /// Display labels for every key currently bound to `command`, defaults first.
    pub fn key_labels(&self, command: Command) -> Vec<String> {
        let mut labels = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (keys, bound) in DEFAULTS {
            if *bound != command {
                continue;
            }
            for key in keys.split(',') {
                if let Ok(canonical) = parse_key(key)
                    && self.bindings.get(&canonical) == Some(&command)
                    && seen.insert(canonical.clone())
                {
                    labels.push(display_key(&canonical));
                }
            }
        }
        let mut extra: Vec<String> = self
            .bindings
            .iter()
            .filter(|(_, bound)| **bound == command)
            .map(|(canonical, _)| canonical.clone())
            .filter(|canonical| seen.insert(canonical.clone()))
            .collect();
        extra.sort();
        labels.extend(extra.iter().map(|canonical| display_key(canonical)));
        labels
    }

    pub fn primary_key(&self, command: Command) -> Option<String> {
        self.key_labels(command).into_iter().next()
    }
}

/// Render a canonical key spec as a short human-readable label.
pub fn display_key(spec: &str) -> String {
    let mut rest = spec;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    while let Some((modifier, tail)) = rest.split_once('+') {
        match modifier {
            "ctrl" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ => break,
        }
        rest = tail;
    }
    let mut prefix = String::new();
    if ctrl {
        prefix.push_str("Ctrl-");
    }
    if alt {
        prefix.push_str("Alt-");
    }
    let name = if let Some(ch) = rest.strip_prefix("char:") {
        let Some(ch) = ch.chars().next() else {
            return prefix.trim_end_matches('-').to_string();
        };
        if ch.is_ascii_alphabetic() {
            if shift || ctrl || alt {
                ch.to_ascii_uppercase().to_string()
            } else {
                ch.to_string()
            }
        } else {
            if shift {
                prefix.push_str("Shift-");
            }
            ch.to_string()
        }
    } else {
        if shift && rest != "backtab" {
            prefix.push_str("Shift-");
        }
        match rest {
            "enter" => "Enter",
            "esc" => "Esc",
            "tab" => "Tab",
            "backtab" => "Shift-Tab",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "insert" => "Insert",
            "left" => "Left",
            "right" => "Right",
            "up" => "Up",
            "down" => "Down",
            "home" => "Home",
            "end" => "End",
            "pageup" => "PgUp",
            "pagedown" => "PgDn",
            "space" => "Space",
            other => other,
        }
        .to_string()
    };
    format!("{prefix}{name}")
}

const DEFAULTS: &[(&str, Command)] = &[
    ("q", Command::Quit),
    ("f1,?,h", Command::Help),
    (":", Command::CommandPalette),
    ("/", Command::Search),
    ("n", Command::SearchNext),
    ("N", Command::SearchPrev),
    ("ctrl+f", Command::SearchResults),
    ("e", Command::ToggleExplorer),
    ("o", Command::ToggleToc),
    ("a", Command::ToggleAscii),
    ("T", Command::ToggleTheme),
    ("r", Command::Reload),
    ("L", Command::Links),
    ("y", Command::CopyCode),
    ("Y", Command::CopyHoveredLink),
    ("w", Command::ToggleCodeWrap),
    ("ctrl+p", Command::QuickOpen),
    ("ctrl+r", Command::RecentFiles),
    ("ctrl+t", Command::TabList),
    ("ctrl+w", Command::CloseTab),
    ("W", Command::CloseOtherTabs),
    ("ctrl+alt+w", Command::CloseAllTabs),
    ("ctrl+right,ctrl+pagedown", Command::NextTab),
    ("ctrl+left,ctrl+pageup", Command::PrevTab),
    ("ctrl+b", Command::FileBookmarks),
    ("m", Command::DocumentBookmark),
    ("B", Command::DocumentBookmarks),
    ("M", Command::FileBookmark),
    ("alt+left,ctrl+o", Command::Back),
    ("alt+right,ctrl+n", Command::Forward),
    ("tab", Command::FocusNext),
    ("backtab", Command::FocusPrev),
    ("esc", Command::Cancel),
    ("j,down", Command::MoveDown),
    ("k,up", Command::MoveUp),
    ("d,ctrl+d", Command::HalfPageDown),
    ("u,ctrl+u", Command::HalfPageUp),
    ("space,pagedown,f", Command::PageDown),
    ("b,pageup", Command::PageUp),
    ("g,home", Command::Top),
    ("G,end", Command::Bottom),
    ("[", Command::PrevHeading),
    ("]", Command::NextHeading),
    ("{", Command::PrevChapter),
    ("}", Command::NextChapter),
    ("left", Command::ScrollLeft),
    ("right", Command::ScrollRight),
    ("l", Command::Expand),
    ("enter", Command::Open),
    ("backspace", Command::Parent),
    ("z", Command::TocDepth),
    ("H", Command::ToggleHidden),
    ("R", Command::RefreshTree),
    ("shift+left", Command::SelectLeft),
    ("shift+right", Command::SelectRight),
    ("shift+up", Command::SelectUp),
    ("shift+down", Command::SelectDown),
    ("shift+home", Command::SelectHome),
    ("shift+end", Command::SelectEnd),
    ("shift+pageup", Command::SelectPageUp),
    ("shift+pagedown", Command::SelectPageDown),
    ("ctrl+y", Command::CopySelection),
    ("alt+y", Command::CopySection),
    ("ctrl+alt+y", Command::CopyDocument),
    ("=", Command::ZoomIn),
    ("-", Command::ZoomOut),
    ("alt+h", Command::PanLeft),
    ("alt+l", Command::PanRight),
];

fn event_key(key: &KeyEvent) -> String {
    let mut modifiers = key.modifiers;
    let name = match key.code {
        KeyCode::Char(ch) => char_key(ch, &mut modifiers),
        KeyCode::F(number) => format!("f{number}"),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Esc => "esc".to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::BackTab => {
            modifiers.remove(KeyModifiers::SHIFT);
            "backtab".to_string()
        }
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Delete => "delete".to_string(),
        KeyCode::Insert => "insert".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        _ => return String::new(),
    };
    with_modifiers(&name, modifiers)
}

fn char_key(ch: char, modifiers: &mut KeyModifiers) -> String {
    if ch.is_alphabetic() {
        if ch.is_uppercase() && !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            *modifiers |= KeyModifiers::SHIFT;
        } else {
            modifiers.remove(KeyModifiers::SHIFT);
        }
        format!("char:{}", ch.to_lowercase())
    } else {
        modifiers.remove(KeyModifiers::SHIFT);
        if ch == ' ' {
            "space".to_string()
        } else {
            format!("char:{ch}")
        }
    }
}

fn with_modifiers(name: &str, modifiers: KeyModifiers) -> String {
    let mut output = String::new();
    if modifiers.contains(KeyModifiers::CONTROL) {
        output.push_str("ctrl+");
    }
    if modifiers.contains(KeyModifiers::ALT) {
        output.push_str("alt+");
    }
    if modifiers.contains(KeyModifiers::SHIFT) {
        output.push_str("shift+");
    }
    output.push_str(name);
    output
}

pub fn parse_key(spec: &str) -> Result<String, String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("empty key".to_string());
    }
    let mut modifiers = KeyModifiers::empty();
    let parts: Vec<&str> = spec.split('+').collect();
    let (key, modifier_parts) = parts
        .split_last()
        .map(|(key, modifiers)| (*key, modifiers))
        .ok_or_else(|| "empty key".to_string())?;
    for modifier in modifier_parts {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "alt" | "meta" => modifiers |= KeyModifiers::ALT,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            other => return Err(format!("unknown modifier `{other}`")),
        }
    }
    let name = match key.to_ascii_lowercase().as_str() {
        "enter" | "return" => "enter".to_string(),
        "esc" | "escape" => "esc".to_string(),
        "tab" => {
            if modifiers.contains(KeyModifiers::SHIFT) {
                modifiers.remove(KeyModifiers::SHIFT);
                "backtab".to_string()
            } else {
                "tab".to_string()
            }
        }
        "backtab" => "backtab".to_string(),
        "backspace" => "backspace".to_string(),
        "delete" | "del" => "delete".to_string(),
        "insert" | "ins" => "insert".to_string(),
        "left" => "left".to_string(),
        "right" => "right".to_string(),
        "up" => "up".to_string(),
        "down" => "down".to_string(),
        "home" => "home".to_string(),
        "end" => "end".to_string(),
        "pageup" | "pgup" => "pageup".to_string(),
        "pagedown" | "pgdn" => "pagedown".to_string(),
        "space" => "space".to_string(),
        _ => {
            let mut chars = key.chars();
            let Some(ch) = chars.next() else {
                return Err("empty key".to_string());
            };
            if chars.next().is_some() {
                if let Some(number) = key
                    .strip_prefix('f')
                    .or_else(|| key.strip_prefix('F'))
                    .and_then(|number| number.parse::<u8>().ok())
                {
                    format!("f{number}")
                } else {
                    return Err(format!("unknown key `{key}`"));
                }
            } else if ch.is_alphabetic() {
                if ch.is_uppercase()
                    && !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                {
                    modifiers |= KeyModifiers::SHIFT;
                    format!("char:{}", ch.to_lowercase())
                } else {
                    modifiers.remove(KeyModifiers::SHIFT);
                    format!("char:{}", ch.to_lowercase())
                }
            } else {
                modifiers.remove(KeyModifiers::SHIFT);
                if ch == ' ' {
                    "space".to_string()
                } else {
                    format!("char:{ch}")
                }
            }
        }
    };
    Ok(with_modifiers(&name, modifiers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn default_bindings_match_events() {
        let keymap = Keymap::default();
        assert_eq!(
            keymap.command(&key(KeyCode::Char('q'), KeyModifiers::NONE)),
            Some(Command::Quit)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Tab, KeyModifiers::NONE)),
            Some(Command::FocusNext)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('p'), KeyModifiers::CONTROL)),
            Some(Command::QuickOpen)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('z'), KeyModifiers::NONE)),
            Some(Command::TocDepth)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Left, KeyModifiers::ALT)),
            Some(Command::Back)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('L'), KeyModifiers::SHIFT)),
            Some(Command::Links)
        );
    }

    #[test]
    fn overrides_replace_action_keys() {
        let mut overrides = HashMap::new();
        overrides.insert("help".to_string(), vec!["x".to_string()]);
        overrides.insert("quit".to_string(), vec!["ctrl+q".to_string()]);
        let keymap = Keymap::with_overrides(&overrides).unwrap();
        assert_eq!(
            keymap.command(&key(KeyCode::Char('x'), KeyModifiers::NONE)),
            Some(Command::Help)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('?'), KeyModifiers::SHIFT)),
            None
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('h'), KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('q'), KeyModifiers::CONTROL)),
            Some(Command::Quit)
        );
        assert_eq!(
            keymap.command(&key(KeyCode::Char('q'), KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn rejects_unknown_actions_and_duplicate_keys() {
        let mut overrides = HashMap::new();
        overrides.insert("does_not_exist".to_string(), vec!["x".to_string()]);
        assert!(Keymap::with_overrides(&overrides).is_err());

        let mut overrides = HashMap::new();
        overrides.insert("help".to_string(), vec!["x".to_string()]);
        overrides.insert("search".to_string(), vec!["x".to_string()]);
        assert!(Keymap::with_overrides(&overrides).is_err());
    }

    #[test]
    fn displays_keys_for_palette() {
        let keymap = Keymap::default();
        assert_eq!(
            keymap.key_labels(Command::CopySelection),
            vec!["Ctrl-Y".to_string()]
        );
        assert_eq!(keymap.key_labels(Command::CopyCode), vec!["y".to_string()]);
        assert_eq!(
            keymap.key_labels(Command::NextTab),
            vec!["Ctrl-Right".to_string(), "Ctrl-PgDn".to_string()]
        );
        assert_eq!(keymap.key_labels(Command::Quit), vec!["q".to_string()]);
    }

    #[test]
    fn formats_key_labels() {
        assert_eq!(display_key("char:y"), "y");
        assert_eq!(display_key("shift+char:l"), "L");
        assert_eq!(display_key("ctrl+alt+char:y"), "Ctrl-Alt-Y");
        assert_eq!(display_key("shift+left"), "Shift-Left");
        assert_eq!(display_key("backtab"), "Shift-Tab");
        assert_eq!(display_key("char::"), ":");
        assert_eq!(display_key("space"), "Space");
    }

    #[test]
    fn overrides_change_palette_labels() {
        let mut overrides = HashMap::new();
        overrides.insert("copy_selection".to_string(), vec!["ctrl+k".to_string()]);
        let keymap = Keymap::with_overrides(&overrides).unwrap();
        assert_eq!(
            keymap.key_labels(Command::CopySelection),
            vec!["Ctrl-K".to_string()]
        );
    }

    #[test]
    fn command_catalog_has_labels() {
        assert!(Command::ALL.len() >= 55);
        assert!(
            Command::ALL
                .iter()
                .all(|command| !command.label().is_empty())
        );
        for (_, command) in DEFAULTS {
            assert!(
                Command::ALL.contains(command),
                "{command:?} missing from ALL"
            );
        }
    }

    #[test]
    fn parses_key_specs() {
        assert_eq!(parse_key("Ctrl+P").unwrap(), "ctrl+char:p");
        assert_eq!(parse_key("shift+tab").unwrap(), "backtab");
        assert_eq!(parse_key("L").unwrap(), "shift+char:l");
        assert_eq!(parse_key("space").unwrap(), "space");
        assert!(parse_key("hyper+x").is_err());
        assert!(parse_key("nope").is_err());
    }
}
