use ratatui::style::{Color, Modifier, Style};

use crate::doc::InlineStyle;

#[derive(Debug, Clone)]
pub struct Theme {
    pub light: bool,
    pub no_color: bool,
    pub fg: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub link: Color,
    pub code_fg: Color,
    pub code_bg: Color,
    pub quote: Color,
    pub border: Color,
    pub error: Color,
    pub warning: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub panel_bg: Color,
    pub search_bg: Color,
    pub search_fg: Color,
    pub search_current_bg: Color,
    pub search_current_fg: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            light: false,
            no_color: false,
            fg: Color::Rgb(0xd8, 0xde, 0xe9),
            muted: Color::Rgb(0x8b, 0x95, 0xa8),
            faint: Color::Rgb(0x5c, 0x66, 0x7a),
            accent: Color::Rgb(0x88, 0xc0, 0xd0),
            accent_alt: Color::Rgb(0xb4, 0x8e, 0xad),
            link: Color::Rgb(0x8f, 0xbc, 0xbb),
            code_fg: Color::Rgb(0xeb, 0xcb, 0x8b),
            code_bg: Color::Rgb(0x27, 0x2d, 0x38),
            quote: Color::Rgb(0x7c, 0x88, 0xa8),
            border: Color::Rgb(0x4c, 0x56, 0x6a),
            error: Color::Rgb(0xbf, 0x61, 0x6a),
            warning: Color::Rgb(0xeb, 0xcb, 0x8b),
            status_bg: Color::Rgb(0x2e, 0x34, 0x40),
            status_fg: Color::Rgb(0xd8, 0xde, 0xe9),
            panel_bg: Color::Rgb(0x23, 0x28, 0x31),
            search_bg: Color::Rgb(0xeb, 0xcb, 0x8b),
            search_fg: Color::Rgb(0x1e, 0x22, 0x2b),
            search_current_bg: Color::Rgb(0xd0, 0x87, 0x70),
            search_current_fg: Color::Rgb(0x1e, 0x22, 0x2b),
            selection_bg: Color::Rgb(0x43, 0x4c, 0x5e),
            selection_fg: Color::Rgb(0xe5, 0xe9, 0xf0),
        }
    }

    pub fn light() -> Self {
        Self {
            light: true,
            no_color: false,
            fg: Color::Rgb(0x2e, 0x34, 0x40),
            muted: Color::Rgb(0x5c, 0x66, 0x7a),
            faint: Color::Rgb(0x8b, 0x95, 0xa8),
            accent: Color::Rgb(0x2b, 0x6c, 0x8a),
            accent_alt: Color::Rgb(0x8f, 0x4b, 0x83),
            link: Color::Rgb(0x0f, 0x6c, 0x7a),
            code_fg: Color::Rgb(0x8b, 0x36, 0x00),
            code_bg: Color::Rgb(0xea, 0xef, 0xf5),
            quote: Color::Rgb(0x5c, 0x66, 0x7a),
            border: Color::Rgb(0xb4, 0xbe, 0xc9),
            error: Color::Rgb(0xa3, 0x2b, 0x35),
            warning: Color::Rgb(0x8b, 0x5c, 0x00),
            status_bg: Color::Rgb(0xdf, 0xe6, 0xee),
            status_fg: Color::Rgb(0x2e, 0x34, 0x40),
            panel_bg: Color::Rgb(0xf0, 0xf3, 0xf7),
            search_bg: Color::Rgb(0xff, 0xe0, 0x8a),
            search_fg: Color::Rgb(0x2e, 0x34, 0x40),
            search_current_bg: Color::Rgb(0xff, 0xb3, 0x8a),
            search_current_fg: Color::Rgb(0x2e, 0x34, 0x40),
            selection_bg: Color::Rgb(0xcf, 0xd8, 0xe3),
            selection_fg: Color::Rgb(0x2e, 0x34, 0x40),
        }
    }

    /// Terminal-default colors, relying on bold/underline/reverse attributes.
    pub fn monochrome(light: bool) -> Self {
        let mut theme = if light { Self::light() } else { Self::dark() };
        theme.no_color = true;
        theme.fg = Color::Reset;
        theme.muted = Color::Reset;
        theme.faint = Color::Reset;
        theme.accent = Color::Reset;
        theme.accent_alt = Color::Reset;
        theme.link = Color::Reset;
        theme.code_fg = Color::Reset;
        theme.code_bg = Color::Reset;
        theme.quote = Color::Reset;
        theme.border = Color::Reset;
        theme.error = Color::Reset;
        theme.warning = Color::Reset;
        theme.status_bg = Color::Reset;
        theme.status_fg = Color::Reset;
        theme.panel_bg = Color::Reset;
        theme.search_bg = Color::Reset;
        theme.search_fg = Color::Reset;
        theme.search_current_bg = Color::Reset;
        theme.search_current_fg = Color::Reset;
        theme.selection_bg = Color::Reset;
        theme.selection_fg = Color::Reset;
        theme
    }

    pub fn text(&self) -> Style {
        Style::default().fg(self.fg)
    }

    pub fn heading(&self, level: u8) -> Style {
        match level {
            1 => Style::default()
                .fg(self.accent)
                .add_modifier(Modifier::BOLD),
            2 => Style::default()
                .fg(self.accent)
                .add_modifier(Modifier::BOLD),
            3 => Style::default().fg(self.link).add_modifier(Modifier::BOLD),
            4 => Style::default()
                .fg(self.accent_alt)
                .add_modifier(Modifier::BOLD),
            5 => Style::default().fg(self.muted).add_modifier(Modifier::BOLD),
            _ => Style::default().fg(self.muted).add_modifier(Modifier::BOLD),
        }
    }

    pub fn inline_style(&self, base: Style, inline: &InlineStyle) -> Style {
        let mut style = base;
        if inline.bold {
            style = style.add_modifier(Modifier::BOLD);
        }
        if inline.italic {
            style = style.add_modifier(Modifier::ITALIC);
        }
        if inline.strike {
            style = style.add_modifier(Modifier::CROSSED_OUT);
        }
        if inline.code {
            style = style.fg(self.code_fg).bg(self.code_bg);
        }
        if inline.link.is_some() {
            style = style.fg(self.link).add_modifier(Modifier::UNDERLINED);
        }
        style
    }

    pub fn quote_border(&self) -> Style {
        Style::default().fg(self.quote)
    }

    pub fn message(&self) -> Style {
        Style::default().fg(self.muted)
    }

    pub fn caption(&self) -> Style {
        Style::default()
            .fg(self.muted)
            .add_modifier(Modifier::ITALIC)
    }

    pub fn selection_style(&self) -> Style {
        if self.no_color {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().fg(self.selection_fg).bg(self.selection_bg)
        }
    }

    pub fn search_style(&self, current: bool) -> Style {
        if self.no_color {
            let style = Style::default().add_modifier(Modifier::REVERSED);
            return if current {
                style.add_modifier(Modifier::BOLD)
            } else {
                style
            };
        }
        let (fg, bg) = if current {
            (self.search_current_fg, self.search_current_bg)
        } else {
            (self.search_fg, self.search_bg)
        };
        Style::default().fg(fg).bg(bg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monochrome_uses_terminal_defaults() {
        let theme = Theme::monochrome(false);
        assert!(theme.no_color);
        assert_eq!(theme.fg, Color::Reset);
        assert_eq!(theme.panel_bg, Color::Reset);
        assert_eq!(theme.code_bg, Color::Reset);
        assert_eq!(theme.selection_bg, Color::Reset);
    }
}
