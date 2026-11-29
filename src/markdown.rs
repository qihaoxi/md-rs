use std::borrow::Cow;
use std::path::{Path, PathBuf};

use pulldown_cmark::{
    BlockQuoteKind as MdQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};

use crate::doc::{
    Block, BlockKind, DiagramKind, Document, ImageRef, Inline, InlineStyle, QuoteKind, Span,
    strip_html,
};

/// Wrap structured text files in a fenced code block so they are rendered with
/// syntax highlighting, a language label and optional line numbers.
pub fn prepare_source<'a>(raw: &'a str, path: &Path) -> Cow<'a, str> {
    let Some(language) = language_for(path) else {
        return Cow::Borrowed(raw);
    };
    let fence = fence_length(raw);
    let mut out = String::with_capacity(raw.len() + fence * 2 + language.len() + 8);
    for _ in 0..fence {
        out.push('`');
    }
    out.push_str(language);
    out.push('\n');
    out.push_str(raw);
    if !raw.ends_with('\n') {
        out.push('\n');
    }
    for _ in 0..fence {
        out.push('`');
    }
    out.push('\n');
    Cow::Owned(out)
}

/// Mark a document that was produced by [`prepare_source`] so the renderer uses
/// a bat-style header (`filename · language`) and always shows line numbers.
pub fn mark_source_document(document: &mut Document, path: &Path) {
    let Some(language) = language_for(path) else {
        return;
    };
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| document.title.clone());
    document.title = filename.clone();
    for block in &mut document.blocks {
        if let BlockKind::Code {
            lang, source_file, ..
        } = &mut block.kind
        {
            *source_file = Some(match lang.as_deref() {
                Some(lang) => format!("{filename}  ·  {lang}"),
                None => language.to_string(),
            });
        }
    }
}

pub fn language_for(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "json" | "jsonc" => Some("json"),
        "yaml" | "yml" => Some("yaml"),
        "toml" => Some("toml"),
        "ini" | "cfg" | "conf" => Some("ini"),
        "xml" => Some("xml"),
        "csv" => Some("csv"),
        "log" => Some("log"),
        _ => None,
    }
}

fn fence_length(raw: &str) -> usize {
    let mut longest = 0;
    let mut current = 0;
    for character in raw.chars() {
        if character == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    if longest < 3 { 3 } else { longest + 1 }
}

pub fn parse_document(
    text: &str,
    path: Option<PathBuf>,
    base_dir: PathBuf,
    fallback_title: String,
) -> Document {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_GFM);
    options.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    options.insert(Options::ENABLE_SMART_PUNCTUATION);
    options.insert(Options::ENABLE_MATH);
    options.insert(Options::ENABLE_DEFINITION_LIST);
    options.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    options.insert(Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS);

    let events: Vec<Event<'static>> = Parser::new_ext(text, options)
        .map(|event| event.into_static())
        .collect();

    let mut builder = Builder {
        events: events.into_iter().peekable(),
        base_dir,
        next_id: 0,
    };
    let blocks = builder.parse_blocks(None);
    let title = Document::first_heading_title(&blocks).unwrap_or(fallback_title);

    Document {
        path,
        title,
        blocks,
        source_style: Default::default(),
        source_changes: Vec::new(),
    }
}

struct Builder {
    events: std::iter::Peekable<std::vec::IntoIter<Event<'static>>>,
    base_dir: PathBuf,
    next_id: usize,
}

impl Builder {
    fn next_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn block(&mut self, kind: BlockKind) -> Block {
        Block {
            id: self.next_id(),
            kind,
        }
    }

    fn parse_blocks(&mut self, stop: Option<TagEnd>) -> Vec<Block> {
        let mut blocks = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(tag) => {
                    if is_block_tag(&tag) {
                        self.start_block(tag, &mut blocks);
                    } else {
                        // Tight list items may emit inline events without a Paragraph wrapper.
                        let content = self.collect_tight_inlines(Event::Start(tag));
                        if !content.is_empty() {
                            let block = self.block(BlockKind::Paragraph { content });
                            blocks.push(block);
                        }
                    }
                }
                Event::End(end) => {
                    if stop == Some(end) {
                        break;
                    }
                }
                Event::Rule => {
                    let block = self.block(BlockKind::Rule);
                    blocks.push(block);
                }
                other => {
                    if !is_block_boundary(&other) {
                        let content = self.collect_tight_inlines(other);
                        if !content.is_empty() {
                            let block = self.block(BlockKind::Paragraph { content });
                            blocks.push(block);
                        }
                    }
                }
            }
        }
        blocks
    }

    fn start_block(&mut self, tag: Tag<'static>, blocks: &mut Vec<Block>) {
        match tag {
            Tag::Paragraph => {
                let content = self.collect_inlines(TagEnd::Paragraph);
                let block = self.block(BlockKind::Paragraph { content });
                blocks.push(block);
            }
            Tag::Heading { level, id, .. } => {
                let content = self.collect_inlines(TagEnd::Heading(level));
                let block = self.block(BlockKind::Heading {
                    level: heading_level(level),
                    content,
                    id: id.map(|id| id.to_string()),
                });
                blocks.push(block);
            }
            Tag::CodeBlock(kind) => {
                let info = match &kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let text = self.collect_code_block();
                let trimmed = text.trim_end_matches(['\n', '\r']).to_string();
                if let Some(diagram) = DiagramKind::detect(&info, &trimmed) {
                    let block = self.block(BlockKind::Diagram {
                        kind: diagram,
                        ascii: DiagramKind::ascii_requested(&info),
                        source: trimmed,
                    });
                    blocks.push(block);
                } else {
                    let lang = {
                        let token = info
                            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_start_matches('{')
                            .trim_start_matches('.')
                            .trim_end_matches('}');
                        if token.is_empty() {
                            None
                        } else {
                            Some(token.to_ascii_lowercase())
                        }
                    };
                    let block = self.block(BlockKind::Code {
                        lang,
                        text: trimmed,
                        source_file: None,
                    });
                    blocks.push(block);
                }
            }
            Tag::BlockQuote(kind) => {
                let quote_kind = kind.map(|k| match k {
                    MdQuoteKind::Note => QuoteKind::Note,
                    MdQuoteKind::Tip => QuoteKind::Tip,
                    MdQuoteKind::Important => QuoteKind::Important,
                    MdQuoteKind::Warning => QuoteKind::Warning,
                    MdQuoteKind::Caution => QuoteKind::Caution,
                });
                let inner = self.parse_blocks(Some(TagEnd::BlockQuote(kind)));
                let block = self.block(BlockKind::Quote {
                    kind: quote_kind,
                    blocks: inner,
                });
                blocks.push(block);
            }
            Tag::List(start) => {
                let items = self.parse_list();
                let block = self.block(BlockKind::List {
                    ordered: start.is_some(),
                    start: start.unwrap_or(1),
                    items,
                });
                blocks.push(block);
            }
            Tag::Table(alignments) => {
                let (headers, rows) = self.parse_table();
                let block = self.block(BlockKind::Table {
                    alignments,
                    headers,
                    rows,
                });
                blocks.push(block);
            }
            Tag::HtmlBlock => {
                let mut text = String::new();
                for event in self.events.by_ref() {
                    match event {
                        Event::Html(html) | Event::InlineHtml(html) => text.push_str(&html),
                        Event::Text(t) => text.push_str(&t),
                        Event::End(TagEnd::HtmlBlock) => break,
                        _ => {}
                    }
                }
                let text = strip_html(&text);
                if !text.trim().is_empty() {
                    let block = self.block(BlockKind::Html {
                        text: text.trim().to_string(),
                    });
                    blocks.push(block);
                }
            }
            Tag::FootnoteDefinition(label) => {
                let inner = self.parse_blocks(Some(TagEnd::FootnoteDefinition));
                let block = self.block(BlockKind::Footnote {
                    label: label.to_string(),
                    blocks: inner,
                });
                blocks.push(block);
            }
            Tag::DefinitionList => {
                let inner = self.parse_blocks(Some(TagEnd::DefinitionList));
                blocks.extend(inner);
            }
            Tag::DefinitionListTitle => {
                let content = self.collect_inlines(TagEnd::DefinitionListTitle);
                let block = self.block(BlockKind::Heading {
                    level: 4,
                    content,
                    id: None,
                });
                blocks.push(block);
            }
            Tag::DefinitionListDefinition => {
                let inner = self.parse_blocks(Some(TagEnd::DefinitionListDefinition));
                let block = self.block(BlockKind::Quote {
                    kind: None,
                    blocks: inner,
                });
                blocks.push(block);
            }
            Tag::Item => {
                let inner = self.parse_blocks(Some(TagEnd::Item));
                blocks.extend(inner);
            }
            Tag::MetadataBlock(kind) => self.skip_until(TagEnd::MetadataBlock(kind)),
            Tag::TableHead => {
                // A stray table head outside a table: keep the contents as a paragraph.
                let content = self.collect_inlines(TagEnd::TableHead);
                let block = self.block(BlockKind::Paragraph { content });
                blocks.push(block);
            }
            Tag::TableRow => self.skip_until(TagEnd::TableRow),
            Tag::TableCell => self.skip_until(TagEnd::TableCell),
            _ => {
                // Inline tags at block level (should not normally happen): skip their content.
                self.skip_until(tag.to_end());
            }
        }
    }

    fn parse_list(&mut self) -> Vec<Vec<Block>> {
        let mut items = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(Tag::Item) => {
                    let item = self.parse_blocks(Some(TagEnd::Item));
                    items.push(item);
                }
                Event::End(TagEnd::List(_)) => break,
                _ => {}
            }
        }
        items
    }

    fn parse_table(&mut self) -> (Vec<Vec<Inline>>, Vec<Vec<Vec<Inline>>>) {
        let mut headers = Vec::new();
        let mut rows = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(Tag::TableHead) => {
                    headers = self.collect_table_row(TagEnd::TableHead);
                }
                Event::Start(Tag::TableRow) => {
                    rows.push(self.collect_table_row(TagEnd::TableRow));
                }
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        (headers, rows)
    }

    fn collect_table_row(&mut self, end: TagEnd) -> Vec<Vec<Inline>> {
        let mut cells = Vec::new();
        while let Some(event) = self.events.next() {
            match event {
                Event::Start(Tag::TableCell) => {
                    cells.push(self.collect_inlines(TagEnd::TableCell));
                }
                Event::End(e) if e == end => break,
                _ => {}
            }
        }
        cells
    }

    fn collect_code_block(&mut self) -> String {
        let mut text = String::new();
        for event in self.events.by_ref() {
            match event {
                Event::Text(t) | Event::Code(t) => text.push_str(&t),
                Event::Html(t) | Event::InlineHtml(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock) => break,
                _ => {}
            }
        }
        text
    }

    fn skip_until(&mut self, end: TagEnd) {
        let mut depth = 0usize;
        for event in self.events.by_ref() {
            match event {
                Event::Start(tag) if tag.to_end() == end => depth += 1,
                Event::End(e) if e == end && depth == 0 => break,
                Event::End(e) if e == end => depth -= 1,
                _ => {}
            }
        }
    }

    #[allow(clippy::while_let_on_iterator)]
    fn collect_inlines(&mut self, end: TagEnd) -> Vec<Inline> {
        let mut items = Vec::new();
        let mut state = InlineState::default();
        while let Some(event) = self.events.next() {
            if matches!(&event, Event::End(e) if *e == end) {
                break;
            }
            self.process_inline_event(event, &mut items, &mut state);
        }
        items
    }

    /// Collect inline events that appear without a surrounding Paragraph, which can
    /// happen for tight list items.
    fn collect_tight_inlines(&mut self, first: Event<'static>) -> Vec<Inline> {
        let mut items = Vec::new();
        let mut state = InlineState::default();
        self.process_inline_event(first, &mut items, &mut state);
        while let Some(event) = self.events.peek() {
            if is_block_boundary(event) {
                break;
            }
            let event = self.events.next().expect("peeked event");
            self.process_inline_event(event, &mut items, &mut state);
        }
        items
    }

    fn process_inline_event(
        &mut self,
        event: Event<'static>,
        items: &mut Vec<Inline>,
        state: &mut InlineState,
    ) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Strong => state.bold += 1,
                Tag::Emphasis => state.italic += 1,
                Tag::Strikethrough => state.strike += 1,
                Tag::Link { dest_url, .. } => state.link = Some(dest_url.to_string()),
                Tag::Image {
                    dest_url, title, ..
                } => {
                    let alt = self.collect_alt_text();
                    let image = self.make_image(dest_url.as_ref(), title.as_ref(), &alt);
                    items.push(Inline::Image(image));
                }
                _ => {}
            },
            Event::End(end) => match end {
                TagEnd::Strong => state.bold = state.bold.saturating_sub(1),
                TagEnd::Emphasis => state.italic = state.italic.saturating_sub(1),
                TagEnd::Strikethrough => state.strike = state.strike.saturating_sub(1),
                TagEnd::Link => state.link = None,
                _ => {}
            },
            Event::Text(text) => {
                push_span(items, &text, state.style(false));
            }
            Event::Code(code) => {
                push_span(items, &code, state.style(true));
            }
            Event::InlineMath(math) => {
                push_span(items, &crate::math::format_math(&math), state.style_math());
            }
            Event::DisplayMath(math) => {
                items.push(Inline::Math {
                    text: math.to_string(),
                });
            }
            Event::SoftBreak => push_span(items, " ", state.style(false)),
            Event::HardBreak => push_span(items, "\n", state.style(false)),
            Event::TaskListMarker(checked) => {
                let marker = if checked { "☑ " } else { "☐ " };
                push_span(
                    items,
                    marker,
                    InlineStyle {
                        bold: true,
                        ..InlineStyle::default()
                    },
                );
            }
            Event::FootnoteReference(label) => {
                push_span(
                    items,
                    &format!("[^{label}]"),
                    InlineStyle {
                        bold: true,
                        ..InlineStyle::default()
                    },
                );
            }
            Event::InlineHtml(html) | Event::Html(html) => {
                let text = strip_html(&html);
                if !text.is_empty() {
                    push_span(items, &text, state.style(false));
                }
            }
            _ => {}
        }
    }

    fn collect_alt_text(&mut self) -> String {
        let mut out = String::new();
        for event in self.events.by_ref() {
            match event {
                Event::End(TagEnd::Image) => break,
                Event::Text(t) | Event::Code(t) => out.push_str(&t),
                Event::SoftBreak | Event::HardBreak => out.push(' '),
                _ => {}
            }
        }
        out
    }

    fn make_image(&mut self, destination: &str, title: &str, alt: &str) -> ImageRef {
        let id = self.next_id();
        let mut image = ImageRef {
            id,
            destination: destination.to_string(),
            alt: alt.trim().to_string(),
            title: title.to_string(),
            path: None,
            error: None,
            dimensions: None,
        };

        if destination.starts_with("http://")
            || destination.starts_with("https://")
            || destination.starts_with("//")
        {
            image.error = Some("remote image".to_string());
            return image;
        }
        if destination.starts_with("data:") {
            image.error = Some("data: images are not supported yet".to_string());
            return image;
        }

        let raw = destination.strip_prefix("file://").unwrap_or(destination);
        let decoded = percent_decode(raw);
        let path = PathBuf::from(&decoded);
        let path = if path.is_absolute() {
            path
        } else {
            self.base_dir.join(path)
        };

        if !path.is_file() {
            image.error = Some(format!("image not found: {}", path.display()));
            image.path = Some(path);
            return image;
        }

        match crate::images::dimensions(&path) {
            Ok(dimensions) => image.dimensions = Some(dimensions),
            Err(err) => {
                image.error = Some(format!("cannot read image {}: {err}", path.display()));
            }
        }
        image.path = Some(path);
        image
    }
}

#[derive(Default)]
struct InlineState {
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<String>,
}

impl InlineState {
    fn style(&self, code: bool) -> InlineStyle {
        InlineStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            link: self.link.clone(),
            code,
        }
    }

    fn style_math(&self) -> InlineStyle {
        InlineStyle {
            italic: true,
            code: true,
            ..self.style(false)
        }
    }
}

fn is_block_tag(tag: &Tag<'static>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::CodeBlock(_)
            | Tag::BlockQuote(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::MetadataBlock(_)
    )
}

fn is_block_boundary(event: &Event<'static>) -> bool {
    match event {
        Event::Start(tag) => is_block_tag(tag),
        Event::End(end) => matches!(
            end,
            TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::List(_)
                | TagEnd::Item
                | TagEnd::FootnoteDefinition
                | TagEnd::DefinitionList
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::TableCell
                | TagEnd::MetadataBlock(_)
        ),
        Event::Rule => true,
        _ => false,
    }
}

fn push_span(items: &mut Vec<Inline>, text: &str, style: InlineStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Span(last)) = items.last_mut()
        && last.style == style
    {
        last.text.push_str(text);
        return;
    }
    items.push(Inline::Span(Span {
        text: text.to_string(),
        style,
    }));
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = hex_value(bytes[i + 1]);
            let lo = hex_value(bytes[i + 2]);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::plain_text;

    fn parse(text: &str) -> Document {
        parse_document(text, None, std::env::temp_dir(), "untitled".to_string())
    }

    #[test]
    fn parses_headings_and_inline_styles() {
        let doc = parse("# Hello *world*\n\nA **bold** and `code` [link](https://example.com).\n");
        assert_eq!(doc.title, "Hello world");
        let BlockKind::Heading { level, content, .. } = &doc.blocks[0].kind else {
            panic!("expected heading");
        };
        assert_eq!(*level, 1);
        let text = plain_text(content);
        assert_eq!(text, "Hello world");
    }

    #[test]
    fn parses_lists_and_nested_blocks() {
        let doc = parse("1. one\n2. two\n   - nested\n");
        let BlockKind::List { ordered, items, .. } = &doc.blocks[0].kind else {
            panic!("expected list");
        };
        assert!(*ordered);
        assert_eq!(items.len(), 2);
        assert!(
            items[1]
                .iter()
                .any(|b| matches!(b.kind, BlockKind::List { .. }))
        );
    }

    #[test]
    fn parses_table() {
        let doc = parse("| a | b |\n|---|---:|\n| 1 | 2 |\n");
        let BlockKind::Table { headers, rows, .. } = &doc.blocks[0].kind else {
            panic!("expected table");
        };
        assert_eq!(headers.len(), 2);
        assert_eq!(rows.len(), 1);
        assert_eq!(plain_text(&rows[0][1]), "2");
    }

    #[test]
    fn detects_diagrams() {
        let doc = parse("```plantuml\n@startuml\nA -> B\n@enduml\n```\n");
        assert!(matches!(
            doc.blocks[0].kind,
            BlockKind::Diagram {
                kind: DiagramKind::PlantUml,
                ..
            }
        ));

        let doc = parse("```mermaid\ngraph TD; A-->B;\n```\n");
        assert!(matches!(
            doc.blocks[0].kind,
            BlockKind::Diagram {
                kind: DiagramKind::Mermaid,
                ..
            }
        ));
    }

    #[test]
    fn wraps_structured_files_in_a_code_fence() {
        let source = prepare_source("{\"a\": 1}", Path::new("cfg.json"));
        assert!(source.starts_with("```json\n"));
        assert!(source.contains("{\"a\": 1}\n```\n"));
        let source = prepare_source("key: value\n", Path::new("config.YAML"));
        assert!(source.starts_with("```yaml\n"));
        let source = prepare_source("[a]\nb = 1\n", Path::new("config.toml"));
        assert!(source.starts_with("```toml\n"));
        matches!(
            prepare_source("# md\n", Path::new("a.md")),
            Cow::Borrowed(_)
        );
    }

    #[test]
    fn marks_source_documents_for_bat_style_rendering() {
        let raw = prepare_source("{\"a\": 1}\n", Path::new("data.json"));
        let mut doc = parse_document(&raw, None, PathBuf::from("/tmp"), String::new());
        mark_source_document(&mut doc, Path::new("data.json"));
        assert_eq!(doc.title, "data.json");
        assert!(matches!(
            &doc.blocks[0].kind,
            BlockKind::Code { source_file: Some(label), .. }
                if label == "data.json  ·  json"
        ));
    }

    #[test]
    fn uses_a_longer_fence_when_source_contains_backticks() {
        let source = prepare_source("```\ncode\n```\n", Path::new("a.json"));
        assert!(source.starts_with("````json\n"));
        assert!(source.ends_with("````\n"));
    }

    #[test]
    fn skips_yaml_front_matter() {
        let doc = parse("---\ntitle: hidden\n---\n\n# Visible\n");
        assert_eq!(doc.title, "Visible");
        assert_eq!(doc.blocks.len(), 1);
    }

    #[test]
    fn tight_list_items_keep_inline_code() {
        let doc = parse("- item `code`\n");
        let BlockKind::List { items, .. } = &doc.blocks[0].kind else {
            panic!("expected list");
        };
        let BlockKind::Paragraph { content } = &items[0][0].kind else {
            panic!("expected paragraph");
        };
        assert_eq!(plain_text(content), "item code");
    }

    #[test]
    fn detects_ascii_diagram_fences() {
        let doc = parse("```plantuml ascii\nA -> B\n```\n");
        let BlockKind::Diagram { ascii, .. } = &doc.blocks[0].kind else {
            panic!("expected diagram");
        };
        assert!(*ascii);

        let doc = parse("```plantuml-text\nA -> B\n```\n");
        let BlockKind::Diagram { ascii, .. } = &doc.blocks[0].kind else {
            panic!("expected diagram");
        };
        assert!(*ascii);

        let doc = parse("```plantuml\nA -> B\n```\n");
        let BlockKind::Diagram { ascii, .. } = &doc.blocks[0].kind else {
            panic!("expected diagram");
        };
        assert!(!*ascii);
    }

    #[test]
    fn plantuml_components_demo_parses() {
        let text = include_str!("../examples/plantuml-components.md");
        let doc = parse_document(text, None, std::env::temp_dir(), "demo".to_string());
        let diagrams = doc.diagrams();
        assert!(diagrams.len() >= 16, "diagrams={}", diagrams.len());
        assert!(diagrams.iter().any(|(_, _, _, ascii)| *ascii));
        assert!(
            diagrams
                .iter()
                .any(|(_, _, source, _)| source.contains("@startjson"))
        );
        assert!(
            diagrams
                .iter()
                .any(|(_, kind, _, _)| *kind == DiagramKind::PlantUml)
        );
    }

    #[test]
    fn resolves_missing_images_without_failing() {
        let doc = parse("![alt](does-not-exist.png)\n");
        let BlockKind::Paragraph { content } = &doc.blocks[0].kind else {
            panic!("expected paragraph");
        };
        let Inline::Image(image) = &content[0] else {
            panic!("expected image");
        };
        assert!(image.error.is_some());
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b.png"), "a b.png");
        assert_eq!(percent_decode("100%.png"), "100%.png");
    }
}
