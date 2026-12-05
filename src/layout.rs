use std::collections::HashMap;

use pulldown_cmark::Alignment;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui_image::FontSize;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::diagrams::TextState;
use crate::doc::{Block, BlockKind, DiagramKind, ImageRef, Inline, QuoteKind};
use crate::highlight::Highlighter;
use crate::images::Slot;
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Tui,
    Print,
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutConfig {
    pub width: u16,
    pub mode: RenderMode,
    pub font: FontSize,
    pub images: bool,
    pub ascii_diagrams: bool,
    /// Permit per-fence `ascii` requests. Disabled by `--no-images` unless
    /// global ASCII mode was explicitly requested.
    pub allow_forced_ascii: bool,
    /// Render Mermaid diagrams as text because no image renderer is installed.
    pub mermaid_text_fallback: bool,
    /// Wrap long code lines instead of truncating them with `…`.
    pub wrap_code: bool,
    /// Image scale in percent (50..=200).
    pub image_zoom: u16,
    /// Horizontal offset (display columns) for truncated code blocks.
    pub code_scroll: usize,
    pub code_labels: bool,
    pub code_line_numbers: bool,
}

#[derive(Debug, Clone)]
pub struct PlacedImage {
    pub slot_id: usize,
    pub x: u16,
    pub y: usize,
    pub width: u16,
    pub height: u16,
}

#[derive(Debug, Clone)]
pub struct OutlineEntry {
    pub level: u8,
    pub title: String,
    pub line: usize,
    pub id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LinkSpan {
    pub line: usize,
    pub start: u16,
    pub end: u16,
    pub destination: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct CodeBlockEntry {
    pub start: usize,
    pub end: usize,
    pub lang: Option<String>,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Layout {
    pub lines: Vec<Line<'static>>,
    pub images: Vec<PlacedImage>,
    pub outline: Vec<OutlineEntry>,
    pub links: Vec<LinkSpan>,
    pub code_blocks: Vec<CodeBlockEntry>,
    pub tables: Vec<TableEntry>,
}

#[derive(Debug, Clone, Copy)]
pub struct TableEntry {
    pub start: usize,
    pub end: usize,
    pub width: usize,
}

#[derive(Debug, Clone)]
struct LinkRun {
    start: usize,
    end: usize,
    destination: String,
    label: String,
}

#[derive(Debug, Clone)]
struct WrappedLine {
    line: Line<'static>,
    links: Vec<LinkRun>,
}

struct Marker {
    rest: String,
    first: String,
}

struct Ctx {
    prefix: String,
    width: usize,
    tight: bool,
    prefix_style: Style,
}

impl Ctx {
    fn prefix_width(&self) -> usize {
        UnicodeWidthStr::width(self.prefix.as_str())
    }
}

struct Renderer<'a> {
    out: Vec<Line<'static>>,
    images: Vec<PlacedImage>,
    outline: Vec<OutlineEntry>,
    links: Vec<LinkSpan>,
    code_blocks: Vec<CodeBlockEntry>,
    tables: Vec<TableEntry>,
    slots: &'a HashMap<usize, Slot>,
    texts: &'a HashMap<usize, TextState>,
    cfg: LayoutConfig,
    theme: &'a Theme,
    highlighter: &'a Highlighter,
    pending_marker: Option<Marker>,
    source_style: crate::doc::SourceStyle,
    source_changes: Vec<usize>,
}

pub fn layout_document(
    document: &crate::doc::Document,
    cfg: LayoutConfig,
    slots: &HashMap<usize, Slot>,
    texts: &HashMap<usize, TextState>,
    theme: &Theme,
    highlighter: &Highlighter,
) -> Layout {
    layout_document_limited(document, cfg, slots, texts, theme, highlighter, None)
}

/// Lay out top-level blocks until at least `max_lines` rendered lines exist.
/// Passing `None` lays out the whole document.
pub fn layout_document_limited(
    document: &crate::doc::Document,
    cfg: LayoutConfig,
    slots: &HashMap<usize, Slot>,
    texts: &HashMap<usize, TextState>,
    theme: &Theme,
    highlighter: &Highlighter,
    max_lines: Option<usize>,
) -> Layout {
    let mut renderer = Renderer {
        out: Vec::new(),
        images: Vec::new(),
        outline: Vec::new(),
        links: Vec::new(),
        code_blocks: Vec::new(),
        tables: Vec::new(),
        slots,
        texts,
        cfg,
        theme,
        highlighter,
        pending_marker: None,
        source_style: document.source_style,
        source_changes: document.source_changes.clone(),
    };
    let ctx = Ctx {
        prefix: String::new(),
        width: (cfg.width as usize).max(1),
        tight: false,
        prefix_style: Style::default().fg(theme.muted),
    };
    for block in &document.blocks {
        renderer.render_block(block, &ctx);
        if max_lines.is_some_and(|limit| renderer.out.len() >= limit) {
            break;
        }
    }
    while renderer.out.last().is_some_and(|line| line_blank(line)) {
        renderer.out.pop();
    }
    Layout {
        lines: renderer.out,
        images: renderer.images,
        outline: renderer.outline,
        links: renderer.links,
        code_blocks: renderer.code_blocks,
        tables: renderer.tables,
    }
}

impl<'a> Renderer<'a> {
    fn render_blocks(&mut self, blocks: &[Block], ctx: &Ctx) {
        for block in blocks {
            self.render_block(block, ctx);
        }
    }

    fn render_block(&mut self, block: &Block, ctx: &Ctx) {
        match &block.kind {
            BlockKind::Heading { level, content, id } => {
                self.render_heading(*level, content, id.as_deref(), ctx);
            }
            BlockKind::Paragraph { content } => self.render_paragraph(content, ctx),
            BlockKind::Code {
                lang,
                text,
                source_file,
            } => self.render_code(lang.as_deref(), source_file.as_deref(), text, ctx),
            BlockKind::Diagram {
                kind,
                source,
                ascii,
                alt,
            } => self.render_diagram(block.id, *kind, source, *ascii, alt, ctx),
            BlockKind::Quote { kind, blocks } => self.render_quote(*kind, blocks, ctx),
            BlockKind::List {
                ordered,
                start,
                items,
            } => self.render_list(*ordered, *start, items, ctx),
            BlockKind::Table {
                alignments,
                headers,
                rows,
            } => self.render_table(alignments, headers, rows, ctx),
            BlockKind::Rule => self.render_rule(ctx),
            BlockKind::Html { text } => self.render_html(text, ctx),
            BlockKind::Footnote { label, blocks } => {
                self.render_footnote(label, blocks, ctx);
            }
        }
    }

    fn render_heading(&mut self, level: u8, content: &[Inline], id: Option<&str>, ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let title = plain_content(content);
        let span = crate::doc::Span {
            text: title.clone(),
            style: Default::default(),
        };
        let lines = self.wrap_spans(&[span], self.theme.heading(level), ctx.width);
        self.outline.push(OutlineEntry {
            level,
            title: title.clone(),
            line: self.out.len(),
            id: id.map(str::to_string),
        });
        if lines.is_empty() {
            self.push_prefixed(Line::default(), ctx);
        } else {
            for line in lines {
                self.push_wrapped(line, ctx);
            }
        }

        // Terminals cannot change font size. Space, rules and colour carry the hierarchy.
        let rule = match level {
            1 if !title.is_empty() => Some((
                ctx.width.max(1),
                Style::default()
                    .fg(self.theme.accent)
                    .add_modifier(ratatui::style::Modifier::DIM),
                '━',
            )),
            2 if !title.is_empty() => {
                let width = UnicodeWidthStr::width(title.as_str()).min(ctx.width);
                (width > 0).then_some((width, Style::default().fg(self.theme.border), '─'))
            }
            _ => None,
        };
        if let Some((width, style, ch)) = rule {
            self.push_prefixed(
                Line::from(Span::styled(ch.to_string().repeat(width), style)),
                ctx,
            );
        }
    }

    fn render_paragraph(&mut self, content: &[Inline], ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let mut spans: Vec<crate::doc::Span> = Vec::new();
        let mut rendered = false;
        for inline in content {
            match inline {
                Inline::Span(span) => spans.push(span.clone()),
                Inline::Image(image) => {
                    if !spans.is_empty() {
                        let lines = self.wrap_spans(&spans, self.theme.text(), ctx.width);
                        for line in lines {
                            self.push_wrapped(line, ctx);
                        }
                        spans.clear();
                    }
                    self.render_media(
                        image.id,
                        &image.alt,
                        &image.destination,
                        None,
                        image.error.as_deref(),
                        ctx,
                    );
                    rendered = true;
                }
                Inline::Math { text } => {
                    if !spans.is_empty() {
                        let lines = self.wrap_spans(&spans, self.theme.text(), ctx.width);
                        for line in lines {
                            self.push_wrapped(line, ctx);
                        }
                        spans.clear();
                    }
                    self.render_math(text, ctx);
                    rendered = true;
                }
            }
        }
        if !spans.is_empty() {
            let lines = self.wrap_spans(&spans, self.theme.text(), ctx.width);
            for line in lines {
                self.push_wrapped(line, ctx);
            }
            rendered = true;
        }
        let _ = rendered;
    }

    fn render_math(&mut self, source: &str, ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let text = crate::math::format_math(source);
        let display = format!("  {text}  ");
        let style = Style::default()
            .fg(self.theme.accent_alt)
            .add_modifier(ratatui::style::Modifier::ITALIC);
        for line in self.wrap_plain(&display, ctx.width, style) {
            self.push_centered(&line.to_string(), ctx, style);
        }
    }

    fn render_code(
        &mut self,
        lang: Option<&str>,
        source_file: Option<&str>,
        text: &str,
        ctx: &Ctx,
    ) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let start = self.out.len();
        let width = ctx.width.max(1);
        let panel_style = Style::default().bg(self.theme.code_bg);
        let source_view = source_file.is_some();
        if self.cfg.code_labels || (source_view && self.source_style.header()) {
            let label = source_file.or(lang).unwrap_or("code");
            let mut text = format!(" {label} ");
            let used = UnicodeWidthStr::width(text.as_str());
            if used < width as usize {
                text.push_str(&" ".repeat(width as usize - used));
            } else {
                text = format!(
                    " {} ",
                    truncate_width(label, width.saturating_sub(2) as usize)
                );
            }
            self.push_prefixed(
                Line::from(Span::styled(
                    text,
                    Style::default()
                        .bg(self.theme.code_bg)
                        .fg(self.theme.muted)
                        .add_modifier(ratatui::style::Modifier::BOLD),
                )),
                ctx,
            );
        } else {
            self.push_prefixed(Line::from(" ".repeat(width)).style(panel_style), ctx);
        }
        let numbered = if source_view {
            self.source_style.numbers()
        } else {
            self.cfg.code_line_numbers
        };
        let number_width = if numbered {
            text.lines().count().max(1).to_string().len()
        } else {
            0
        };
        let markers = source_view && numbered && !self.source_changes.is_empty();
        let gutter = if number_width > 0 {
            number_width + 3 + usize::from(markers)
        } else {
            0
        };
        let code_width = width.saturating_sub(gutter).max(1);
        let lines = if self.cfg.wrap_code {
            self.highlighter
                .highlight_wrapped(text, lang, code_width, self.theme)
        } else if self.cfg.code_scroll > 0 {
            let window = window_code(
                text,
                self.cfg.code_scroll,
                code_width.saturating_sub(2).max(1),
            );
            self.highlighter
                .highlight(&window, lang, code_width, self.theme)
        } else {
            self.highlighter
                .highlight(text, lang, code_width, self.theme)
        };
        for (index, line) in lines.into_iter().enumerate() {
            if number_width == 0 {
                self.push_prefixed(line, ctx);
            } else {
                let mut spans = Vec::new();
                if markers {
                    let changed = self.source_changes.binary_search(&(index + 1)).is_ok();
                    spans.push(Span::styled(
                        if changed { "│" } else { " " },
                        Style::default().bg(self.theme.code_bg).fg(if changed {
                            self.theme.accent
                        } else {
                            self.theme.faint
                        }),
                    ));
                }
                spans.push(Span::styled(
                    format!(
                        "{:>number_width$} │ ",
                        index + 1,
                        number_width = number_width
                    ),
                    Style::default().bg(self.theme.code_bg).fg(self.theme.faint),
                ));
                spans.extend(line.spans);
                self.push_prefixed(Line::from(spans).style(panel_style), ctx);
            }
        }
        self.push_prefixed(Line::from(" ".repeat(width)).style(panel_style), ctx);
        self.code_blocks.push(CodeBlockEntry {
            start,
            end: self.out.len(),
            lang: lang.map(str::to_string),
            text: text.to_string(),
        });
    }

    fn render_diagram(
        &mut self,
        id: usize,
        kind: DiagramKind,
        source: &str,
        forced_ascii: bool,
        alt: &str,
        ctx: &Ctx,
    ) {
        // A failed text render falls back to the raster image when one is
        // available (queued by `App`), so text mode never hides a diagram.
        let text_failed = matches!(self.texts.get(&id), Some(TextState::Failed(_)));
        let image_available = self.cfg.images
            && self
                .slots
                .get(&id)
                .is_some_and(|slot| slot.error().is_none());
        let text_mode = self.cfg.ascii_diagrams
            || (forced_ascii && self.cfg.allow_forced_ascii)
            || (kind == DiagramKind::Mermaid && self.cfg.mermaid_text_fallback);
        if !(text_failed && image_available) && text_mode {
            self.render_diagram_text(id, kind, source, ctx);
            return;
        }
        if self.cfg.mode == RenderMode::Print || !self.cfg.images {
            if !ctx.tight {
                self.ensure_blank();
            }
            let text = if self.cfg.images {
                format!(
                    "[{} diagram · {} lines]",
                    kind.label(),
                    source.lines().count().max(1)
                )
            } else {
                format!("[{} diagram]", kind.label())
            };
            let span = crate::doc::Span {
                text,
                style: Default::default(),
            };
            for line in self.wrap_spans(&[span], Style::default().fg(self.theme.muted), ctx.width) {
                self.push_wrapped(line, ctx);
            }
            return;
        }
        let caption = if alt.is_empty() {
            format!("{} diagram", kind.label())
        } else {
            alt.to_string()
        };
        self.render_media(id, &caption, kind.label(), Some(kind), None, ctx);
    }

    fn render_diagram_text(&mut self, id: usize, kind: DiagramKind, source: &str, ctx: &Ctx) {
        match self.texts.get(&id) {
            Some(TextState::Ready(text)) => self.render_ascii_art(text, kind, ctx),
            Some(TextState::Loading) | None => {
                if !ctx.tight {
                    self.ensure_blank();
                }
                self.push_centered(
                    &format!("rendering {} diagram as text…", kind.label()),
                    ctx,
                    self.theme.message(),
                );
            }
            Some(TextState::Failed(error)) => {
                if !ctx.tight {
                    self.ensure_blank();
                }
                let label = format!("[{}]", kind.label());
                for line in
                    self.wrap_plain(&label, ctx.width, Style::default().fg(self.theme.muted))
                {
                    self.push_prefixed(line, ctx);
                }
                for line in self.wrap_plain(error, ctx.width, Style::default().fg(self.theme.error))
                {
                    self.push_prefixed(line, ctx);
                }
            }
        }
        let _ = source;
    }

    fn render_ascii_art(&mut self, text: &str, kind: DiagramKind, ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let width = ctx.width.max(1);
        let mut lines: Vec<&str> = text.lines().collect();
        while lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }
        if lines.is_empty() {
            self.push_centered(
                &format!("(empty {} text diagram)", kind.label()),
                ctx,
                self.theme.message(),
            );
            return;
        }
        let art_width = lines
            .iter()
            .map(|line| UnicodeWidthStr::width(line.trim_end()))
            .max()
            .unwrap_or(0);
        let pad = width.saturating_sub(art_width) / 2;
        let mut truncated = false;
        for line in lines {
            let line = line.trim_end();
            let (content, was_truncated) =
                truncate_art_line(line, width.saturating_sub(pad).max(1));
            truncated |= was_truncated;
            let mut spans = Vec::new();
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            spans.push(Span::styled(content, Style::default().fg(self.theme.fg)));
            self.push_prefixed(Line::from(spans), ctx);
        }
        let caption = if truncated {
            format!("{} · text (truncated)", kind.label())
        } else {
            format!("{} · text", kind.label())
        };
        self.push_centered(&caption, ctx, self.theme.caption());
    }

    fn render_media(
        &mut self,
        slot_id: usize,
        alt: &str,
        source: &str,
        diagram: Option<DiagramKind>,
        fallback_error: Option<&str>,
        ctx: &Ctx,
    ) {
        if self.cfg.mode == RenderMode::Print || !self.cfg.images {
            if !ctx.tight {
                self.ensure_blank();
            }
            let text = match diagram {
                Some(kind) => format!("[{} diagram]", kind.label()),
                None => {
                    if alt.is_empty() {
                        format!("[image: {}]", source)
                    } else {
                        format!("[image: {}] {}", alt, source)
                    }
                }
            };
            let style = Style::default().fg(self.theme.muted);
            let lines = self.wrap_spans(
                &[crate::doc::Span {
                    text,
                    style: Default::default(),
                }],
                style,
                ctx.width,
            );
            for line in lines {
                self.push_wrapped(line, ctx);
            }
            if let Some(error) = fallback_error {
                for line in self.wrap_plain(error, ctx.width, Style::default().fg(self.theme.error))
                {
                    self.push_prefixed(line, ctx);
                }
            }
            return;
        }

        let mut marker_emitted = false;
        if self.pending_marker.is_some() {
            self.push_prefixed(Line::default(), ctx);
            marker_emitted = true;
        }
        if !ctx.tight && !marker_emitted {
            self.ensure_blank();
        }

        let Some(slot) = self.slots.get(&slot_id) else {
            let text = format!(
                "[missing {}: {}]",
                if diagram.is_some() {
                    "diagram"
                } else {
                    "image"
                },
                source
            );
            for line in self.wrap_plain(&text, ctx.width, Style::default().fg(self.theme.error)) {
                self.push_prefixed(line, ctx);
            }
            return;
        };

        if let Some(error) = slot.error() {
            let source_label = slot.source.as_str();
            let label = match (slot.alt.is_empty(), source_label.is_empty()) {
                (true, _) => format!("[{source_label}]"),
                (false, true) => format!("[{}]", slot.alt),
                (false, false) => format!("[{}] {}", slot.alt, source_label),
            };
            for line in self.wrap_plain(&label, ctx.width, Style::default().fg(self.theme.muted)) {
                self.push_prefixed(line, ctx);
            }
            for line in self.wrap_plain(error, ctx.width, Style::default().fg(self.theme.error)) {
                self.push_prefixed(line, ctx);
            }
            return;
        }

        let max_width = ctx.width.max(1);
        let zoomed_width = max_width
            .saturating_mul(self.cfg.image_zoom as usize)
            .saturating_div(100)
            .clamp(1, 500);
        let size = slot.display_size(self.cfg.font, zoomed_width as u16);
        let width = (size.width as usize).max(1);
        let height = (size.height as usize).max(1);
        let y = self.out.len();
        for _ in 0..height {
            self.out.push(Line::default());
        }

        if slot.is_loading() {
            let descriptor = if let Some(kind) = diagram {
                format!("{} diagram", kind.label())
            } else if !alt.is_empty() {
                alt.to_string()
            } else {
                "image".to_string()
            };
            let text = format!("loading {descriptor}…");
            let line = self.centered_line(&text, ctx.width, self.theme.message());
            self.out[y] = self.prefix_line(line, ctx);
        }
        let prefix_width = ctx.prefix_width();
        let x = prefix_width + (max_width.saturating_sub(width)) / 2;
        self.images.push(PlacedImage {
            slot_id,
            x: x.min(u16::MAX as usize) as u16,
            y,
            width: width.min(u16::MAX as usize) as u16,
            height: height.min(u16::MAX as usize) as u16,
        });

        let caption = slot.caption();
        if !caption.is_empty() {
            self.push_centered(&caption, ctx, self.theme.caption());
        }
    }

    fn render_quote(&mut self, kind: Option<QuoteKind>, blocks: &[Block], ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let inner = Ctx {
            prefix: format!("{}│ ", ctx.prefix),
            width: ctx.width.saturating_sub(2).max(1),
            tight: true,
            prefix_style: self.theme.quote_border(),
        };
        if let Some(kind) = kind {
            let style = match kind {
                QuoteKind::Warning | QuoteKind::Caution => self
                    .theme
                    .text()
                    .fg(self.theme.warning)
                    .add_modifier(ratatui::style::Modifier::BOLD),
                _ => self
                    .theme
                    .text()
                    .fg(self.theme.accent)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            };
            self.push_prefixed(Line::from(Span::styled(kind.label(), style)), &inner);
        }
        for block in blocks {
            self.render_block(block, &inner);
        }
    }

    fn render_list(&mut self, ordered: bool, start: u64, items: &[Vec<Block>], ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let number_width = if ordered {
            format!(
                "{}",
                start.saturating_add(items.len().saturating_sub(1) as u64)
            )
            .len()
        } else {
            1
        };
        for (index, item) in items.iter().enumerate() {
            let task_item = !ordered && item_starts_with_task(item);
            let (marker, marker_width) = if ordered {
                let marker = format!("{:>width$}. ", start + index as u64, width = number_width);
                let width = UnicodeWidthStr::width(marker.as_str());
                (marker, width)
            } else if task_item {
                // The checkbox itself is inline content; indent continuation lines by its width.
                (String::new(), 2)
            } else {
                ("• ".to_string(), 2)
            };
            if ctx.width <= marker_width {
                self.push_prefixed(
                    Line::from(Span::styled(marker.clone(), self.theme.text())),
                    ctx,
                );
                for block in item {
                    self.render_block(block, ctx);
                }
                continue;
            }
            let item_ctx = Ctx {
                prefix: format!("{}{}", ctx.prefix, " ".repeat(marker_width)),
                width: ctx.width - marker_width,
                tight: true,
                prefix_style: Style::default().fg(self.theme.accent),
            };
            self.pending_marker = Some(Marker {
                rest: item_ctx.prefix.clone(),
                first: format!("{}{}", ctx.prefix, marker),
            });
            if item.is_empty() {
                self.push_prefixed(Line::default(), &item_ctx);
            } else {
                for block in item {
                    self.render_block(block, &item_ctx);
                }
            }
            self.pending_marker = None;
        }
    }

    fn render_table(
        &mut self,
        alignments: &[Alignment],
        headers: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        ctx: &Ctx,
    ) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let cols = headers
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        if cols == 0 {
            return;
        }
        let overhead = cols * 3 + 1;
        let available = ctx.width.saturating_sub(overhead);
        if ctx.width < overhead + cols || available < cols {
            self.render_table_stacked(headers, rows, cols, ctx);
            return;
        }

        let natural: Vec<usize> = (0..cols)
            .map(|col| {
                let mut width = cell_width(headers.get(col).map(Vec::as_slice).unwrap_or(&[]));
                for row in rows {
                    width = width.max(cell_width(row.get(col).map(Vec::as_slice).unwrap_or(&[])));
                }
                width.clamp(1, 80)
            })
            .collect();
        let natural_width = overhead + natural.iter().sum::<usize>();
        let wide = self.cfg.mode == RenderMode::Tui && natural_width > ctx.width;
        let widths = if wide {
            natural
        } else {
            fit_columns(&natural, available)
        };
        let border_style = Style::default().fg(self.theme.border);
        let table_start = self.out.len();

        self.push_prefixed(
            Line::from(Span::styled(
                table_border('┌', '┬', '┐', &widths),
                border_style,
            )),
            ctx,
        );
        self.render_table_row(
            headers,
            &widths,
            alignments,
            self.theme
                .text()
                .add_modifier(ratatui::style::Modifier::BOLD),
            ctx,
            border_style,
        );
        if !rows.is_empty() {
            self.push_prefixed(
                Line::from(Span::styled(
                    table_border('├', '┼', '┤', &widths),
                    border_style,
                )),
                ctx,
            );
            for row in rows {
                self.render_table_row(
                    row,
                    &widths,
                    alignments,
                    self.theme.text(),
                    ctx,
                    border_style,
                );
            }
        }
        self.push_prefixed(
            Line::from(Span::styled(
                table_border('└', '┴', '┘', &widths),
                border_style,
            )),
            ctx,
        );
        let width = 1 + widths.iter().map(|width| width + 3).sum::<usize>();
        self.tables.push(TableEntry {
            start: table_start,
            end: self.out.len(),
            width,
        });
    }

    fn render_table_row(
        &mut self,
        cells: &[Vec<Inline>],
        widths: &[usize],
        alignments: &[Alignment],
        base: Style,
        ctx: &Ctx,
        border_style: Style,
    ) {
        let mut cell_lines: Vec<Vec<WrappedLine>> = Vec::with_capacity(widths.len());
        for (index, width) in widths.iter().enumerate() {
            let content = cells.get(index).map(Vec::as_slice).unwrap_or(&[]);
            let spans = visible_spans(content);
            let mut lines = self.wrap_spans(&spans, base, *width);
            if lines.is_empty() {
                lines.push(WrappedLine {
                    line: Line::default(),
                    links: Vec::new(),
                });
            }
            cell_lines.push(lines);
        }
        let height = cell_lines.iter().map(Vec::len).max().unwrap_or(1);
        for row_index in 0..height {
            let mut spans = vec![Span::styled("│", border_style)];
            let mut links = Vec::new();
            let mut column = 1usize;
            for (col, width) in widths.iter().enumerate() {
                let wrapped = cell_lines[col].get(row_index);
                let line_width = wrapped.map(|line| line.line.width()).unwrap_or(0);
                let pad = width.saturating_sub(line_width);
                let alignment = alignments.get(col).copied().unwrap_or(Alignment::None);
                let (left, right) = match alignment {
                    Alignment::Center => (pad / 2, pad - pad / 2),
                    Alignment::Right => (pad, 0),
                    _ => (0, pad),
                };
                spans.push(Span::raw(" "));
                column += 1;
                if left > 0 {
                    spans.push(Span::raw(" ".repeat(left)));
                    column += left;
                }
                if let Some(wrapped) = wrapped {
                    let start = column;
                    links.extend(wrapped.links.iter().map(|link| LinkRun {
                        start: start + link.start,
                        end: start + link.end,
                        destination: link.destination.clone(),
                        label: link.label.clone(),
                    }));
                    spans.extend(wrapped.line.spans.iter().cloned());
                    column += line_width;
                }
                if right > 0 {
                    spans.push(Span::raw(" ".repeat(right)));
                    column += right;
                }
                spans.push(Span::raw(" "));
                column += 1;
                spans.push(Span::styled("│", border_style));
                column += 1;
            }
            self.push_line_with_links(Line::from(spans), links, ctx);
        }
    }

    fn render_table_stacked(
        &mut self,
        headers: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        cols: usize,
        ctx: &Ctx,
    ) {
        if rows.is_empty() {
            for col in 0..cols {
                let text = plain_content(headers.get(col).map(Vec::as_slice).unwrap_or(&[]));
                if !text.is_empty() {
                    for line in self.wrap_plain(&text, ctx.width, self.theme.text()) {
                        self.push_prefixed(line, ctx);
                    }
                }
            }
            return;
        }
        let mut first_row = true;
        for row in rows {
            if !first_row {
                self.ensure_blank();
            }
            first_row = false;
            for col in 0..cols {
                let label = plain_content(headers.get(col).map(Vec::as_slice).unwrap_or(&[]));
                let mut spans = Vec::new();
                if !label.is_empty() {
                    spans.push(crate::doc::Span {
                        text: format!("{label}: "),
                        style: crate::doc::InlineStyle {
                            bold: true,
                            ..Default::default()
                        },
                    });
                }
                spans.extend(visible_spans(
                    row.get(col).map(Vec::as_slice).unwrap_or(&[]),
                ));
                for line in self.wrap_spans(&spans, self.theme.text(), ctx.width) {
                    self.push_wrapped(line, ctx);
                }
            }
        }
    }

    fn render_rule(&mut self, ctx: &Ctx) {
        self.ensure_blank();
        let line = Line::from(Span::styled(
            "─".repeat(ctx.width.max(1)),
            Style::default().fg(self.theme.border),
        ));
        self.push_prefixed(line, ctx);
    }

    fn render_html(&mut self, text: &str, ctx: &Ctx) {
        if !ctx.tight {
            self.ensure_blank();
        }
        let lines = self.wrap_plain(text, ctx.width, self.theme.message());
        for line in lines {
            self.push_prefixed(line, ctx);
        }
    }

    fn render_footnote(&mut self, label: &str, blocks: &[Block], ctx: &Ctx) {
        self.ensure_blank();
        self.push_prefixed(
            Line::from(Span::styled(
                format!("↳ {label}"),
                Style::default()
                    .fg(self.theme.accent_alt)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            )),
            ctx,
        );
        let inner = Ctx {
            prefix: format!("{}  ", ctx.prefix),
            width: ctx.width.saturating_sub(2).max(1),
            tight: true,
            prefix_style: ctx.prefix_style,
        };
        self.render_blocks(blocks, &inner);
    }

    fn ensure_blank(&mut self) {
        if self.out.last().is_some_and(|line| !line_blank(line)) {
            self.out.push(Line::default());
        }
    }

    fn push_prefixed(&mut self, line: Line<'static>, ctx: &Ctx) {
        self.push_line_with_links(line, Vec::new(), ctx);
    }

    fn push_wrapped(&mut self, wrapped: WrappedLine, ctx: &Ctx) {
        self.push_line_with_links(wrapped.line, wrapped.links, ctx);
    }

    fn push_line_with_links(&mut self, line: Line<'static>, links: Vec<LinkRun>, ctx: &Ctx) {
        let prefix = if let Some(marker) = self.pending_marker.take() {
            if let Some(rest) = ctx.prefix.strip_prefix(marker.rest.as_str()) {
                format!("{}{}", marker.first, rest)
            } else {
                ctx.prefix.clone()
            }
        } else {
            ctx.prefix.clone()
        };
        let prefix_width = UnicodeWidthStr::width(prefix.as_str()) as u16;
        let line_index = self.out.len();
        for link in links {
            self.links.push(LinkSpan {
                line: line_index,
                start: prefix_width.saturating_add(link.start as u16),
                end: prefix_width.saturating_add(link.end as u16),
                destination: link.destination,
                label: link.label,
            });
        }
        if prefix.is_empty() {
            self.out.push(line);
            return;
        }
        let mut spans = Vec::with_capacity(line.spans.len() + 1);
        spans.push(Span::styled(prefix, ctx.prefix_style));
        spans.extend(line.spans);
        let mut out = Line::from(spans);
        out.style = line.style;
        self.out.push(out);
    }

    fn prefix_line(&self, line: Line<'static>, ctx: &Ctx) -> Line<'static> {
        if ctx.prefix.is_empty() {
            return line;
        }
        let mut spans = Vec::with_capacity(line.spans.len() + 1);
        spans.push(Span::styled(ctx.prefix.clone(), ctx.prefix_style));
        spans.extend(line.spans);
        let mut out = Line::from(spans);
        out.style = line.style;
        out
    }

    fn centered_line(&self, text: &str, width: usize, style: Style) -> Line<'static> {
        let text_width = UnicodeWidthStr::width(text);
        let pad = width.saturating_sub(text_width) / 2;
        Line::from(vec![
            Span::raw(" ".repeat(pad)),
            Span::styled(text.to_string(), style),
        ])
    }

    fn push_centered(&mut self, text: &str, ctx: &Ctx, style: Style) {
        for line in self.wrap_plain(text, ctx.width, style) {
            let pad = ctx.width.saturating_sub(line.width()) / 2;
            let mut spans = Vec::new();
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            spans.extend(line.spans);
            self.push_prefixed(Line::from(spans), ctx);
        }
    }

    fn wrap_plain(&self, text: &str, width: usize, style: Style) -> Vec<Line<'static>> {
        let span = crate::doc::Span {
            text: text.to_string(),
            style: Default::default(),
        };
        self.wrap_spans(&[span], style, width)
            .into_iter()
            .map(|wrapped| wrapped.line)
            .collect()
    }

    fn wrap_spans(
        &self,
        spans: &[crate::doc::Span],
        base: Style,
        width: usize,
    ) -> Vec<WrappedLine> {
        let mut chars: Vec<(char, Style, Option<usize>)> = Vec::new();
        let mut destinations: Vec<String> = Vec::new();
        let mut destination_ids: HashMap<String, usize> = HashMap::new();
        for span in spans {
            let style = self.theme.inline_style(base, &span.style);
            let link = if let Some(destination) = &span.style.link {
                if let Some(id) = destination_ids.get(destination) {
                    Some(*id)
                } else {
                    let id = destinations.len();
                    destinations.push(destination.clone());
                    destination_ids.insert(destination.clone(), id);
                    Some(id)
                }
            } else {
                None
            };
            for ch in span.text.chars() {
                if ch == '\t' {
                    for _ in 0..4 {
                        chars.push((' ', style, link));
                    }
                } else {
                    chars.push((ch, style, link));
                }
            }
        }
        wrap_chars(&chars, &destinations, width.max(1))
    }
}

fn truncate_width(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > width.saturating_sub(1) {
            break;
        }
        out.push(ch);
        used += ch_width;
    }
    out.push('…');
    out
}

fn window_code(text: &str, offset: usize, width: usize) -> String {
    if offset == 0 || width == 0 {
        return text.to_string();
    }
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut out = String::new();
        let mut column = 0usize;
        for ch in line.chars() {
            if ch == '\t' {
                for _ in 0..4 {
                    if column >= offset && column < offset + width {
                        out.push(' ');
                    }
                    column += 1;
                }
                continue;
            }
            let char_width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
            let start = column;
            let end = column + char_width;
            if end > offset && start < offset + width {
                out.push(ch);
            }
            column = end;
        }
        lines.push(out);
    }
    if lines.is_empty() {
        String::new()
    } else {
        lines.join("\n")
    }
}

fn truncate_art_line(text: &str, width: usize) -> (String, bool) {
    let width = width.max(1);
    if UnicodeWidthStr::width(text) <= width {
        return (text.to_string(), false);
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + char_width > width {
            break;
        }
        out.push(ch);
        used += char_width;
    }
    (out, true)
}

fn wrap_chars(
    chars: &[(char, Style, Option<usize>)],
    destinations: &[String],
    width: usize,
) -> Vec<WrappedLine> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut line_links: Vec<Option<usize>> = Vec::new();
    let mut line_width = 0usize;
    let mut pending_space = false;
    let mut pending_space_link = None;
    let mut index = 0usize;

    macro_rules! flush {
        () => {{
            let line = Line::from(std::mem::take(&mut spans));
            let links = collect_links(&line_links, destinations, &line);
            lines.push(WrappedLine { line, links });
            line_links.clear();
            line_width = 0;
            pending_space_link = None;
        }};
    }

    while index < chars.len() {
        let (ch, style, link) = chars[index];
        if ch == '\n' {
            flush!();
            pending_space = false;
            index += 1;
            continue;
        }
        if ch.is_whitespace() {
            if line_width > 0 {
                pending_space = true;
                pending_space_link = link;
            }
            index += 1;
            continue;
        }
        let start = index;
        let mut word_width = 0usize;
        while index < chars.len() {
            let (next, _, _) = chars[index];
            if next.is_whitespace() || next == '\n' {
                break;
            }
            word_width += char_width(next);
            index += 1;
        }
        if line_width > 0 && line_width + usize::from(pending_space) + word_width > width {
            flush!();
            pending_space = false;
        }
        if pending_space && line_width > 0 {
            append_linked_char(&mut spans, &mut line_links, ' ', style, pending_space_link);
            line_width += 1;
            pending_space = false;
            pending_space_link = None;
        }
        for &(ch, style, link) in &chars[start..index] {
            let char_width = char_width(ch);
            if line_width > 0 && line_width + char_width > width {
                flush!();
            }
            append_linked_char(&mut spans, &mut line_links, ch, style, link);
            line_width += char_width;
        }
    }

    if line_width > 0 || !spans.is_empty() || lines.is_empty() {
        let line = Line::from(spans);
        let links = collect_links(&line_links, destinations, &line);
        lines.push(WrappedLine { line, links });
    }
    lines
}

fn collect_links(
    columns: &[Option<usize>],
    destinations: &[String],
    line: &Line<'_>,
) -> Vec<LinkRun> {
    let mut links = Vec::new();
    let mut index = 0usize;
    while index < columns.len() {
        let Some(destination) = columns[index] else {
            index += 1;
            continue;
        };
        let start = index;
        while index < columns.len() && columns[index] == Some(destination) {
            index += 1;
        }
        links.push(LinkRun {
            start,
            end: index,
            destination: destinations[destination].clone(),
            label: line_columns_text(line, start, index),
        });
    }
    links
}

fn line_columns_text(line: &Line<'_>, from: usize, to: usize) -> String {
    if from >= to {
        return String::new();
    }
    let mut out = String::new();
    let mut column = 0usize;
    for span in &line.spans {
        for ch in span.content.chars() {
            let width = char_width(ch).max(1);
            let start = column;
            let end = column + width;
            if start < to && end > from {
                out.push(ch);
            }
            column = end;
        }
    }
    out
}

fn append_linked_char(
    spans: &mut Vec<Span<'static>>,
    columns: &mut Vec<Option<usize>>,
    ch: char,
    style: Style,
    link: Option<usize>,
) {
    append_char(spans, ch, style);
    for _ in 0..char_width(ch) {
        columns.push(link);
    }
}

fn append_char(spans: &mut Vec<Span<'static>>, ch: char, style: Style) {
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.content.to_mut().push(ch);
        return;
    }
    spans.push(Span::styled(ch.to_string(), style));
}

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

fn line_blank(line: &Line) -> bool {
    line.spans.iter().all(|span| span.content.trim().is_empty())
}

fn plain_content(content: &[Inline]) -> String {
    crate::doc::plain_text(content)
}

fn item_starts_with_task(item: &[Block]) -> bool {
    let Some(Block {
        kind: BlockKind::Paragraph { content },
        ..
    }) = item.first()
    else {
        return false;
    };
    content.iter().find_map(|inline| match inline {
        Inline::Span(span) if !span.text.is_empty() => {
            Some(span.text.starts_with('☑') || span.text.starts_with('☐'))
        }
        Inline::Math { .. } => None,
        _ => None,
    }) == Some(true)
}

fn cell_width(cell: &[Inline]) -> usize {
    UnicodeWidthStr::width(plain_content(cell).as_str())
}

fn visible_spans(content: &[Inline]) -> Vec<crate::doc::Span> {
    let mut spans = Vec::new();
    for inline in content {
        match inline {
            Inline::Span(span) => spans.push(span.clone()),
            Inline::Image(ImageRef { alt, .. }) => spans.push(crate::doc::Span {
                text: if alt.is_empty() {
                    "[image]".to_string()
                } else {
                    alt.clone()
                },
                style: crate::doc::InlineStyle {
                    italic: true,
                    ..Default::default()
                },
            }),
            Inline::Math { text } => spans.push(crate::doc::Span {
                text: crate::math::format_math(text),
                style: crate::doc::InlineStyle {
                    italic: true,
                    ..Default::default()
                },
            }),
        }
    }
    spans
}

fn fit_columns(natural: &[usize], available: usize) -> Vec<usize> {
    let mut widths: Vec<usize> = natural.iter().map(|width| (*width).clamp(1, 80)).collect();
    let mut total: usize = widths.iter().sum();
    while total > available {
        let Some((index, _)) = widths
            .iter()
            .enumerate()
            .filter(|(_, width)| **width > 1)
            .max_by_key(|(_, width)| **width)
        else {
            break;
        };
        widths[index] -= 1;
        total -= 1;
    }
    widths
}

fn table_border(left: char, middle: char, right: char, widths: &[usize]) -> String {
    let mut out = String::new();
    out.push(left);
    for (index, width) in widths.iter().enumerate() {
        out.push_str(&"─".repeat(width + 2));
        if index + 1 == widths.len() {
            out.push(right);
        } else {
            out.push(middle);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Document;
    use crate::markdown::parse_document;

    fn layout(markdown: &str, width: u16, mode: RenderMode) -> Layout {
        layout_with_wrap(markdown, width, mode, true)
    }

    fn layout_with_wrap(markdown: &str, width: u16, mode: RenderMode, wrap_code: bool) -> Layout {
        let doc: Document =
            parse_document(markdown, None, std::env::temp_dir(), "title".to_string());
        let slots = HashMap::new();
        let texts = HashMap::new();
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        layout_document(
            &doc,
            LayoutConfig {
                width,
                mode,
                font: FontSize::new(10, 20),
                images: mode == RenderMode::Tui,
                ascii_diagrams: false,
                allow_forced_ascii: true,
                mermaid_text_fallback: false,
                wrap_code,
                image_zoom: 100,
                code_scroll: 0,
                code_labels: true,
                code_line_numbers: false,
            },
            &slots,
            &texts,
            &theme,
            &highlighter,
        )
    }

    #[test]
    fn keeps_explicit_heading_ids() {
        let layout = layout("# Heading {#custom}\n", 40, RenderMode::Print);
        assert_eq!(layout.outline[0].id.as_deref(), Some("custom"));
    }

    #[test]
    fn records_link_targets_and_columns() {
        let layout = layout(
            "See [the site](https://example.com) and [notes](notes.md#top).\n",
            80,
            RenderMode::Print,
        );
        let site = layout
            .links
            .iter()
            .find(|link| link.destination == "https://example.com")
            .expect("site link");
        assert!(site.label.contains("the site"), "label={:?}", site.label);
        assert!(site.start < site.end);
        assert!(
            layout
                .links
                .iter()
                .any(|link| link.destination == "notes.md#top")
        );
    }

    #[test]
    fn link_columns_include_list_prefix() {
        let layout = layout("- [link](https://example.com)\n", 40, RenderMode::Print);
        let link = layout.links.first().expect("link");
        assert_eq!(link.start, 2);
        assert_eq!(link.label, "link");
    }

    #[test]
    fn wide_tables_keep_full_width_for_horizontal_scroll() {
        let doc = crate::markdown::parse_document(
            "| A | B | C |\n|---|---|---|\n| a very long cell value | another long value | third long value |\n",
            None,
            std::env::temp_dir(),
            "table".to_string(),
        );
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        let cfg = LayoutConfig {
            width: 24,
            mode: RenderMode::Tui,
            font: FontSize::new(10, 20),
            images: false,
            ascii_diagrams: false,
            allow_forced_ascii: false,
            mermaid_text_fallback: false,
            wrap_code: true,
            image_zoom: 100,
            code_scroll: 0,
            code_labels: false,
            code_line_numbers: false,
        };
        let layout = layout_document(
            &doc,
            cfg,
            &HashMap::new(),
            &HashMap::new(),
            &theme,
            &highlighter,
        );
        assert!(!layout.tables.is_empty());
        assert!(layout.tables[0].width > 24);
        assert!(layout.tables[0].end <= layout.lines.len());
    }

    #[test]
    fn limited_layout_stops_after_requested_lines() {
        let document = crate::markdown::parse_document(
            "# A\n\nfirst\n\n# B\n\nsecond\n",
            None,
            std::env::temp_dir(),
            "test".to_string(),
        );
        let theme = Theme::dark();
        let highlighter = Highlighter::with_theme(false, None);
        let cfg = LayoutConfig {
            width: 40,
            mode: RenderMode::Print,
            font: FontSize::new(10, 20),
            images: false,
            ascii_diagrams: false,
            allow_forced_ascii: false,
            mermaid_text_fallback: false,
            wrap_code: true,
            image_zoom: 100,
            code_scroll: 0,
            code_labels: false,
            code_line_numbers: false,
        };
        let full = layout_document(
            &document,
            cfg,
            &HashMap::new(),
            &HashMap::new(),
            &theme,
            &highlighter,
        );
        let limited = layout_document_limited(
            &document,
            cfg,
            &HashMap::new(),
            &HashMap::new(),
            &theme,
            &highlighter,
            Some(2),
        );
        assert!(!limited.lines.is_empty());
        assert!(limited.lines.len() < full.lines.len());
    }

    #[test]
    fn code_blocks_keep_full_source_and_wrap() {
        let markdown =
            "```rust\nfn main() { println!(\"this line is much too long for the panel\"); }\n```\n";
        let layout = layout(markdown, 30, RenderMode::Print);
        assert_eq!(layout.code_blocks.len(), 1);
        let block = &layout.code_blocks[0];
        assert!(block.text.contains("this line is much too long"));
        assert_eq!(block.lang.as_deref(), Some("rust"));
        let pad_left = if 30 >= 4 { 2 } else { 0 };
        let end = block.end.min(layout.lines.len());
        let text: String = layout.lines[block.start..end]
            .iter()
            .map(|line| {
                line.to_string()
                    .chars()
                    .skip(pad_left)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect();
        assert!(!text.contains('…'));
        assert!(text.contains("this line is much too long"), "text={text:?}");
    }

    #[test]
    fn windows_code_by_display_columns() {
        assert_eq!(window_code("abcdef", 2, 3), "cde");
        assert_eq!(window_code("abcdef", 10, 3), "");
        assert_eq!(window_code("中文字", 2, 2), "文");
    }

    #[test]
    fn truncate_mode_still_keeps_full_code_for_copy() {
        let markdown =
            "```text\nthis line is much too long for the panel and should be truncated\n```\n";
        let layout = layout_with_wrap(markdown, 30, RenderMode::Print, false);
        let text = layout
            .lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains('…'));
        assert!(layout.code_blocks[0].text.contains("should be truncated"));
    }

    #[test]
    fn wraps_long_lines() {
        let text = "word ".repeat(80);
        let layout = layout(&text, 40, RenderMode::Print);
        assert!(layout.lines.len() > 1);
        for line in &layout.lines {
            assert!(line.width() <= 40);
        }
    }

    #[test]
    fn wraps_cjk() {
        let text = "这是一个很长的中文段落，用来测试换行行为是否正确。".repeat(4);
        let layout = layout(&text, 20, RenderMode::Print);
        assert!(layout.lines.len() > 1);
        for line in &layout.lines {
            assert!(line.width() <= 20);
        }
    }

    #[test]
    fn list_items_use_one_marker() {
        let layout = layout(
            "- first item that wraps over a line\n- second\n",
            12,
            RenderMode::Print,
        );
        let text: Vec<String> = layout.lines.iter().map(|line| line.to_string()).collect();
        assert_eq!(text.iter().filter(|line| line.contains('•')).count(), 2);
        assert!(text.iter().any(|line| line.starts_with("  ")));
    }

    #[test]
    fn table_fits_width() {
        let layout = layout(
            "| name | description |\n|---|---|\n| a | a somewhat long description |\n",
            30,
            RenderMode::Print,
        );
        for line in &layout.lines {
            assert!(line.width() <= 30);
        }
    }

    #[test]
    fn print_mode_renders_image_placeholder() {
        let layout = layout("![alt text](missing.png)\n", 80, RenderMode::Print);
        let text = layout
            .lines
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("[image: alt text]"));
    }

    #[test]
    fn headings_produce_outline() {
        let layout = layout("# One\n\n## Two\n", 80, RenderMode::Print);
        assert_eq!(layout.outline.len(), 2);
        assert_eq!(layout.outline[0].title, "One");
        assert_eq!(layout.outline[1].level, 2);
    }

    #[test]
    fn ascii_diagram_mode_renders_text() {
        let doc = parse_document(
            "```plantuml\nAlice -> Bob\n```\n",
            None,
            std::env::temp_dir(),
            "title".to_string(),
        );
        let slots = HashMap::new();
        let mut texts = HashMap::new();
        texts.insert(
            doc.blocks[0].id,
            TextState::Ready("+-------+\n| Alice |\n+-------+\n".to_string()),
        );
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        let layout = layout_document(
            &doc,
            LayoutConfig {
                width: 40,
                mode: RenderMode::Print,
                font: FontSize::new(10, 20),
                images: false,
                ascii_diagrams: true,
                allow_forced_ascii: true,
                mermaid_text_fallback: false,
                wrap_code: true,
                image_zoom: 100,
                code_scroll: 0,
                code_labels: true,
                code_line_numbers: false,
            },
            &slots,
            &texts,
            &theme,
            &highlighter,
        );
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("| Alice |"), "text={text:?}");
        assert!(text.contains("plantuml · text"));
        assert!(!text.contains("[plantuml diagram]"));
    }

    #[test]
    fn cached_text_is_ignored_when_image_mode_is_selected() {
        let doc = parse_document(
            "```plantuml\nAlice -> Bob\n```\n",
            None,
            std::env::temp_dir(),
            "title".to_string(),
        );
        let slots = HashMap::new();
        let mut texts = HashMap::new();
        texts.insert(doc.blocks[0].id, TextState::Ready("| Alice |".to_string()));
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        let layout = layout_document(
            &doc,
            LayoutConfig {
                width: 40,
                mode: RenderMode::Tui,
                font: FontSize::new(10, 20),
                images: true,
                ascii_diagrams: false,
                allow_forced_ascii: true,
                mermaid_text_fallback: false,
                wrap_code: true,
                image_zoom: 100,
                code_scroll: 0,
                code_labels: true,
                code_line_numbers: false,
            },
            &slots,
            &texts,
            &theme,
            &highlighter,
        );
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("| Alice |"), "text={text:?}");
    }

    #[test]
    fn per_fence_ascii_diagram_renders_without_global_mode() {
        let doc = parse_document(
            "```plantuml ascii\nAlice -> Bob\n```\n",
            None,
            std::env::temp_dir(),
            "title".to_string(),
        );
        let slots = HashMap::new();
        let mut texts = HashMap::new();
        texts.insert(
            doc.blocks[0].id,
            TextState::Ready("Alice -> Bob".to_string()),
        );
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        let layout = layout_document(
            &doc,
            LayoutConfig {
                width: 40,
                mode: RenderMode::Print,
                font: FontSize::new(10, 20),
                images: false,
                ascii_diagrams: false,
                allow_forced_ascii: true,
                mermaid_text_fallback: false,
                wrap_code: true,
                image_zoom: 100,
                code_scroll: 0,
                code_labels: true,
                code_line_numbers: false,
            },
            &slots,
            &texts,
            &theme,
            &highlighter,
        );
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Alice -> Bob"), "text={text:?}");
        assert!(text.contains("plantuml · text"));
        assert!(!text.contains("[plantuml diagram]"));
    }

    #[test]
    fn failed_text_diagram_falls_back_to_the_image() {
        let doc = parse_document(
            "```plantuml\n@startuml\nA -> B\n@enduml\n```\n",
            None,
            std::env::temp_dir(),
            "title".to_string(),
        );
        let mut slots = HashMap::new();
        slots.insert(
            doc.blocks[0].id,
            Slot::loading(
                "diagram".to_string(),
                String::new(),
                Some(DiagramKind::PlantUml),
                None,
            ),
        );
        let mut texts = HashMap::new();
        texts.insert(
            doc.blocks[0].id,
            TextState::Failed("PlantUML failed: height=0.0".to_string()),
        );
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        let layout = layout_document(
            &doc,
            LayoutConfig {
                width: 40,
                mode: RenderMode::Tui,
                font: FontSize::new(10, 20),
                images: true,
                ascii_diagrams: true,
                allow_forced_ascii: true,
                mermaid_text_fallback: false,
                wrap_code: true,
                image_zoom: 100,
                code_scroll: 0,
                code_labels: true,
                code_line_numbers: false,
            },
            &slots,
            &texts,
            &theme,
            &highlighter,
        );
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("loading plantuml diagram"), "text={text:?}");
        assert!(!text.contains("height=0.0"), "text={text:?}");
    }

    #[test]
    fn failed_text_diagram_keeps_the_error_without_images() {
        let doc = parse_document(
            "```plantuml\n@startuml\nA -> B\n@enduml\n```\n",
            None,
            std::env::temp_dir(),
            "title".to_string(),
        );
        let slots = HashMap::new();
        let mut texts = HashMap::new();
        texts.insert(
            doc.blocks[0].id,
            TextState::Failed("PlantUML failed: height=0.0".to_string()),
        );
        let theme = Theme::dark();
        let highlighter = Highlighter::new(false);
        let layout = layout_document(
            &doc,
            LayoutConfig {
                width: 40,
                mode: RenderMode::Print,
                font: FontSize::new(10, 20),
                images: false,
                ascii_diagrams: true,
                allow_forced_ascii: true,
                mermaid_text_fallback: false,
                wrap_code: true,
                image_zoom: 100,
                code_scroll: 0,
                code_labels: true,
                code_line_numbers: false,
            },
            &slots,
            &texts,
            &theme,
            &highlighter,
        );
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("height=0.0"), "text={text:?}");
    }

    #[test]
    fn headings_use_typography_instead_of_hash_markers() {
        let layout = layout("# One\n\n## Two\n\n### Three\n", 80, RenderMode::Print);
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains('#'), "text={text:?}");
        assert!(text.contains('━'));
        assert!(text.contains('─'));
    }

    #[test]
    fn tight_list_items_keep_inline_code() {
        let layout = layout("- item `code`\n", 80, RenderMode::Print);
        let text = layout
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("|");
        assert!(text.contains("code"), "text={text:?}");
    }
}
