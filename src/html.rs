use std::fmt::Write as _;
use std::io::{self, Write};

use anyhow::Result;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use unicode_width::UnicodeWidthChar;

use crate::ansi::PrintOptions;
use crate::layout::{Layout, LinkSpan};
use crate::theme::Theme;

pub fn print_layout(
    layout: &Layout,
    title: &str,
    theme: &Theme,
    options: PrintOptions,
) -> Result<()> {
    let (start, end) = options.bounds(layout.lines.len());
    let mut html = String::new();
    let page_bg = css_color(theme.panel_bg).unwrap_or_else(|| "#1e222b".to_string());
    let page_fg = css_color(theme.fg).unwrap_or_else(|| "#d8dee9".to_string());
    let _ = write!(
        html,
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{}</title>\n<style>\n\
         :root{{color-scheme:{}}}\n\
         body{{margin:0;padding:2rem;background:{};color:{};font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;}}\n\
         main{{max-width:{}ch;margin:0 auto;}}\n\
         nav.toc{{margin-bottom:2rem;padding:1rem 1.25rem;border:1px solid currentColor;border-radius:6px;opacity:.95;}}\n\
         nav.toc h2{{margin:0 0 .75rem;font-size:1rem;}}\n\
         nav.toc ul{{list-style:none;margin:0;padding:0;}}\n\
         nav.toc li{{margin:.18rem 0;}}\n\
         nav.toc a{{color:inherit;text-decoration:none;}}\n\
         nav.toc a:hover{{text-decoration:underline;}}\n\
         pre{{margin:0;white-space:pre;overflow-x:auto;line-height:1.3;}}\n\
         .line{{display:block;min-height:1.3em;}}\n\
         .ln{{display:inline-block;min-width:{}ch;margin-right:1ch;color:{};user-select:none;text-align:right;}}\n\
         a{{color:inherit;text-decoration:underline;}}\n\
         </style>\n</head>\n<body><main>\n",
        escape(title),
        if theme.light { "light" } else { "dark" },
        page_bg,
        page_fg,
        layout
            .lines
            .iter()
            .map(|line| line.width())
            .max()
            .unwrap_or(80)
            .clamp(40, 200),
        (end.max(1)).to_string().len(),
        css_color(theme.faint).unwrap_or_else(|| "inherit".to_string()),
    );
    if options.toc {
        let headings: Vec<_> = layout
            .outline
            .iter()
            .filter(|entry| entry.line >= start && entry.line < end)
            .collect();
        if !headings.is_empty() {
            html.push_str("<nav class=\"toc\"><h2>Contents</h2><ul>\n");
            for entry in headings {
                let _ = writeln!(
                    html,
                    "<li style=\"margin-left:{}em\"><a href=\"#L{}\">{}</a></li>",
                    entry.level.saturating_sub(1) * 2,
                    entry.line + 1,
                    escape(&entry.title)
                );
            }
            html.push_str("</ul></nav>\n");
        }
    }
    html.push_str("<pre>\n");
    for (index, line) in layout
        .lines
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start))
    {
        let _ = write!(html, "<span class=\"line\" id=\"L{}\">", index + 1);
        if options.line_numbers {
            let _ = write!(html, "<span class=\"ln\">{}</span>", index + 1);
        }
        html.push_str(&line_html(line, layout, index));
        html.push_str("</span>\n");
    }
    html.push_str("</pre>\n</main></body></html>\n");
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    out.write_all(html.as_bytes())?;
    out.flush()?;
    Ok(())
}

fn line_html(line: &Line<'static>, layout: &Layout, line_index: usize) -> String {
    let links: Vec<&LinkSpan> = layout
        .links
        .iter()
        .filter(|link| link.line == line_index)
        .collect();
    let mut out = String::new();
    let mut column = 0usize;
    let mut active_style: Option<Style> = None;
    let mut active_link: Option<&str> = None;
    let mut buffer = String::new();
    fn flush_chunk(
        out: &mut String,
        buffer: &mut String,
        style: Option<Style>,
        link: Option<&str>,
    ) {
        if buffer.is_empty() {
            return;
        }
        let text = escape(buffer);
        buffer.clear();
        let has_link = link.is_some();
        if let Some(url) = link {
            let _ = write!(
                out,
                "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">",
                escape(url)
            );
        }
        let css = style.map(style_css).unwrap_or_default();
        let has_style = !css.is_empty();
        if has_style {
            let _ = write!(out, "<span style=\"{css}\">");
        }
        out.push_str(&text);
        if has_style {
            out.push_str("</span>");
        }
        if has_link {
            out.push_str("</a>");
        }
    }
    for span in &line.spans {
        let style = line.style.patch(span.style);
        for ch in span.content.chars() {
            let link = links.iter().find_map(|link| {
                (column >= link.start as usize
                    && column < link.end as usize
                    && !link.destination.chars().any(char::is_control)
                    && !link.destination.is_empty())
                .then_some(link.destination.as_str())
            });
            if active_style != Some(style) || active_link != link {
                flush_chunk(&mut out, &mut buffer, active_style, active_link);
                active_style = Some(style);
                active_link = link;
            }
            buffer.push(ch);
            column += UnicodeWidthChar::width(ch).unwrap_or(0);
        }
    }
    flush_chunk(&mut out, &mut buffer, active_style, active_link);
    out
}

fn style_css(style: Style) -> String {
    let mut css = String::new();
    if let Some(color) = style.fg.and_then(css_color) {
        let _ = write!(css, "color:{color};");
    }
    if let Some(color) = style.bg.and_then(css_color) {
        let _ = write!(css, "background-color:{color};");
    }
    if style.add_modifier.contains(Modifier::BOLD) {
        css.push_str("font-weight:700;");
    }
    if style.add_modifier.contains(Modifier::ITALIC) {
        css.push_str("font-style:italic;");
    }
    if style
        .add_modifier
        .intersects(Modifier::UNDERLINED | Modifier::CROSSED_OUT)
    {
        let mut decorations = Vec::new();
        if style.add_modifier.contains(Modifier::UNDERLINED) {
            decorations.push("underline");
        }
        if style.add_modifier.contains(Modifier::CROSSED_OUT) {
            decorations.push("line-through");
        }
        let _ = write!(css, "text-decoration:{};", decorations.join(" "));
    }
    if style.add_modifier.contains(Modifier::REVERSED) {
        css.push_str("filter:invert(1);");
    }
    css
}

fn css_color(color: Color) -> Option<String> {
    Some(match color {
        Color::Reset => return None,
        Color::Black => "#000000".to_string(),
        Color::Red => "#cc0000".to_string(),
        Color::Green => "#4e9a06".to_string(),
        Color::Yellow => "#c4a000".to_string(),
        Color::Blue => "#3465a4".to_string(),
        Color::Magenta => "#75507b".to_string(),
        Color::Cyan => "#06989a".to_string(),
        Color::Gray => "#d3d7cf".to_string(),
        Color::DarkGray => "#555753".to_string(),
        Color::LightRed => "#ef2929".to_string(),
        Color::LightGreen => "#8ae234".to_string(),
        Color::LightYellow => "#fce94f".to_string(),
        Color::LightBlue => "#729fcf".to_string(),
        Color::LightMagenta => "#ad7fa8".to_string(),
        Color::LightCyan => "#34e2e2".to_string(),
        Color::White => "#ffffff".to_string(),
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(index) => format!("var(--ansi-{index})"),
    })
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_text() {
        assert_eq!(escape("<a&b>\"'"), "&lt;a&amp;b&gt;&quot;&#39;");
    }

    #[test]
    fn maps_rgb_colors_to_css() {
        assert_eq!(css_color(Color::Rgb(1, 2, 3)).as_deref(), Some("#010203"));
        assert_eq!(css_color(Color::Reset), None);
    }
}
