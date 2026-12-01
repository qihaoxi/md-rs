use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme as SynTheme, ThemeSet};
use syntect::parsing::SyntaxSet;
use unicode_width::UnicodeWidthStr;

use crate::theme::Theme;

fn syntax_theme(light: bool, code_theme: Option<&str>) -> SynTheme {
    let themes = ThemeSet::load_defaults();
    let fallback = if light {
        "InspiredGitHub"
    } else {
        "base16-ocean.dark"
    };
    let preferred = code_theme.unwrap_or(fallback);
    themes
        .themes
        .get(preferred)
        .or_else(|| themes.themes.get(fallback))
        .or_else(|| themes.themes.values().next())
        .cloned()
        .unwrap_or_default()
}

pub struct Highlighter {
    syntaxes: SyntaxSet,
    theme: SynTheme,
    code_theme: Option<String>,
}

impl Highlighter {
    pub fn new(light: bool) -> Self {
        Self::with_theme(light, None)
    }

    pub fn with_theme(light: bool, code_theme: Option<&str>) -> Self {
        let syntaxes = SyntaxSet::load_defaults_newlines();
        Self {
            syntaxes,
            theme: syntax_theme(light, code_theme),
            code_theme: code_theme.map(str::to_string),
        }
    }

    /// Swap the syntax theme without reloading the (expensive) syntax set.
    pub fn set_light(&mut self, light: bool) {
        self.theme = syntax_theme(light, self.code_theme.as_deref());
    }

    pub fn highlight(
        &self,
        code: &str,
        lang: Option<&str>,
        width: usize,
        theme: &Theme,
    ) -> Vec<Line<'static>> {
        let width = width.max(1);
        let syntax = self.syntax_for(lang);

        let pad_left = if width >= 4 { 2 } else { 0 };
        let content_width = width.saturating_sub(pad_left);
        let mut out = Vec::new();

        let source = if code.is_empty() { "" } else { code };
        let mut lines: Vec<&str> = source.lines().collect();
        if lines.is_empty() {
            lines.push("");
        }

        if let Some(syntax) = syntax {
            let mut highlighter = HighlightLines::new(syntax, &self.theme);
            for line in lines {
                let with_newline = format!("{line}\n");
                let ranges = highlighter
                    .highlight_line(&with_newline, &self.syntaxes)
                    .unwrap_or_default();
                let mut spans = Vec::new();
                let mut used = 0usize;
                for (style, text) in ranges {
                    let text = text.trim_end_matches(['\n', '\r']);
                    if text.is_empty() {
                        continue;
                    }
                    let style = syntect_style(style, theme);
                    if let Some((kept, truncated)) =
                        truncate_str(text, content_width.saturating_sub(used))
                    {
                        if !kept.is_empty() {
                            used += UnicodeWidthStr::width(kept.as_str());
                            spans.push(Span::styled(kept, style));
                        }
                        if truncated {
                            spans.push(Span::styled("…", Style::default().fg(theme.faint)));
                            break;
                        }
                    }
                    if used >= content_width {
                        break;
                    }
                }
                out.push(finish_line(spans, pad_left, width, theme));
            }
        } else {
            for line in lines {
                let mut spans = Vec::new();
                let mut used = 0usize;
                if let Some((kept, truncated)) = truncate_str(line, content_width) {
                    if !kept.is_empty() {
                        spans.push(Span::styled(
                            kept.to_string(),
                            Style::default().fg(theme.fg),
                        ));
                        used += UnicodeWidthStr::width(kept.as_str());
                    }
                    if truncated {
                        spans.push(Span::styled("…", Style::default().fg(theme.faint)));
                    }
                }
                let _ = used;
                out.push(finish_line(spans, pad_left, width, theme));
            }
        }

        out
    }

    /// Like [`Highlighter::highlight`], but wraps long source lines instead of
    /// truncating them, so every character remains visible/searchable/copyable.
    pub fn highlight_wrapped(
        &self,
        code: &str,
        lang: Option<&str>,
        width: usize,
        theme: &Theme,
    ) -> Vec<Line<'static>> {
        let width = width.max(1);
        let pad_left = if width >= 4 { 2 } else { 0 };
        let content_width = width.saturating_sub(pad_left).max(1);
        let syntax = self.syntax_for(lang);

        let source = if code.is_empty() { "" } else { code };
        let mut lines: Vec<&str> = source.lines().collect();
        if lines.is_empty() {
            lines.push("");
        }

        let mut out = Vec::new();
        if let Some(syntax) = syntax {
            let mut highlighter = HighlightLines::new(syntax, &self.theme);
            for line in lines {
                let with_newline = format!("{line}\n");
                let ranges = highlighter
                    .highlight_line(&with_newline, &self.syntaxes)
                    .unwrap_or_default();
                let styled: Vec<(Style, String)> = ranges
                    .into_iter()
                    .map(|(style, text)| {
                        (
                            syntect_style(style, theme),
                            text.trim_end_matches(['\n', '\r']).to_string(),
                        )
                    })
                    .filter(|(_, text)| !text.is_empty())
                    .collect();
                out.extend(wrap_styled_line(
                    &styled,
                    content_width,
                    pad_left,
                    width,
                    theme,
                ));
            }
        } else {
            for line in lines {
                out.extend(wrap_styled_line(
                    &[(Style::default().fg(theme.fg), line.to_string())],
                    content_width,
                    pad_left,
                    width,
                    theme,
                ));
            }
        }
        out
    }

    fn syntax_for(&self, lang: Option<&str>) -> Option<&syntect::parsing::SyntaxReference> {
        let lang = lang?.trim();
        if lang.is_empty() || matches!(lang, "text" | "txt" | "plain" | "plaintext") {
            None
        } else {
            self.syntaxes
                .find_syntax_by_token(lang)
                .or_else(|| self.syntaxes.find_syntax_by_extension(lang))
        }
    }
}

fn wrap_styled_line(
    styled: &[(Style, String)],
    content_width: usize,
    pad_left: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;

    for (style, text) in styled {
        for ch in text.chars() {
            if ch == '\t' {
                let spaces = 4 - (used % 4);
                for _ in 0..spaces {
                    push_styled_char(&mut spans, ' ', *style);
                    used += 1;
                    if used >= content_width {
                        out.push(finish_line(
                            std::mem::take(&mut spans),
                            pad_left,
                            width,
                            theme,
                        ));
                        used = 0;
                    }
                }
                continue;
            }
            let char_width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used > 0 && used + char_width > content_width {
                out.push(finish_line(
                    std::mem::take(&mut spans),
                    pad_left,
                    width,
                    theme,
                ));
                used = 0;
            }
            push_styled_char(&mut spans, ch, *style);
            used += char_width;
            if used >= content_width {
                out.push(finish_line(
                    std::mem::take(&mut spans),
                    pad_left,
                    width,
                    theme,
                ));
                used = 0;
            }
        }
    }

    if used > 0 || !spans.is_empty() || out.is_empty() {
        out.push(finish_line(spans, pad_left, width, theme));
    }
    out
}

fn push_styled_char(spans: &mut Vec<Span<'static>>, ch: char, style: Style) {
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.content.to_mut().push(ch);
        return;
    }
    spans.push(Span::styled(ch.to_string(), style));
}

pub fn code_theme_exists(name: &str) -> bool {
    ThemeSet::load_defaults().themes.contains_key(name)
}

impl Default for Highlighter {
    fn default() -> Self {
        Self::new(false)
    }
}

fn finish_line(
    mut spans: Vec<Span<'static>>,
    pad_left: usize,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if pad_left > 0 {
        spans.insert(0, Span::raw(" ".repeat(pad_left)));
    }
    let used: usize = spans.iter().map(|span| span.width()).sum();
    if used < width {
        spans.push(Span::raw(" ".repeat(width - used)));
    }
    Line::from(spans).style(Style::default().bg(theme.code_bg))
}

fn syntect_style(style: syntect::highlighting::Style, theme: &Theme) -> Style {
    let mut out = if theme.no_color {
        Style::default().fg(theme.fg)
    } else {
        Style::default().fg(Color::Rgb(
            style.foreground.r,
            style.foreground.g,
            style.foreground.b,
        ))
    };
    if style.font_style.contains(FontStyle::BOLD) {
        out = out.add_modifier(Modifier::BOLD);
    }
    if style.font_style.contains(FontStyle::ITALIC) {
        out = out.add_modifier(Modifier::ITALIC);
    }
    if style.font_style.contains(FontStyle::UNDERLINE) {
        out = out.add_modifier(Modifier::UNDERLINED);
    }
    out
}

/// Returns `(kept, truncated)`. If the string fits, `truncated` is false.
fn truncate_str(input: &str, width: usize) -> Option<(String, bool)> {
    if width == 0 {
        return Some((String::new(), !input.is_empty()));
    }
    let total = UnicodeWidthStr::width(input);
    if total <= width {
        return Some((input.to_string(), false));
    }
    let budget = width.saturating_sub(1);
    let mut kept = String::new();
    let mut used = 0usize;
    for ch in input.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > budget {
            break;
        }
        kept.push(ch);
        used += w;
    }
    Some((kept, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_and_pads_to_width() {
        let highlighter = Highlighter::new(false);
        let theme = Theme::dark();
        let lines = highlighter.highlight(
            "fn main() {\n    println!(\"hi\");\n}",
            Some("rust"),
            40,
            &theme,
        );
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert_eq!(line.width(), 40);
        }
    }

    #[test]
    fn wrapped_highlight_keeps_all_text() {
        let highlighter = Highlighter::new(false);
        let theme = Theme::dark();
        let code = "x".repeat(60);
        let lines = highlighter.highlight_wrapped(&code, None, 20, &theme);
        assert!(lines.len() > 1);
        let joined = lines.iter().map(ToString::to_string).collect::<String>();
        assert_eq!(joined.matches('x').count(), 60);
        assert!(!joined.contains('…'));
        assert!(lines.iter().all(|line| line.width() <= 20));
    }

    #[test]
    fn wrapped_highlight_preserves_indentation() {
        let highlighter = Highlighter::new(false);
        let theme = Theme::dark();
        let lines = highlighter.highlight_wrapped("    let value = 1;", Some("rust"), 12, &theme);
        let joined: String = lines
            .iter()
            .map(|line| {
                let text = line.to_string();
                text.chars()
                    .skip(2)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect();
        assert_eq!(joined, "    let value = 1;");
    }

    #[test]
    fn truncates_long_lines() {
        let highlighter = Highlighter::new(false);
        let theme = Theme::dark();
        let long = "x".repeat(200);
        let lines = highlighter.highlight(&long, None, 20, &theme);
        assert!(lines[0].width() <= 20);
        assert!(lines[0].spans.iter().any(|s| s.content.contains('…')));
    }
}
