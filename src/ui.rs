use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui_image::sliced::{SignedPosition, SlicedImage};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, BookmarkKind, Focus, PaletteMode, SearchScope};
use crate::theme::Theme;

const MAX_CONTENT_WIDTH: u16 = 110;
const MIN_CONTENT_WIDTH: u16 = 24;
const MIN_SIDEBAR_WIDTH: u16 = 10;

#[derive(Debug, Clone, Copy)]
pub struct UiMetrics {
    pub max_content_width: u16,
    pub min_content_width: u16,
    pub min_sidebar_width: u16,
    pub explorer_width: Option<u16>,
    pub toc_width: Option<u16>,
}

impl Default for UiMetrics {
    fn default() -> Self {
        Self {
            max_content_width: MAX_CONTENT_WIDTH,
            min_content_width: MIN_CONTENT_WIDTH,
            min_sidebar_width: MIN_SIDEBAR_WIDTH,
            explorer_width: None,
            toc_width: None,
        }
    }
}

static UI_METRICS: OnceLock<UiMetrics> = OnceLock::new();

pub fn configure_metrics(metrics: UiMetrics) {
    let _ = UI_METRICS.set(metrics);
}

fn metrics() -> UiMetrics {
    *UI_METRICS.get().unwrap_or(&UiMetrics::default())
}

pub struct Chrome {
    pub explorer: Option<Rect>,
    pub toc: Option<Rect>,
    pub content: Rect,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WidthOverrides {
    pub explorer: Option<u16>,
    pub toc: Option<u16>,
    pub content: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSide {
    Explorer,
    Toc,
}

fn sidebar_widths(
    terminal_width: u16,
    explorer: bool,
    toc: bool,
    overrides: WidthOverrides,
) -> (u16, u16) {
    let metrics = metrics();
    let mut left = if explorer {
        overrides
            .explorer
            .or(metrics.explorer_width)
            .map(|width| width.clamp(metrics.min_sidebar_width, terminal_width))
            .unwrap_or_else(|| (terminal_width / 4).clamp(16, 30))
            .min(terminal_width)
    } else {
        0
    };
    let mut right = if toc {
        overrides
            .toc
            .or(metrics.toc_width)
            .map(|width| width.clamp(metrics.min_sidebar_width, terminal_width))
            .unwrap_or_else(|| (terminal_width / 4).clamp(16, 32))
            .min(terminal_width)
    } else {
        0
    };
    let gaps = u16::from(left > 0) + u16::from(right > 0);
    while terminal_width.saturating_sub(left + right + gaps) < metrics.min_content_width {
        if left >= right && left > metrics.min_sidebar_width {
            left -= 1;
        } else if right > metrics.min_sidebar_width {
            right -= 1;
        } else {
            break;
        }
    }
    (left, right)
}

/// Widest content area that fits the terminal with the current sidebars.
pub fn max_content_width_for(
    terminal_width: u16,
    explorer: bool,
    toc: bool,
    overrides: WidthOverrides,
) -> u16 {
    let (left, right) = sidebar_widths(terminal_width, explorer, toc, overrides);
    let gaps = u16::from(left > 0) + u16::from(right > 0);
    let available = if left == 0 && right == 0 {
        terminal_width.saturating_sub(4)
    } else {
        terminal_width.saturating_sub(left + right + gaps)
    };
    available.max(1)
}

/// Smallest and largest width a sidebar may take while the content keeps
/// `min_content_width` columns.
pub fn sidebar_width_range(
    terminal_width: u16,
    explorer: bool,
    toc: bool,
    overrides: WidthOverrides,
    side: SidebarSide,
) -> (u16, u16) {
    let metrics = metrics();
    let (left, right) = sidebar_widths(terminal_width, explorer, toc, overrides);
    let (other, open) = match side {
        SidebarSide::Explorer => (right, explorer),
        SidebarSide::Toc => (left, toc),
    };
    if !open {
        return (0, 0);
    }
    let gaps = u16::from(explorer) + u16::from(toc);
    let maximum = terminal_width
        .saturating_sub(other + gaps + metrics.min_content_width)
        .max(metrics.min_sidebar_width);
    (metrics.min_sidebar_width.min(maximum), maximum)
}

pub fn content_width_for(
    terminal_width: u16,
    explorer: bool,
    toc: bool,
    overrides: WidthOverrides,
) -> u16 {
    let available = max_content_width_for(terminal_width, explorer, toc, overrides);
    if toc {
        available.clamp(1, metrics().max_content_width)
    } else {
        // Without a TOC allow a wider reading column, but leave margins on both
        // sides instead of using every terminal column.
        available.clamp(1, WIDE_CONTENT_WIDTH)
    }
}

const WIDE_CONTENT_WIDTH: u16 = 160;

/// Columns holding the draggable separators around the content area.
pub fn content_separators(content: Rect, body: Rect) -> Option<(u16, u16)> {
    if content.width == 0 || body.height == 0 || body.width < 5 {
        return None;
    }
    let left = content.x.checked_sub(1)?;
    let right = content.x.checked_add(content.width)?;
    if left >= body.x && right < body.x.saturating_add(body.width) && right > left {
        Some((left, right))
    } else {
        None
    }
}

pub fn chrome(area: Rect, explorer: bool, toc: bool, widths: WidthOverrides) -> Chrome {
    if area.width == 0 || area.height == 0 {
        return Chrome {
            explorer: None,
            toc: None,
            content: Rect::default(),
        };
    }
    let height = area.height.saturating_sub(1);
    let (left, right) = sidebar_widths(area.width, explorer, toc, widths);
    let explorer_rect = (left > 0 && height > 0).then(|| Rect::new(area.x, area.y, left, height));
    let toc_rect = (right > 0 && height > 0).then(|| {
        Rect::new(
            area.x + area.width.saturating_sub(right),
            area.y,
            right,
            height,
        )
    });
    let start = area.x + left + u16::from(left > 0);
    let end = area.x + area.width - right - u16::from(right > 0);
    let available = end.saturating_sub(start);
    let width = widths
        .content
        .map(|width| width.clamp(1, available))
        .unwrap_or_else(|| content_width_for(area.width, explorer, toc, widths));
    let x = start + available.saturating_sub(width) / 2;
    Chrome {
        explorer: explorer_rect,
        toc: toc_rect,
        content: Rect::new(x, area.y, width.min(available.max(1)), height),
    }
}

pub fn panel_inner(rect: Rect) -> Rect {
    if rect.width < 3 || rect.height < 3 {
        Rect::default()
    } else {
        Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2)
    }
}

pub fn list_offset(selected: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len <= visible {
        0
    } else {
        selected.saturating_sub(visible / 2).min(len - visible)
    }
}

pub fn body_area(area: Rect) -> Rect {
    if area.height >= 4 {
        Rect::new(area.x, area.y + 1, area.width, area.height - 2)
    } else {
        area
    }
}

pub fn split_content(content: Rect, sticky: bool) -> (Option<Rect>, Rect) {
    if sticky && content.height > 0 {
        (
            Some(Rect::new(content.x, content.y, content.width, 1)),
            Rect::new(
                content.x,
                content.y.saturating_add(1),
                content.width,
                content.height.saturating_sub(1),
            ),
        )
    } else {
        (None, content)
    }
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    if area.width == 0 || area.height == 0 {
        return;
    }
    draw_tab_bar(frame, app, area);
    let body = body_area(area);
    let chrome = chrome(body, app.explorer_open, app.toc_open, app.width_overrides());
    let (sticky, content) = split_content(chrome.content, app.sticky_heading);
    if let Some(sticky) = sticky {
        draw_sticky_heading(frame, app, sticky);
    }

    if content.width > 0 && content.height > 0 {
        draw_content(frame, app, content);
        draw_images(frame, app, content);
    }
    draw_width_separators(frame, app, chrome.content, body);
    draw_status(frame, app, body);
    draw_hint_bar(frame, app, area);
    if let Some(rect) = chrome.explorer {
        draw_explorer(frame, app, rect);
    }
    if let Some(rect) = chrome.toc {
        draw_toc(frame, app, rect);
    }
    if app
        .search_results
        .as_ref()
        .is_some_and(|results| results.open)
    {
        draw_search_results(frame, app, area);
    }
    if app.bookmark_picker.is_some() {
        draw_bookmarks(frame, app, area);
    }
    if app.quick_open.is_some() {
        draw_quick_open(frame, app, area);
    }
    if app.link_picker.is_some() {
        draw_link_picker(frame, app, area);
    }

    if app.palette.is_some() {
        draw_palette(frame, app, area);
    }
}

pub enum TabHit {
    Tab(PathBuf),
    Close(PathBuf),
}

const TAB_OVERFLOW_WIDTH: u16 = 6;

fn tab_rects(
    area: Rect,
    tabs: &[PathBuf],
    labels: &[String],
    active: Option<&std::path::Path>,
) -> Vec<(Rect, PathBuf, String)> {
    let specs: Vec<(PathBuf, String, u16)> = tabs
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let name = labels.get(index).cloned().unwrap_or_else(|| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            });
            let label_width = UnicodeWidthStr::width(name.as_str());
            let width = (label_width as u16 + 5).clamp(10, 30);
            let label_area = width.saturating_sub(2) as usize;
            let label = truncate(&format!(" {name} "), label_area);
            let padding =
                " ".repeat(label_area.saturating_sub(UnicodeWidthStr::width(label.as_str())));
            (path.clone(), format!("{label}{padding}"), width)
        })
        .collect();
    if specs.is_empty() {
        return Vec::new();
    }
    let active_index = active
        .and_then(|active| tabs.iter().position(|path| path == active))
        .unwrap_or(0);
    let total: u16 = specs.iter().map(|(_, _, width)| *width).sum();
    let budget = if total > area.width {
        area.width.saturating_sub(TAB_OVERFLOW_WIDTH)
    } else {
        area.width
    };
    if budget == 0 {
        return Vec::new();
    }
    let mut start = 0usize;
    if total > budget {
        start = active_index.saturating_sub(2);
        loop {
            let mut used = 0u16;
            let mut count = 0usize;
            for (_, _, width) in &specs[start..] {
                let width = (*width).min(budget);
                if count > 0 && used.saturating_add(width) > budget {
                    break;
                }
                used = used.saturating_add(width);
                count += 1;
            }
            if count == 0 || active_index < start.saturating_add(count) {
                break;
            }
            start += 1;
        }
    }
    let mut rects = Vec::new();
    let mut x = area.x;
    for (path, label, width) in specs.into_iter().skip(start) {
        let width = width.min(budget.saturating_sub(x.saturating_sub(area.x)));
        if width == 0 {
            break;
        }
        rects.push((Rect::new(x, area.y, width, 1), path, label));
        x = x.saturating_add(width);
        if x >= area.x.saturating_add(budget) {
            break;
        }
    }
    rects
}

pub fn tab_hit(
    area: Rect,
    tabs: &[PathBuf],
    labels: &[String],
    active: Option<&std::path::Path>,
    column: u16,
    row: u16,
) -> Option<TabHit> {
    if row != area.y {
        return None;
    }
    tab_rects(area, tabs, labels, active)
        .into_iter()
        .find(|(rect, _, _)| column >= rect.x && column < rect.x.saturating_add(rect.width))
        .map(|(rect, path, _)| {
            if column >= rect.x.saturating_add(rect.width.saturating_sub(2)) {
                TabHit::Close(path)
            } else {
                TabHit::Tab(path)
            }
        })
}

fn draw_tab_bar(frame: &mut Frame, app: &App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let bar = Rect::new(area.x, area.y, area.width, 1);
    let bg = Style::default().bg(app.theme.status_bg);
    frame.render_widget(Paragraph::new(Line::default()).style(bg), bar);
    let tabs = app.tab_paths();
    if tabs.is_empty() {
        let label = truncate(&format!(" {} ", app.source_label), area.width as usize);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                label,
                Style::default().bg(app.theme.status_bg).fg(app.theme.muted),
            ))),
            bar,
        );
        return;
    }
    let labels = app.tab_labels();
    let rects = tab_rects(area, &tabs, &labels, app.doc.path.as_deref());
    let hidden = tabs.len().saturating_sub(rects.len());
    for (rect, path, label) in rects {
        let active = app.doc.path.as_deref() == Some(path.as_path());
        let style = if active {
            Style::default()
                .bg(app.theme.panel_bg)
                .fg(app.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(app.theme.status_bg).fg(app.theme.muted)
        };
        let close_style = if active {
            Style::default().bg(app.theme.panel_bg).fg(app.theme.fg)
        } else {
            Style::default().bg(app.theme.status_bg).fg(app.theme.faint)
        };
        let label_rect = Rect::new(rect.x, rect.y, rect.width.saturating_sub(2), rect.height);
        let close_rect = Rect::new(
            rect.x.saturating_add(rect.width.saturating_sub(2)),
            rect.y,
            2,
            rect.height,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(label, style))),
            label_rect,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(" ×", close_style))),
            close_rect,
        );
    }
    if hidden > 0 && area.width >= TAB_OVERFLOW_WIDTH {
        let indicator = Rect::new(
            area.x + area.width.saturating_sub(TAB_OVERFLOW_WIDTH),
            area.y,
            TAB_OVERFLOW_WIDTH,
            1,
        );
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(" +{hidden} "),
                Style::default()
                    .bg(app.theme.status_bg)
                    .fg(app.theme.warning)
                    .add_modifier(Modifier::BOLD),
            ))),
            indicator,
        );
    }
}

fn draw_sticky_heading(frame: &mut Frame, app: &App, area: Rect) {
    let title = app
        .current_section()
        .unwrap_or_else(|| app.doc.title.as_str());
    let text = truncate(&format!("▎ {title}"), area.width as usize);
    let style = Style::default()
        .bg(app.theme.panel_bg)
        .fg(app.theme.accent)
        .add_modifier(Modifier::BOLD);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(text, style)))
            .style(Style::default().bg(app.theme.panel_bg)),
        area,
    );
}

fn draw_content(frame: &mut Frame, app: &App, content: Rect) {
    if app.layout.lines.is_empty() {
        let paragraph = Paragraph::new(Text::from(vec![Line::from(Span::styled(
            "(empty document)",
            Style::default().fg(app.theme.faint),
        ))]));
        frame.render_widget(paragraph, content);
        return;
    }
    let start = app.scroll.min(app.layout.lines.len());
    let end = (start + content.height as usize).min(app.layout.lines.len());
    let mut marks: HashMap<usize, Vec<(usize, usize, bool)>> = HashMap::new();
    let first_match = app.search.matches.partition_point(|item| item.line < start);
    for (index, item) in app.search.matches.iter().enumerate().skip(first_match) {
        if item.line >= end {
            break;
        }
        marks.entry(item.line).or_default().push((
            item.start,
            item.end,
            app.search.current == Some(index),
        ));
    }
    let mut lines = Vec::with_capacity(end.saturating_sub(start));
    for index in start..end {
        let line = &app.layout.lines[index];
        let mut rendered = match marks.get(&index) {
            Some(ranges) => highlight_line(line, ranges, &app.theme),
            None => line.clone(),
        };
        if let Some(selection) = app.selection
            && let Some((from, to)) = selection.line_range(index)
        {
            rendered = style_display_range(&rendered, from, to, app.theme.selection_style());
        }
        if let Some(table) = app
            .layout
            .tables
            .iter()
            .find(|table| index >= table.start && index < table.end)
        {
            let max = table.width.saturating_sub(content.width as usize);
            let offset = app.table_scroll.min(max);
            if offset > 0 {
                rendered = slice_line_columns(&rendered, offset, content.width as usize);
            }
        }
        lines.push(rendered);
    }
    let paragraph = Paragraph::new(Text::from(lines));
    frame.render_widget(paragraph, content);
}

fn draw_images(frame: &mut Frame, app: &mut App, content: Rect) {
    let images = app.layout.images.clone();
    let picker = app.picker.clone();
    for placed in &images {
        let y = placed.y as i64 - app.scroll as i64;
        let top = y;
        let bottom = y + i64::from(placed.height);
        if bottom <= 0 || top >= i64::from(content.height) {
            continue;
        }
        let Some(slot) = app.slots.get_mut(&placed.slot_id) else {
            continue;
        };
        if slot.is_ready() {
            slot.ensure_protocol(&picker, placed.width.max(1));
        }
        let Some(protocol) = slot.protocol.as_ref() else {
            continue;
        };
        let y = y.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
        let x = (i32::from(placed.x) - i32::from(app.image_pan))
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let widget = SlicedImage::new(protocol, SignedPosition::from((x, y)));
        frame.render_widget(widget, content);
    }
}

fn draw_hint_bar(frame: &mut Frame, app: &App, area: Rect) {
    if area.height < 4 {
        return;
    }
    let row = Rect::new(
        area.x,
        area.y.saturating_add(area.height).saturating_sub(1),
        area.width,
        1,
    );
    let text = truncate(&format!(" {} ", app.persistent_hint()), area.width as usize);
    let style = Style::default().bg(app.theme.panel_bg).fg(app.theme.muted);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(text, style)))
            .style(Style::default().bg(app.theme.panel_bg)),
        row,
    );
}

fn draw_width_separators(frame: &mut Frame, app: &App, content: Rect, body: Rect) {
    let Some((left, right)) = content_separators(content, body) else {
        return;
    };
    let glyph = if app.width_drag.is_some() {
        "┃"
    } else {
        "│"
    };
    let style = Style::default().fg(app.theme.border);
    for column in [left, right] {
        let lines = (0..body.height)
            .map(|_| Line::from(Span::styled(glyph, style)))
            .collect::<Vec<_>>();
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(column, body.y, 1, body.height),
        );
    }
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let status_area = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
    let bg = Style::default()
        .bg(app.theme.status_bg)
        .fg(app.theme.status_fg);

    let mut left = if let Some((index, total)) = app.tab_position() {
        format!(" [{index}/{total}] {} ", app.source_label)
    } else {
        format!(" {} ", app.source_label)
    };
    let mut right = format!(" {}% · {} ", app.progress_percent(), app.protocol_name());
    if app.pending() > 0 {
        right = format!(
            " {}% · {} · rendering {} ",
            app.progress_percent(),
            app.protocol_name(),
            app.pending()
        );
    }
    if app.focus != Focus::Content {
        right = format!("{} · {}", app.focus.label(), right.trim_start());
    }
    let search_flags = app.search.flags();
    let search_center = if app.search.prompt {
        let mut text = format!(
            "search{search_flags}: {}  {} {}",
            app.search.prompt_display(),
            app.search.matches.len(),
            if app.search.workspace {
                "file matches"
            } else {
                "matches"
            }
        );
        if let Some(error) = &app.search.error {
            text.push_str("  ");
            text.push_str(error.lines().next().unwrap_or("invalid search pattern"));
        }
        Some(text)
    } else if app.search.is_active() {
        Some(format!(
            "/{}{}  {}/{}",
            app.search.query,
            search_flags,
            app.search.current.map(|index| index + 1).unwrap_or(0),
            app.search.matches.len()
        ))
    } else {
        None
    };
    let hover_center = app
        .hover_link
        .as_ref()
        .map(|target| format!("link → {target}"));
    let toc_filter_center = app
        .toc_filter_prompt
        .then(|| format!("toc filter: {}▌", app.toc_filter));
    let tree_filter_center = app
        .tree_filter_prompt
        .then(|| format!("file filter: {}▌", app.file_tree.filter));
    let center_source = if app.search.prompt {
        search_center.clone().unwrap_or_default()
    } else if let Some(filter) = toc_filter_center.clone() {
        filter
    } else if let Some(filter) = tree_filter_center.clone() {
        filter
    } else {
        app.message
            .clone()
            .or(search_center)
            .or(hover_center)
            .or_else(|| app.current_section().map(ToString::to_string))
            .or_else(|| Some(app.doc.title.clone()))
            .unwrap_or_default()
    };
    let center_style = if app.message.is_some() && !app.search.prompt {
        Style::default()
            .bg(app.theme.status_bg)
            .fg(app.theme.warning)
    } else if app.search.prompt
        || app.search.is_active()
        || app.toc_filter_prompt
        || app.tree_filter_prompt
    {
        Style::default()
            .bg(app.theme.status_bg)
            .fg(app.theme.accent)
    } else if app.hover_link.is_some() {
        Style::default()
            .bg(app.theme.status_bg)
            .fg(app.theme.link)
            .add_modifier(Modifier::UNDERLINED)
    } else {
        Style::default().bg(app.theme.status_bg).fg(app.theme.muted)
    };

    let width = area.width as usize;
    let mut right_width = UnicodeWidthStr::width(right.as_str());
    if width < 20 {
        left.clear();
        right = format!("{}%", app.progress_percent());
        right_width = right.len();
    } else if UnicodeWidthStr::width(left.as_str()) + right_width + 4 > width {
        right = format!("{}%", app.progress_percent());
        right_width = right.len();
        let max_left = width.saturating_sub(right_width + 4).max(1);
        left = truncate(&left, max_left);
    }
    let left_width = UnicodeWidthStr::width(left.as_str());
    let center_budget = width.saturating_sub(left_width + right_width + 2);
    let center = truncate(&center_source, center_budget);
    let center_width = UnicodeWidthStr::width(center.as_str());
    let padding = width.saturating_sub(left_width + center_width + right_width);

    let line = Line::from(vec![
        Span::styled(left, bg),
        Span::raw(" "),
        Span::styled(center, center_style),
        Span::raw(" ".repeat(padding.saturating_sub(1))),
        Span::styled(right, bg),
    ]);
    frame.render_widget(Paragraph::new(line).style(bg), status_area);
}

pub fn search_results_rect(area: Rect) -> Rect {
    let width = area.width.saturating_sub(4).clamp(area.width.min(32), 110);
    let max_height = area.height.saturating_sub(2).max(3);
    let height = area.height.saturating_sub(4).clamp(10, 26).min(max_height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

pub fn search_results_list_rect(area: Rect) -> Rect {
    panel_inner(search_results_rect(area))
}

fn draw_search_results(frame: &mut Frame, app: &App, area: Rect) {
    let Some(results) = &app.search_results else {
        return;
    };
    if !results.open || results.items.is_empty() {
        return;
    }
    let popup = search_results_rect(area);
    frame.render_widget(Clear, popup);
    let scope = match results.scope {
        SearchScope::File => "file",
        SearchScope::Workspace => "workspace",
    };
    let suffix = if results.truncated { "+" } else { "" };
    let title = format!(
        " search results · {scope} · {}{suffix} ",
        results.items.len()
    );
    let block = Block::bordered()
        .title(truncate(&title, popup.width.saturating_sub(2) as usize))
        .border_style(Style::default().fg(app.theme.border))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let visible = inner.height as usize;
    let offset = list_offset(results.selected, results.items.len(), visible);
    let mut lines = Vec::new();
    for (index, item) in results.items.iter().enumerate().skip(offset).take(visible) {
        let marker = if index == results.selected {
            "▸ "
        } else {
            "  "
        };
        let location = match results.scope {
            SearchScope::File => format!("L{}", item.line + 1),
            SearchScope::Workspace => format!("{}:{}", item.display, item.line + 1),
        };
        let text = format!("{marker}{location}  {}", item.preview);
        let text = truncate(&text, inner.width as usize);
        let padding = " "
            .repeat((inner.width as usize).saturating_sub(UnicodeWidthStr::width(text.as_str())));
        let style = if index == results.selected {
            app.theme.selection_style()
        } else {
            Style::default().fg(app.theme.fg)
        };
        lines.push(Line::from(Span::styled(format!("{text}{padding}"), style)));
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

fn draw_bookmarks(frame: &mut Frame, app: &App, area: Rect) {
    let Some(picker) = &app.bookmark_picker else {
        return;
    };
    let filtered = app.filtered_bookmark_indices();
    let total = match picker.kind {
        BookmarkKind::Document => app.current_bookmarks().len(),
        BookmarkKind::Files => app.bookmarked_files().len(),
    };
    if total == 0 && picker.rename.is_none() && !picker.search_prompt {
        return;
    }
    let width = area.width.saturating_sub(8).clamp(area.width.min(30), 96);
    let max_height = area.height.saturating_sub(2).max(3);
    let height = (filtered.len().max(1) as u16 + 2).min(max_height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);
    frame.render_widget(Clear, popup);
    let title = if let Some(name) = &picker.rename {
        format!(" rename bookmark · {name}▌ ")
    } else if picker.search_prompt {
        format!(" bookmarks · filter: {}▌ ", picker.query)
    } else if !picker.query.is_empty() {
        format!(
            " bookmarks · /{} · {}/{} ",
            picker.query,
            filtered.len(),
            total
        )
    } else if width >= 76 {
        match picker.kind {
            BookmarkKind::Document => {
                " bookmarks · Enter open · / filter · r rename · d delete · Esc close ".to_string()
            }
            BookmarkKind::Files => {
                " file bookmarks · Enter open · / filter · d delete · Esc close ".to_string()
            }
        }
    } else {
        match picker.kind {
            BookmarkKind::Document => " bookmarks ".to_string(),
            BookmarkKind::Files => " file bookmarks ".to_string(),
        }
    };
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(app.theme.border))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let visible = inner.height as usize;
    let offset = list_offset(picker.selected, filtered.len(), visible);
    let mut lines = Vec::new();
    if filtered.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no matches)",
            Style::default().fg(app.theme.faint),
        )));
    }
    for (position, original) in filtered.iter().enumerate().skip(offset).take(visible) {
        let marker = if position == picker.selected {
            "▸ "
        } else {
            "  "
        };
        let text = match picker.kind {
            BookmarkKind::Document => {
                let Some(item) = app.current_bookmarks().get(*original).cloned() else {
                    continue;
                };
                format!("{marker}L{:<4} {}", item.line + 1, item.label)
            }
            BookmarkKind::Files => {
                let Some(path) = app.bookmarked_files().get(*original).cloned() else {
                    continue;
                };
                let display = path
                    .strip_prefix(&app.file_tree.root)
                    .unwrap_or(&path)
                    .display();
                format!("{marker}{display}")
            }
        };
        let text = truncate(&text, inner.width as usize);
        let padding = " "
            .repeat((inner.width as usize).saturating_sub(UnicodeWidthStr::width(text.as_str())));
        let style = if position == picker.selected {
            app.theme.selection_style()
        } else {
            Style::default().fg(app.theme.fg)
        };
        lines.push(Line::from(Span::styled(format!("{text}{padding}"), style)));
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

pub fn quick_open_rect(area: Rect) -> Rect {
    let width = area.width.saturating_sub(2).clamp(area.width.min(30), 110);
    let max_height = area.height.saturating_sub(2).max(3);
    let height = area.height.saturating_sub(4).clamp(8, 24).min(max_height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

pub fn quick_open_list_rect(area: Rect) -> Rect {
    let inner = panel_inner(quick_open_rect(area));
    Rect::new(
        inner.x,
        inner.y.saturating_add(2),
        inner.width,
        inner.height.saturating_sub(2),
    )
}

fn draw_quick_open(frame: &mut Frame, app: &App, area: Rect) {
    let Some(open) = &app.quick_open else {
        return;
    };
    let popup = quick_open_rect(area);
    let width = popup.width;
    frame.render_widget(Clear, popup);
    let title = if width >= 50 {
        format!(
            " {} · Esc close · {}/{} ",
            if open.tabs_only {
                "tabs"
            } else if open.recent_only {
                "recent files"
            } else {
                "open file"
            },
            open.filtered.len(),
            open.items.len()
        )
    } else {
        format!(" open {}/{} ", open.filtered.len(), open.items.len())
    };
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(app.theme.border))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let query = format!("> {}▌", open.query);
    let query = truncate(&query, inner.width as usize);
    let mut lines = vec![Line::from(Span::styled(
        query,
        Style::default().fg(app.theme.accent),
    ))];
    if inner.height >= 2 {
        lines.push(Line::default());
    }
    let list_height = inner.height.saturating_sub(2) as usize;
    if list_height > 0 {
        if open.filtered.is_empty() {
            lines.push(Line::from(Span::styled(
                " (no matches)",
                Style::default().fg(app.theme.muted),
            )));
        } else {
            let offset = list_offset(open.selected, open.filtered.len(), list_height);
            for (row, index) in open
                .filtered
                .iter()
                .enumerate()
                .skip(offset)
                .take(list_height)
            {
                let item = &open.items[*index];
                let selected = row == open.selected;
                let marker = if selected { "▸ " } else { "  " };
                let recent = if item.recent { "★ " } else { "  " };
                let text = format!("{marker}{recent}{}", item.display);
                let text = truncate(&text, inner.width as usize);
                let padding = " ".repeat(
                    (inner.width as usize).saturating_sub(UnicodeWidthStr::width(text.as_str())),
                );
                let style = if selected {
                    app.theme.selection_style()
                } else if item.recent {
                    Style::default().fg(app.theme.accent)
                } else {
                    Style::default().fg(app.theme.fg)
                };
                lines.push(Line::from(Span::styled(format!("{text}{padding}"), style)));
            }
        }
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

fn draw_link_picker(frame: &mut Frame, app: &App, area: Rect) {
    let Some(picker) = &app.link_picker else {
        return;
    };
    if picker.items.is_empty() {
        return;
    }
    let width = area.width.saturating_sub(8).clamp(area.width.min(24), 96);
    let max_height = area.height.saturating_sub(2).max(3);
    let height = (picker.items.len() as u16 + 2).min(max_height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let popup = Rect::new(x, y, width, height);
    frame.render_widget(Clear, popup);
    let title = if width >= 40 {
        " links · Enter open · Esc close "
    } else {
        " links "
    };
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(app.theme.border))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let visible = inner.height as usize;
    let offset = list_offset(picker.selected, picker.items.len(), visible);
    let mut lines = Vec::with_capacity(visible);
    for (index, item) in picker.items.iter().enumerate().skip(offset).take(visible) {
        let selected = index == picker.selected;
        let marker = if selected { "▸ " } else { "  " };
        let label = item.label.trim();
        let text = if label.is_empty() || label == item.target {
            format!("{marker}{}", item.target)
        } else {
            format!("{marker}{label}  →  {}", item.target)
        };
        let text = truncate(&text, inner.width as usize);
        let padding = " "
            .repeat((inner.width as usize).saturating_sub(UnicodeWidthStr::width(text.as_str())));
        let style = if selected {
            app.theme.selection_style()
        } else {
            Style::default().fg(app.theme.fg)
        };
        lines.push(Line::from(Span::styled(format!("{text}{padding}"), style)));
    }
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

fn draw_palette(frame: &mut Frame, app: &App, area: Rect) {
    let Some(palette) = &app.palette else {
        return;
    };
    if area.width < 24 || area.height < 6 {
        return;
    }
    let items = app.palette_items();
    let width = area.width.saturating_sub(4).clamp(area.width.min(30), 88);
    let height = area.height.saturating_sub(2).min(24).max(6);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    let popup = Rect::new(x, y, width, height);
    frame.render_widget(Clear, popup);
    let title = match palette.mode {
        PaletteMode::Help => " Help · type to filter ",
        PaletteMode::Commands => " Commands · type to filter ",
    };
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(app.theme.border))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let inner_height = inner.height as usize;
    let inner_width = inner.width as usize;
    let selected = palette.selected.min(items.len().saturating_sub(1));
    let list_height = inner_height.saturating_sub(3);
    let offset = list_offset(selected, items.len(), list_height);
    let mut lines = Vec::with_capacity(inner_height);
    let mut filter = vec![Span::styled(
        "> ",
        Style::default()
            .fg(app.theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
    if palette.query.is_empty() {
        filter.push(Span::styled(
            "type to filter…",
            Style::default().fg(app.theme.faint),
        ));
    } else {
        filter.push(Span::styled(
            truncate(&palette.query, inner_width.saturating_sub(4)),
            Style::default().fg(app.theme.fg),
        ));
    }
    filter.push(Span::styled("▌", Style::default().fg(app.theme.accent)));
    lines.push(Line::from(filter));
    lines.push(Line::default());
    for row in 0..list_height {
        let index = offset + row;
        let Some(item) = items.get(index) else {
            lines.push(Line::default());
            continue;
        };
        let is_selected = index == selected;
        let base = if is_selected {
            app.theme.selection_style()
        } else {
            Style::default().fg(app.theme.fg)
        };
        let key = if is_selected {
            base.add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.accent)
        };
        let detail_width = UnicodeWidthStr::width(item.detail.as_str());
        let label_budget = inner_width.saturating_sub(detail_width.saturating_add(3));
        let label = truncate(item.label, label_budget);
        let label_width = UnicodeWidthStr::width(label.as_str());
        let padding = inner_width.saturating_sub(label_width + detail_width + 2);
        lines.push(Line::from(vec![
            Span::styled(format!(" {label}{}", " ".repeat(padding)), base),
            Span::styled(format!("{} ", item.detail), key),
        ]));
    }
    let footer = match palette.mode {
        PaletteMode::Help => "Enter run · ↑/↓/wheel scroll · Esc close · type to search",
        PaletteMode::Commands => "Enter run · ↑/↓/wheel scroll · Esc close · Ctrl-U clear",
    };
    lines.push(Line::from(Span::styled(
        format!(" {}", truncate(footer, inner_width.saturating_sub(1))),
        Style::default().fg(app.theme.muted),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines)).style(Style::default().bg(app.theme.panel_bg)),
        inner,
    );
}

fn slice_line_columns(line: &Line<'static>, from: usize, width: usize) -> Line<'static> {
    let to = from.saturating_add(width);
    let mut spans = Vec::new();
    let mut cell = 0usize;
    for span in &line.spans {
        let mut text = String::new();
        let mut style = span.style;
        for ch in span.content.chars() {
            let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
            let start = cell;
            let end = cell + ch_width;
            if end > from && start < to {
                text.push(ch);
                style = span.style;
            } else if !text.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut text), style));
            }
            cell = end;
        }
        if !text.is_empty() {
            spans.push(Span::styled(text, style));
        }
    }
    let mut out = Line::from(spans);
    out.style = line.style;
    out
}

fn style_display_range(
    line: &Line<'static>,
    from: usize,
    to: Option<usize>,
    patch: Style,
) -> Line<'static> {
    let to = to.unwrap_or(usize::MAX);
    if from >= to {
        return line.clone();
    }
    let mut spans = Vec::new();
    let mut cell = 0usize;
    let mut current = String::new();
    let mut current_style: Option<Style> = None;

    let flush = |spans: &mut Vec<Span<'static>>, current: &mut String, style: Option<Style>| {
        if let Some(style) = style
            && !current.is_empty()
        {
            spans.push(Span::styled(std::mem::take(current), style));
        }
    };

    for span in &line.spans {
        for ch in span.content.chars() {
            let width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
            let start = cell;
            let end = cell + width;
            let selected = start < to && end > from;
            let style = if selected {
                span.style.patch(patch)
            } else {
                span.style
            };
            if current_style.is_some_and(|existing| existing != style) {
                flush(&mut spans, &mut current, current_style);
            }
            current_style = Some(style);
            current.push(ch);
            cell = end;
        }
    }
    flush(&mut spans, &mut current, current_style);

    let mut out = Line::from(spans);
    out.style = line.style;
    out.alignment = line.alignment;
    out
}

fn draw_toc(frame: &mut Frame, app: &App, area: Rect) {
    if area.width < 4 || area.height < 2 {
        return;
    }
    let focused = app.focus == Focus::Toc;
    let visible = app.toc_visible();
    let selected_position = visible
        .iter()
        .position(|index| *index == app.toc_selected)
        .unwrap_or(0);
    let depth = match app.toc_max_level {
        0 => String::new(),
        level => format!(" · H{level}"),
    };
    let title = if app.toc_filter_prompt || !app.toc_filter.is_empty() {
        let filter = format!(
            "{}{}{}",
            app.toc_filter,
            if app.toc_filter_prompt { "▌" } else { "" },
            depth
        );
        format!(
            " Contents · /{} ",
            truncate(&filter, area.width.saturating_sub(14) as usize)
        )
    } else if visible.is_empty() {
        " Contents ".to_string()
    } else {
        format!(
            " Contents{depth} · {}/{} ",
            selected_position + 1,
            visible.len()
        )
    };
    let block = Block::bordered()
        .title(truncate(&title, area.width.saturating_sub(2) as usize))
        .border_style(Style::default().fg(if focused {
            app.theme.accent
        } else {
            app.theme.border
        }))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    if app.layout.outline.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "(no headings)",
                Style::default().fg(app.theme.faint),
            ))
            .style(Style::default().bg(app.theme.panel_bg)),
            inner,
        );
        return;
    }
    if visible.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "(no matches)",
                Style::default().fg(app.theme.faint),
            ))
            .style(Style::default().bg(app.theme.panel_bg)),
            inner,
        );
        return;
    }

    let inner_height = inner.height as usize;
    let offset = list_offset(selected_position, visible.len(), inner_height);
    let mut lines = Vec::with_capacity(inner_height);
    for (position, index) in visible.iter().enumerate().skip(offset).take(inner_height) {
        let entry = &app.layout.outline[*index];
        let indent = "  ".repeat(entry.level.saturating_sub(1) as usize);
        let selected = position == selected_position;
        let marker = if selected { "▸ " } else { "  " };
        let fold = if app.toc_has_children(*index) {
            if app.toc_collapsed.contains(index) {
                "▸ "
            } else {
                "▾ "
            }
        } else {
            "  "
        };
        let prefix_width = UnicodeWidthStr::width(marker)
            + UnicodeWidthStr::width(fold)
            + UnicodeWidthStr::width(indent.as_str());
        let budget = (inner.width as usize).saturating_sub(prefix_width);
        let title = truncate(&entry.title, budget);
        let mut text = format!("{marker}{fold}{indent}{title}");
        let style = if selected {
            let used = UnicodeWidthStr::width(text.as_str());
            if used < inner.width as usize {
                text.push_str(&" ".repeat(inner.width as usize - used));
            }
            Style::default()
                .fg(app.theme.status_bg)
                .bg(app.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            app.theme.heading(entry.level)
        };
        lines.push(Line::from(Span::styled(text, style)));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).style(Style::default().bg(app.theme.panel_bg)),
        inner,
    );
}

fn draw_explorer(frame: &mut Frame, app: &App, area: Rect) {
    if area.width < 4 || area.height < 2 {
        return;
    }
    let focused = app.focus == Focus::Explorer;
    let root = app.file_tree.root_name();
    let title_text = if app.tree_filter_prompt || !app.file_tree.filter.is_empty() {
        format!(
            "/{}{}",
            app.file_tree.filter,
            if app.tree_filter_prompt { "▌" } else { "" }
        )
    } else {
        root
    };
    let title = format!(
        " Files · {} ",
        truncate(&title_text, (area.width as usize).saturating_sub(12))
    );
    let block = Block::bordered()
        .title(title)
        .border_style(Style::default().fg(if focused {
            app.theme.accent
        } else {
            app.theme.border
        }))
        .style(Style::default().bg(app.theme.panel_bg).fg(app.theme.fg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    if app.file_tree.entries.is_empty() {
        let message = if app.file_tree.filter.is_empty() {
            "(no Markdown files)"
        } else {
            "(no matches)"
        };
        frame.render_widget(
            Paragraph::new(Span::styled(message, Style::default().fg(app.theme.faint)))
                .style(Style::default().bg(app.theme.panel_bg)),
            inner,
        );
        return;
    }

    let inner_height = inner.height as usize;
    let selected = app.file_tree.selected.min(app.file_tree.entries.len() - 1);
    let offset = list_offset(selected, app.file_tree.entries.len(), inner_height);
    let mut lines = Vec::with_capacity(inner_height);
    for (index, entry) in app
        .file_tree
        .entries
        .iter()
        .enumerate()
        .skip(offset)
        .take(inner_height)
    {
        let icon = if entry.parent_steps.is_some() {
            "↑ "
        } else if entry.is_dir {
            if entry.expanded { "▾ " } else { "▸ " }
        } else {
            "· "
        };
        let indent = "  ".repeat(entry.depth);
        let current = app.doc.path.as_deref() == Some(entry.path.as_path());
        let mut text = format!("{indent}{icon}{}", entry.name);
        if current {
            text.push_str(" *");
        }
        let text = truncate(&text, inner.width as usize);
        let mut text = text;
        let style = if index == selected {
            let used = UnicodeWidthStr::width(text.as_str());
            if used < inner.width as usize {
                text.push_str(&" ".repeat(inner.width as usize - used));
            }
            Style::default()
                .fg(app.theme.status_bg)
                .bg(app.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else if entry.parent_steps.is_some() || current {
            Style::default()
                .fg(app.theme.accent_alt)
                .add_modifier(Modifier::BOLD)
        } else if entry.is_dir {
            Style::default().fg(app.theme.accent)
        } else {
            Style::default().fg(app.theme.fg)
        };
        lines.push(Line::from(Span::styled(text, style)));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).style(Style::default().bg(app.theme.panel_bg)),
        inner,
    );
}

fn highlight_line(
    line: &Line<'static>,
    ranges: &[(usize, usize, bool)],
    theme: &Theme,
) -> Line<'static> {
    let mut spans = Vec::new();
    let mut offset = 0usize;
    for span in &line.spans {
        let content = span.content.as_ref();
        let span_end = offset + content.len();
        let mut cuts = vec![0, content.len()];
        for (start, end, _) in ranges {
            if *start < span_end && *end > offset {
                cuts.push(start.saturating_sub(offset).min(content.len()));
                cuts.push(end.saturating_sub(offset).min(content.len()));
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            if start == end {
                continue;
            }
            let absolute = offset + start;
            let current = ranges
                .iter()
                .find(|(range_start, range_end, _)| {
                    absolute >= *range_start && absolute < *range_end
                })
                .map(|(_, _, current)| *current);
            let mut style = span.style;
            if let Some(current) = current {
                style = style.patch(theme.search_style(current));
            }
            spans.push(Span::styled(content[start..end].to_string(), style));
        }
        offset = span_end;
    }
    let mut out = Line::from(spans);
    out.style = line.style;
    out
}

fn truncate(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if UnicodeWidthStr::width(text) <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let budget = width - 1;
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > budget {
            break;
        }
        out.push(ch);
        used += ch_width;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    #[test]
    fn selection_highlight_uses_display_columns() {
        let theme = Theme::dark();
        let line = Line::from(vec![
            Span::styled("ab", Style::default().fg(Color::Red)),
            Span::raw("cd"),
        ]);
        let out = style_display_range(&line, 1, Some(3), theme.selection_style());
        assert_eq!(out.to_string(), "abcd");
        let highlighted: String = out
            .spans
            .iter()
            .filter(|span| span.style.bg == Some(theme.selection_bg))
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(highlighted, "bc");
    }

    #[test]
    fn slices_lines_for_table_scrolling() {
        let line = Line::from(vec![
            Span::styled("ab", Style::default().fg(Color::Red)),
            Span::raw("cd"),
        ]);
        let out = slice_line_columns(&line, 1, 2);
        assert_eq!(out.to_string(), "bc");
    }

    #[test]
    fn search_highlight_splits_spans() {
        let theme = Theme::dark();
        let line = Line::from(vec![
            Span::styled("ab", Style::default().fg(Color::Red)),
            Span::raw("cd"),
        ]);
        let out = highlight_line(&line, &[(1, 3, true)], &theme);
        assert_eq!(out.to_string(), "abcd");
        let highlighted: String = out
            .spans
            .iter()
            .filter(|span| span.style.bg == Some(theme.search_current_bg))
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(highlighted, "bc");
    }
}

#[cfg(test)]
mod chrome_tests {
    use super::*;

    #[test]
    fn hides_sidebars_to_use_a_wider_content_column() {
        let wide = content_width_for(200, false, false, WidthOverrides::default());
        assert_eq!(wide, WIDE_CONTENT_WIDTH);
        assert_eq!(
            max_content_width_for(200, false, false, WidthOverrides::default()),
            196
        );
        let with_toc = content_width_for(200, false, true, WidthOverrides::default());
        assert!(with_toc <= metrics().max_content_width);
        assert!(wide > with_toc);
        assert_eq!(
            chrome(
                Rect::new(0, 0, 200, 30),
                false,
                false,
                WidthOverrides::default()
            )
            .content
            .width,
            wide
        );
    }

    #[test]
    fn chrome_honours_a_custom_content_width() {
        let body = body_area(Rect::new(0, 0, 200, 30));
        let chrome = chrome(
            body,
            false,
            false,
            WidthOverrides {
                content: Some(140),
                ..WidthOverrides::default()
            },
        );
        assert_eq!(chrome.content.width, 140);
        let (left, right) = content_separators(chrome.content, body).unwrap();
        assert_eq!(left, chrome.content.x - 1);
        assert_eq!(right, chrome.content.x + chrome.content.width);
    }

    #[test]
    fn chrome_honours_sidebar_width_overrides() {
        let body = body_area(Rect::new(0, 0, 120, 30));
        let widths = WidthOverrides {
            explorer: Some(40),
            toc: Some(35),
            ..WidthOverrides::default()
        };
        let chrome = chrome(body, true, true, widths);
        assert_eq!(chrome.explorer.unwrap().width, 40);
        assert_eq!(chrome.toc.unwrap().width, 35);
        assert!(chrome.content.width <= 120 - 40 - 35 - 2);
    }

    #[test]
    fn sidebar_width_range_reserves_the_content_area() {
        let (min, max) = sidebar_width_range(
            120,
            true,
            true,
            WidthOverrides::default(),
            SidebarSide::Explorer,
        );
        assert_eq!(min, metrics().min_sidebar_width);
        assert!(max > min);
        assert!(max <= 120 - metrics().min_content_width - 30 - 2);
    }

    #[test]
    fn body_area_leaves_status_and_hint_rows() {
        assert_eq!(body_area(Rect::new(0, 0, 80, 30)), Rect::new(0, 1, 80, 28));
        assert_eq!(body_area(Rect::new(0, 0, 80, 3)), Rect::new(0, 0, 80, 3));
    }

    #[test]
    fn panel_inner_skips_border() {
        assert_eq!(
            panel_inner(Rect::new(2, 3, 30, 20)),
            Rect::new(3, 4, 28, 18)
        );
        assert_eq!(panel_inner(Rect::new(0, 0, 2, 20)), Rect::default());
        assert_eq!(panel_inner(Rect::new(0, 0, 20, 2)), Rect::default());
    }

    #[test]
    fn list_offset_keeps_selection_visible() {
        assert_eq!(list_offset(0, 100, 10), 0);
        assert_eq!(list_offset(50, 100, 10), 45);
        assert_eq!(list_offset(99, 100, 10), 90);
        assert_eq!(list_offset(3, 5, 10), 0);
        assert_eq!(list_offset(3, 5, 0), 0);
    }

    #[test]
    fn tab_overflow_keeps_active_tab_and_reserves_indicator() {
        let area = Rect::new(0, 0, 40, 1);
        let tabs: Vec<PathBuf> = (0..8)
            .map(|index| PathBuf::from(format!("/tmp/very-long-tab-{index}.md")))
            .collect();
        let labels: Vec<String> = (0..8)
            .map(|index| format!("very-long-tab-{index}.md"))
            .collect();
        let rects = tab_rects(area, &tabs, &labels, Some(tabs[7].as_path()));
        assert!(!rects.is_empty());
        assert!(rects.len() < tabs.len());
        assert!(rects.iter().any(|(_, path, _)| path == &tabs[7]));
        let used: u16 = rects.iter().map(|(rect, _, _)| rect.width).sum();
        assert!(used <= area.width - TAB_OVERFLOW_WIDTH);
    }

    #[test]
    fn content_width_matches_chrome() {
        for width in [40, 60, 80, 100, 120, 200] {
            for (explorer, toc) in [(false, false), (true, false), (false, true), (true, true)] {
                let area = Rect::new(0, 0, width, 30);
                let chrome = chrome(area, explorer, toc, WidthOverrides::default());
                assert_eq!(
                    chrome.content.width,
                    content_width_for(width, explorer, toc, WidthOverrides::default()),
                    "width={width} explorer={explorer} toc={toc}"
                );
            }
        }
    }
}
