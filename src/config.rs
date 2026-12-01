use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ratatui::style::Color;
use serde::Deserialize;

use crate::doc::SourceStyle;
use crate::highlight;
use crate::keymap::Keymap;
use crate::theme::Theme;
use crate::ui::UiMetrics;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub ui: UiConfig,
    pub theme: ThemeConfig,
    pub keys: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    pub theme: Option<String>,
    pub code_theme: Option<String>,
    pub max_content_width: Option<u16>,
    pub explorer_width: Option<u16>,
    pub toc_width: Option<u16>,
    pub explorer_open: Option<bool>,
    pub toc_open: Option<bool>,
    pub show_hidden: Option<bool>,
    pub respect_gitignore: Option<bool>,
    pub follow_symlinks: Option<bool>,
    pub code_labels: Option<bool>,
    pub code_line_numbers: Option<bool>,
    pub source_style: Option<String>,
    pub toc_max_level: Option<u8>,
    pub sticky_heading: Option<bool>,
    pub print_width: Option<u16>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeConfig {
    pub fg: Option<String>,
    pub muted: Option<String>,
    pub faint: Option<String>,
    pub accent: Option<String>,
    pub accent_alt: Option<String>,
    pub link: Option<String>,
    pub code_fg: Option<String>,
    pub code_bg: Option<String>,
    pub quote: Option<String>,
    pub border: Option<String>,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub status_bg: Option<String>,
    pub status_fg: Option<String>,
    pub panel_bg: Option<String>,
    pub search_bg: Option<String>,
    pub search_fg: Option<String>,
    pub search_current_bg: Option<String>,
    pub search_current_fg: Option<String>,
    pub selection_bg: Option<String>,
    pub selection_fg: Option<String>,
}

pub struct ResolvedConfig {
    pub theme: Theme,
    /// Pre-resolved variants used when switching themes at runtime.
    pub theme_dark: Theme,
    pub theme_light: Theme,
    pub code_theme: Option<String>,
    pub explorer_open: Option<bool>,
    pub toc_open: Option<bool>,
    pub show_hidden: bool,
    pub respect_gitignore: bool,
    pub follow_symlinks: bool,
    pub code_labels: bool,
    pub code_line_numbers: bool,
    pub source_style: SourceStyle,
    pub toc_max_level: u8,
    pub sticky_heading: bool,
    pub print_width: Option<u16>,
    pub keymap: Keymap,
    pub metrics: UiMetrics,
}

impl Config {
    pub fn load(explicit: Option<&Path>) -> Result<Self> {
        let env_path = std::env::var_os("MD_RS_CONFIG").map(PathBuf::from);
        let (path, required) = if let Some(path) = explicit {
            (path.to_path_buf(), true)
        } else if let Some(path) = env_path {
            (path, true)
        } else if let Some(dir) = dirs::config_dir() {
            (dir.join("md-rs/config.toml"), false)
        } else {
            return Ok(Self::default());
        };
        if !path.is_file() {
            if required {
                bail!("config file not found: {}", path.display());
            }
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path)
            .with_context(|| format!("cannot read config {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("invalid config {}", path.display()))
    }

    pub fn resolve(self, cli_theme: Option<&str>) -> Result<ResolvedConfig> {
        let theme_name = cli_theme
            .or(self.ui.theme.as_deref())
            .unwrap_or("dark")
            .to_ascii_lowercase();
        let theme_name = if theme_name == "auto" {
            auto_theme_name().to_string()
        } else {
            theme_name
        };
        if !matches!(theme_name.as_str(), "dark" | "light") {
            bail!("unknown theme `{theme_name}` (use dark, light or auto)");
        }
        let mut theme_dark = Theme::dark();
        let mut theme_light = Theme::light();
        self.theme.apply(&mut theme_dark)?;
        self.theme.apply(&mut theme_light)?;
        if std::env::var_os("NO_COLOR").is_some() {
            theme_dark = Theme::monochrome(false);
            theme_light = Theme::monochrome(true);
        }
        let theme = if theme_name == "light" {
            theme_light.clone()
        } else {
            theme_dark.clone()
        };

        let code_theme = self.ui.code_theme.clone();
        if let Some(name) = &code_theme
            && !highlight::code_theme_exists(name)
        {
            bail!("unknown code theme `{name}`");
        }

        let max_content_width = self.ui.max_content_width.unwrap_or(110);
        if !(20..=500).contains(&max_content_width) {
            bail!("ui.max_content_width must be between 20 and 500");
        }
        let explorer_width = self.ui.explorer_width;
        let toc_width = self.ui.toc_width;
        for (name, width) in [
            ("ui.explorer_width", explorer_width),
            ("ui.toc_width", toc_width),
        ] {
            if let Some(width) = width
                && !(8..=120).contains(&width)
            {
                bail!("{name} must be between 8 and 120");
            }
        }
        let show_hidden = self.ui.show_hidden.unwrap_or(false);
        let respect_gitignore = self.ui.respect_gitignore.unwrap_or(true);
        let follow_symlinks = self.ui.follow_symlinks.unwrap_or(false);
        let code_labels = self.ui.code_labels.unwrap_or(true);
        let code_line_numbers = self.ui.code_line_numbers.unwrap_or(false);
        let source_style = match self.ui.source_style.as_deref() {
            Some(value) => SourceStyle::parse(value).ok_or_else(|| {
                anyhow::anyhow!(
                    "invalid ui.source_style `{value}`; use full, header, numbers or plain"
                )
            })?,
            None => SourceStyle::default(),
        };
        let toc_max_level = self.ui.toc_max_level.unwrap_or(0);
        if toc_max_level > 6 {
            bail!("ui.toc_max_level must be between 0 and 6");
        }
        let sticky_heading = self.ui.sticky_heading.unwrap_or(true);
        let print_width = self.ui.print_width;
        if let Some(width) = print_width
            && !(20..=500).contains(&width)
        {
            bail!("ui.print_width must be between 20 and 500");
        }

        let keymap = Keymap::with_overrides(&self.keys).map_err(|error| anyhow::anyhow!(error))?;

        Ok(ResolvedConfig {
            theme,
            theme_dark,
            theme_light,
            code_theme,
            explorer_open: self.ui.explorer_open,
            toc_open: self.ui.toc_open,
            show_hidden,
            respect_gitignore,
            follow_symlinks,
            code_labels,
            code_line_numbers,
            source_style,
            toc_max_level,
            sticky_heading,
            print_width,
            keymap,
            metrics: UiMetrics {
                max_content_width,
                explorer_width,
                toc_width,
                ..UiMetrics::default()
            },
        })
    }
}

impl ThemeConfig {
    fn apply(&self, theme: &mut Theme) -> Result<()> {
        macro_rules! apply {
            ($field:ident, $name:literal) => {
                if let Some(value) = &self.$field {
                    theme.$field =
                        parse_color(value).with_context(|| format!("invalid theme.{}", $name))?;
                }
            };
        }
        apply!(fg, "fg");
        apply!(muted, "muted");
        apply!(faint, "faint");
        apply!(accent, "accent");
        apply!(accent_alt, "accent_alt");
        apply!(link, "link");
        apply!(code_fg, "code_fg");
        apply!(code_bg, "code_bg");
        apply!(quote, "quote");
        apply!(border, "border");
        apply!(error, "error");
        apply!(warning, "warning");
        apply!(status_bg, "status_bg");
        apply!(status_fg, "status_fg");
        apply!(panel_bg, "panel_bg");
        apply!(search_bg, "search_bg");
        apply!(search_fg, "search_fg");
        apply!(search_current_bg, "search_current_bg");
        apply!(search_current_fg, "search_current_fg");
        apply!(selection_bg, "selection_bg");
        apply!(selection_fg, "selection_fg");
        Ok(())
    }
}

fn auto_theme_name() -> &'static str {
    if std::env::var("TERM_BACKGROUND").is_ok_and(|value| value.eq_ignore_ascii_case("light")) {
        return "light";
    }
    if let Ok(value) = std::env::var("COLORFGBG")
        && let Some(light) = background_is_light(&value)
    {
        return if light { "light" } else { "dark" };
    }
    "dark"
}

fn background_is_light(colorfgbg: &str) -> Option<bool> {
    let background = colorfgbg.rsplit(';').next()?.trim().parse::<u8>().ok()?;
    Some(matches!(background, 7 | 9..=15))
}

fn parse_color(value: &str) -> Result<Color> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        if !hex.is_ascii() {
            bail!("invalid color `{value}` (use #rrggbb)");
        }
        let (r, g, b) = match hex.len() {
            3 => {
                let parse = |index: usize| {
                    u8::from_str_radix(&hex[index..=index].repeat(2), 16)
                        .map_err(|_| anyhow::anyhow!("invalid color `{value}`"))
                };
                (parse(0)?, parse(1)?, parse(2)?)
            }
            6 => {
                let parse = |range: std::ops::Range<usize>| {
                    u8::from_str_radix(&hex[range], 16)
                        .map_err(|_| anyhow::anyhow!("invalid color `{value}`"))
                };
                (parse(0..2)?, parse(2..4)?, parse(4..6)?)
            }
            _ => bail!("invalid color `{value}` (use #rrggbb)"),
        };
        return Ok(Color::Rgb(r, g, b));
    }
    Ok(match value.to_ascii_lowercase().as_str() {
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "gray" | "grey" => Color::Gray,
        "darkgray" | "darkgrey" => Color::DarkGray,
        "lightred" => Color::LightRed,
        "lightgreen" => Color::LightGreen,
        "lightyellow" => Color::LightYellow,
        "lightblue" => Color::LightBlue,
        "lightmagenta" => Color::LightMagenta,
        "lightcyan" => Color::LightCyan,
        "white" => Color::White,
        "reset" => Color::Reset,
        other => bail!("unknown color `{other}`"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_light_and_dark_backgrounds() {
        assert_eq!(background_is_light("15;0"), Some(false));
        assert_eq!(background_is_light("0;15"), Some(true));
        assert_eq!(background_is_light("0;7"), Some(true));
        assert_eq!(background_is_light("0;8"), Some(false));
        assert_eq!(background_is_light("garbage"), None);
    }

    #[test]
    fn parses_config_and_overrides() {
        let config: Config = toml::from_str(
            r##"
[ui]
theme = "light"
code_theme = "InspiredGitHub"
max_content_width = 90
explorer_open = false
toc_max_level = 3
sticky_heading = false
show_hidden = true
follow_symlinks = true
code_labels = false
code_line_numbers = true
source_style = "plain"
[theme]
accent = "#ff0000"
[keys]
help = ["F1"]
"##,
        )
        .unwrap();
        let resolved = config.resolve(None).unwrap();
        assert!(resolved.theme.light);
        assert_eq!(resolved.theme.accent, Color::Rgb(255, 0, 0));
        // Both runtime variants keep the configured overrides.
        assert!(resolved.theme_light.light);
        assert!(!resolved.theme_dark.light);
        assert_eq!(resolved.theme_dark.accent, Color::Rgb(255, 0, 0));
        assert_eq!(resolved.metrics.max_content_width, 90);
        assert_eq!(resolved.explorer_open, Some(false));
        assert_eq!(resolved.toc_max_level, 3);
        assert!(resolved.show_hidden);
        assert!(resolved.follow_symlinks);
        assert!(!resolved.code_labels);
        assert!(resolved.code_line_numbers);
        assert_eq!(resolved.source_style, SourceStyle::Plain);
        assert!(!resolved.sticky_heading);
        assert_eq!(
            resolved.keymap.command(&crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::F(1),
                crossterm::event::KeyModifiers::NONE
            )),
            Some(crate::keymap::Command::Help)
        );
    }

    #[test]
    fn rejects_unknown_fields_and_bad_values() {
        assert!(toml::from_str::<Config>("[ui]\nunknown = 1\n").is_err());
        let config: Config = toml::from_str("[ui]\nmax_content_width = 2\n").unwrap();
        assert!(config.resolve(None).is_err());
        let config: Config = toml::from_str("[theme]\naccent = \"not-a-color\"\n").unwrap();
        assert!(config.resolve(None).is_err());
        let config: Config = toml::from_str("[keys]\nhelp = [\"ctrl+nope\"]\n").unwrap();
        assert!(config.resolve(None).is_err());
    }

    #[test]
    fn parses_colors() {
        assert_eq!(parse_color("#abc").unwrap(), Color::Rgb(170, 187, 204));
        assert_eq!(parse_color("#102030").unwrap(), Color::Rgb(16, 32, 48));
        assert_eq!(parse_color("lightblue").unwrap(), Color::LightBlue);
        assert!(parse_color("#12").is_err());
        assert!(parse_color("chartreuse").is_err());
    }
}
