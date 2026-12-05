use std::io::{self, Write};

use anyhow::Result;
use ratatui::style::{Color, Modifier, Style};
use ratatui_image::FontSize;
use unicode_width::UnicodeWidthChar;

use crate::diagrams::{self, TextState};
use crate::doc::Document;
use crate::highlight::Highlighter;
use crate::layout::{Layout, LayoutConfig, RenderMode, layout_document_limited};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, Default)]
pub struct PrintOptions {
    pub toc: bool,
    pub line_numbers: bool,
    /// Zero-based, end-exclusive.
    pub start: Option<usize>,
    pub end: Option<usize>,
}

impl PrintOptions {
    pub fn bounds(self, total: usize) -> (usize, usize) {
        let start = self.start.unwrap_or(0).min(total);
        let end = self.end.unwrap_or(total).min(total).max(start);
        (start, end)
    }
}

pub fn build_layout(
    document: &Document,
    width: u16,
    theme: &Theme,
    code_theme: Option<&str>,
    ascii_diagrams: bool,
    no_images: bool,
    max_lines: Option<usize>,
) -> Layout {
    let highlighter = Highlighter::with_theme(theme.light, code_theme);
    let slots = std::collections::HashMap::new();
    let mut texts = std::collections::HashMap::new();
    let allow_forced_ascii = !no_images || ascii_diagrams;
    let mermaid_text_fallback = !diagrams::mermaid_available();
    for (id, kind, source, forced_ascii, _alt) in document.diagrams() {
        if ascii_diagrams
            || (forced_ascii && allow_forced_ascii)
            || (kind == crate::doc::DiagramKind::Mermaid && mermaid_text_fallback)
        {
            let state = match diagrams::render_text(kind, &source) {
                Ok(text) => TextState::Ready(text),
                Err(error) => TextState::Failed(format!("{error:#}")),
            };
            texts.insert(id, state);
        }
    }
    layout_document_limited(
        document,
        LayoutConfig {
            width: width.max(1),
            mode: RenderMode::Print,
            font: FontSize::new(10, 20),
            images: false,
            ascii_diagrams,
            allow_forced_ascii,
            mermaid_text_fallback,
            wrap_code: true,
            image_zoom: 100,
            code_scroll: 0,
            code_labels: false,
            code_line_numbers: false,
        },
        &slots,
        &texts,
        theme,
        &highlighter,
        max_lines,
    )
}

pub fn print_layout(
    layout: &Layout,
    color: bool,
    hyperlinks: bool,
    options: PrintOptions,
) -> Result<()> {
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let (start, end) = options.bounds(layout.lines.len());
    if options.toc {
        for entry in &layout.outline {
            if entry.line >= start && entry.line < end {
                writeln!(
                    out,
                    "{}{}  [L{}]",
                    "  ".repeat(entry.level.saturating_sub(1) as usize),
                    entry.title,
                    entry.line + 1
                )?;
            }
        }
        if !layout.outline.is_empty() {
            writeln!(out)?;
        }
    }
    let number_width = if options.line_numbers {
        (end.max(1)).to_string().len()
    } else {
        0
    };
    for (line_index, line) in layout
        .lines
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start))
    {
        if options.line_numbers {
            write!(out, "{:>width$} │ ", line_index + 1, width = number_width)?;
        }
        let line_links: Vec<&crate::layout::LinkSpan> = if hyperlinks {
            layout
                .links
                .iter()
                .filter(|link| link.line == line_index)
                .collect()
        } else {
            Vec::new()
        };
        let mut column = 0usize;
        let mut active: Option<&str> = None;
        for span in &line.spans {
            let style = line.style.patch(span.style);
            let styled = color && style != Style::default();
            if styled {
                let sgr = sgr(style);
                if !sgr.is_empty() {
                    write!(out, "\x1b[{sgr}m")?;
                }
            }
            for ch in span.content.chars() {
                let link = link_at_column(&line_links, column);
                if link != active {
                    if active.is_some() {
                        write!(out, "\x1b]8;;\x1b\\")?;
                    }
                    if let Some(url) = link {
                        write!(out, "\x1b]8;;{url}\x1b\\")?;
                    }
                    active = link;
                }
                write!(out, "{ch}")?;
                column += UnicodeWidthChar::width(ch).unwrap_or(0);
            }
            if styled {
                write!(out, "\x1b[0m")?;
            }
        }
        if active.is_some() {
            write!(out, "\x1b]8;;\x1b\\")?;
        }
        writeln!(out)?;
    }
    out.flush()?;
    Ok(())
}

fn link_at_column<'a>(links: &[&'a crate::layout::LinkSpan], column: usize) -> Option<&'a str> {
    links.iter().find_map(|link| {
        (column >= link.start as usize
            && column < link.end as usize
            && safe_hyperlink(&link.destination))
        .then_some(link.destination.as_str())
    })
}

fn safe_hyperlink(target: &str) -> bool {
    !target.is_empty() && !target.chars().any(char::is_control)
}

fn sgr(style: Style) -> String {
    let mut codes: Vec<String> = Vec::new();
    if let Some(code) = style.fg.and_then(|color| color_code(color, false)) {
        codes.push(code);
    }
    if let Some(code) = style.bg.and_then(|color| color_code(color, true)) {
        codes.push(code);
    }
    let modifiers = style.add_modifier;
    for (flag, code) in [
        (Modifier::BOLD, "1"),
        (Modifier::DIM, "2"),
        (Modifier::ITALIC, "3"),
        (Modifier::UNDERLINED, "4"),
        (Modifier::SLOW_BLINK, "5"),
        (Modifier::RAPID_BLINK, "6"),
        (Modifier::REVERSED, "7"),
        (Modifier::HIDDEN, "8"),
        (Modifier::CROSSED_OUT, "9"),
    ] {
        if modifiers.contains(flag) {
            codes.push(code.to_string());
        }
    }
    codes.join(";")
}

fn color_code(color: Color, background: bool) -> Option<String> {
    let (base, bright, rgb_prefix) = if background {
        (40u8, 100u8, "48")
    } else {
        (30u8, 90u8, "38")
    };
    let code = match color {
        Color::Reset => return None,
        Color::Black => base,
        Color::Red => base + 1,
        Color::Green => base + 2,
        Color::Yellow => base + 3,
        Color::Blue => base + 4,
        Color::Magenta => base + 5,
        Color::Cyan => base + 6,
        Color::Gray => base + 7,
        Color::DarkGray => bright,
        Color::LightRed => bright + 1,
        Color::LightGreen => bright + 2,
        Color::LightYellow => bright + 3,
        Color::LightBlue => bright + 4,
        Color::LightMagenta => bright + 5,
        Color::LightCyan => bright + 6,
        Color::White => bright + 7,
        Color::Rgb(r, g, b) => return Some(format!("{rgb_prefix};2;{r};{g};{b}")),
        Color::Indexed(index) => return Some(format!("{rgb_prefix};5;{index}")),
    };
    Some(code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::LinkSpan;

    #[test]
    fn clamps_print_ranges() {
        assert_eq!(PrintOptions::default().bounds(10), (0, 10));
        assert_eq!(
            PrintOptions {
                start: Some(3),
                end: Some(7),
                ..PrintOptions::default()
            }
            .bounds(10),
            (3, 7)
        );
        assert_eq!(
            PrintOptions {
                start: Some(20),
                ..PrintOptions::default()
            }
            .bounds(10),
            (10, 10)
        );
    }

    #[test]
    fn finds_links_by_display_column() {
        let link = LinkSpan {
            line: 0,
            start: 2,
            end: 5,
            destination: "https://example.com".to_string(),
            label: "link".to_string(),
        };
        let links = [&link];
        assert_eq!(link_at_column(&links, 1), None);
        assert_eq!(link_at_column(&links, 2), Some("https://example.com"));
        assert_eq!(link_at_column(&links, 4), Some("https://example.com"));
        assert_eq!(link_at_column(&links, 5), None);
    }

    #[test]
    fn rejects_control_characters_in_hyperlinks() {
        assert!(safe_hyperlink("https://example.com"));
        assert!(!safe_hyperlink(""));
        assert!(!safe_hyperlink("https://example.com/\x1b]8;;"));
        assert!(!safe_hyperlink("line\nbreak"));
    }
}
