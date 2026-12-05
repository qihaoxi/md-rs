use std::path::{Path, PathBuf};

use pulldown_cmark::Alignment;

/// The kind of diagram fence we know how to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramKind {
    PlantUml,
    Mermaid,
}

impl DiagramKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::PlantUml => "plantuml",
            Self::Mermaid => "mermaid",
        }
    }

    /// Diagram source files referenced from Markdown, e.g.
    /// `![alt](diagram.puml)`.
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "puml" | "plantuml" | "pu" | "wsd" => Some(Self::PlantUml),
            "mmd" | "mermaid" => Some(Self::Mermaid),
            _ => None,
        }
    }

    pub fn from_info_string(info: &str) -> Option<Self> {
        let token = info
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('{')
            .trim_start_matches('.')
            .trim_end_matches('}');
        match token.to_ascii_lowercase().as_str() {
            "plantuml" | "puml" | "plantuml-ascii" | "plantuml-text" | "plantuml-txt"
            | "puml-ascii" | "puml-text" => Some(Self::PlantUml),
            "mermaid" => Some(Self::Mermaid),
            _ => None,
        }
    }

    /// ` ```plantuml ascii `, ` ```plantuml-text ` and similar info strings.
    pub fn ascii_requested(info: &str) -> bool {
        info.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .map(|token| {
                token
                    .trim()
                    .trim_start_matches('{')
                    .trim_start_matches('.')
                    .trim_end_matches('}')
                    .to_ascii_lowercase()
            })
            .any(|token| {
                matches!(
                    token.as_str(),
                    "ascii"
                        | "text"
                        | "txt"
                        | "utxt"
                        | "plantuml-ascii"
                        | "plantuml-text"
                        | "plantuml-txt"
                        | "puml-ascii"
                        | "puml-text"
                )
            })
    }

    pub fn detect(info: &str, source: &str) -> Option<Self> {
        Self::from_info_string(info).or_else(|| {
            if source.trim_start().starts_with("@startuml") {
                Some(Self::PlantUml)
            } else {
                None
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl QuoteKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Note => "NOTE",
            Self::Tip => "TIP",
            Self::Important => "IMPORTANT",
            Self::Warning => "WARNING",
            Self::Caution => "CAUTION",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Span {
    pub text: String,
    pub style: InlineStyle,
}

#[derive(Debug, Clone)]
pub struct ImageRef {
    /// Unique id, also used as the layout/image-slot key.
    pub id: usize,
    /// Destination exactly as written in the markdown source.
    pub destination: String,
    pub alt: String,
    pub title: String,
    /// Resolved local path, if the destination points at a local file.
    pub path: Option<PathBuf>,
    /// Reason the image cannot be loaded at parse time (missing file, URL, ...).
    pub error: Option<String>,
    /// Pixel dimensions, read from the file header when possible.
    pub dimensions: Option<(u32, u32)>,
}

#[derive(Debug, Clone)]
pub enum Inline {
    Span(Span),
    Image(ImageRef),
    /// Display math block, rendered on its own lines.
    Math {
        text: String,
    },
}

#[derive(Debug, Clone)]
pub struct Block {
    pub id: usize,
    pub kind: BlockKind,
}

#[derive(Debug, Clone)]
pub enum BlockKind {
    Heading {
        level: u8,
        content: Vec<Inline>,
        /// Explicit `{#id}` heading attribute, when present.
        id: Option<String>,
    },
    Paragraph {
        content: Vec<Inline>,
    },
    Code {
        lang: Option<String>,
        text: String,
        /// Set for whole-file source views (JSON/YAML/TOML/…), used as a bat-like
        /// header and to force a line-number gutter.
        source_file: Option<String>,
    },
    Diagram {
        kind: DiagramKind,
        source: String,
        /// Render this fence as terminal text instead of an image.
        ascii: bool,
        /// Alt text from `![alt](diagram.puml)`, used as the image caption.
        alt: String,
    },
    Quote {
        kind: Option<QuoteKind>,
        blocks: Vec<Block>,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<Vec<Block>>,
    },
    Table {
        alignments: Vec<Alignment>,
        headers: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
    Html {
        text: String,
    },
    Footnote {
        label: String,
        blocks: Vec<Block>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceStyle {
    /// Header plus line numbers (bat's default).
    #[default]
    Full,
    /// Header only.
    Header,
    /// Line numbers only.
    Numbers,
    /// Neither header nor line numbers.
    Plain,
}

impl SourceStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "full" | "auto" => Some(Self::Full),
            "header" | "header-only" => Some(Self::Header),
            "numbers" | "number" => Some(Self::Numbers),
            "plain" | "none" => Some(Self::Plain),
            _ => None,
        }
    }

    pub fn header(self) -> bool {
        matches!(self, Self::Full | Self::Header)
    }

    pub fn numbers(self) -> bool {
        matches!(self, Self::Full | Self::Numbers)
    }
}

pub struct Document {
    pub path: Option<PathBuf>,
    pub title: String,
    pub blocks: Vec<Block>,
    /// Presentation of whole-file source views (bat-style).
    pub source_style: SourceStyle,
    /// Line numbers changed relative to git HEAD (bat-style gutter markers).
    pub source_changes: Vec<usize>,
}

impl Document {
    pub fn first_heading_title(blocks: &[Block]) -> Option<String> {
        for block in blocks {
            match &block.kind {
                BlockKind::Heading { level, content, .. } if *level == 1 => {
                    let title = plain_text(content);
                    if !title.is_empty() {
                        return Some(title);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Walk every nested block and call `f`. Useful for media discovery.
    pub fn walk<'a>(blocks: &'a [Block], f: &mut dyn FnMut(&'a Block)) {
        for block in blocks {
            f(block);
            match &block.kind {
                BlockKind::Quote { blocks, .. } | BlockKind::Footnote { blocks, .. } => {
                    Self::walk(blocks, f);
                }
                BlockKind::List { items, .. } => {
                    for item in items {
                        Self::walk(item, f);
                    }
                }
                _ => {}
            }
        }
    }

    pub fn images(&self) -> Vec<&ImageRef> {
        let mut out = Vec::new();
        Self::walk(&self.blocks, &mut |block| match &block.kind {
            BlockKind::Paragraph { content } | BlockKind::Heading { content, .. } => {
                for inline in content {
                    if let Inline::Image(image) = inline {
                        out.push(image);
                    }
                }
            }
            BlockKind::Table { headers, rows, .. } => {
                for cell in headers {
                    collect_cell_images(cell, &mut out);
                }
                for row in rows {
                    for cell in row {
                        collect_cell_images(cell, &mut out);
                    }
                }
            }
            _ => {}
        });
        out
    }

    pub fn diagrams(&self) -> Vec<(usize, DiagramKind, String, bool, String)> {
        let mut out = Vec::new();
        Self::walk(&self.blocks, &mut |block| {
            if let BlockKind::Diagram {
                kind,
                source,
                ascii,
                alt,
            } = &block.kind
            {
                out.push((block.id, *kind, source.clone(), *ascii, alt.clone()));
            }
        });
        out
    }
}

fn collect_cell_images<'a>(cell: &'a [Inline], out: &mut Vec<&'a ImageRef>) {
    for inline in cell {
        if let Inline::Image(image) = inline {
            out.push(image);
        }
    }
}

pub fn plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Span(span) => out.push_str(&span.text),
            Inline::Image(image) => {
                if !image.alt.is_empty() {
                    out.push_str(&image.alt);
                } else {
                    out.push_str("[image]");
                }
            }
            Inline::Math { text } => out.push_str(&crate::math::format_math(text)),
        }
    }
    out
}

/// Strip HTML tags while keeping the human-readable text.
pub fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            '&' if !in_tag => {
                let mut entity = String::new();
                while let Some(&next) = chars.peek() {
                    if next == ';' {
                        chars.next();
                        break;
                    }
                    if entity.len() > 8 || !next.is_ascii_alphanumeric() && next != '#' {
                        break;
                    }
                    entity.push(next);
                    chars.next();
                }
                let decoded = match entity.as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ => None,
                };
                if let Some(c) = decoded {
                    out.push(c);
                } else {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}
