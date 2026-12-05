# md-rs — terminal Markdown reader {#top}

A TUI/CLI Markdown reader written in Rust. It renders Markdown with typography
and syntax highlighting, shows inline images on terminals that support it, and
renders **PlantUML** and **Mermaid** fences in place.

> Quote blocks get a colored gutter, links are underlined, and inline `code`
> gets a subtle background.

## Features

- Headings, emphasis, lists, task lists, quotes, tables, rules, footnotes
- Syntax highlighted fenced code
- Left Markdown file tree and right outline, independently toggleable
- Inline local images (PNG/SVG/JPEG/GIF/WebP/BMP; kitty, iTerm2, sixel, and halfblocks)
- PlantUML and Mermaid rendered as terminal text diagrams by default, cached on disk
- Press `a` (or pass `--image-diagrams`) to switch diagrams to images; failed text falls back
- File/directory/stdin/URL input, fuzzy quick open, and recent files
- Clickable links, link list, and back/forward history
- Scroll, page, jump between headings, search, reload, mouse wheel, clickable sidebars
- Code wraps by default (`w` toggles truncation); `y` copies the selection or code block in view
- Keyboard selection with `Shift` + arrows; double-click selects a word, triple-click a line
- `Shift+click` extends a selection; drag to select and release to copy
- `Alt-Y` copies the current section, `Ctrl-Alt-Y` the whole document
- Command palette (`:`) and searchable help (`F1` / `?`) list commands with live keybindings
- Drag tabs to reorder; overflow shows `+N`; `W` closes others, `Ctrl-Alt-W` closes all
- Bookmarks are searchable (`/` in the list) and document bookmarks can be renamed (`r`)
- Each tab remembers its search and text selection, including across restarts
- Persistent bottom shortcut hints, terminal title and `Ctrl-Z` suspend/resume
- `NO_COLOR` and `theme = "auto"`; bracketed paste works in search and pickers
- Math (`$x^2$`, `$$\sum$$`), wide-table horizontal scroll, code label/line numbers
- Remote images and animated GIFs; `=` / `-` zoom, `Alt-H` / `Alt-L` pan
- Mermaid ASCII fallback for flowchart/graph diagrams
- mdBook: `book.toml`/`SUMMARY.md` detection, chapter order, `{`/`}` chapter nav, includes
- One-shot ANSI output via `md-rs --print`

## Links

- [Back to top](#top)
- [Open the README](../README.md)
- [External link](https://example.com)

Press `L` to list links; `Alt-←` / `Alt-→` walks the opening history.

## Keys

| Key | Action |
| --- | --- |
| `j` / `k` | scroll one line |
| `d` / `u` | half page |
| `Space` / `b` | page down / up |
| `g` / `G` | top / bottom |
| `[` / `]` | previous / next heading |
| `/` | search |
| `F2` / `F3` / `F4` | case / whole word / regex |
| `F5` | workspace search |
| `Ctrl-F` | search results |
| `n` / `N` | next / previous match |
| `e` | file tree |
| `o` | table of contents |
| `a` | PlantUML image / text diagram |
| `Ctrl-P` | fuzzy quick open |
| `Ctrl-R` | recent files |
| `Ctrl-←` / `Ctrl-→` | previous / next tab |
| `Ctrl-T` / `Ctrl-W` | tabs / close tab |
| click tab bar | switch tab |
| click tab × | close that tab |
| `m` / `B` | document bookmark / list |
| `M` / `Ctrl-B` | file bookmark / list |
| `L` | list links (`y` copies URL) |
| `Alt-←` / `Alt-→` or `Ctrl-O` / `Ctrl-N` | back / forward |
| `Tab` | switch panel |
| `w` | wrap / truncate code |
| `←` / `→` | scroll wide table / code |
| `=` / `-` | zoom image |
| `Alt-H` / `Alt-L` | pan image |
| `Shift` + arrows / Home / End / PgUp / PgDn | extend selection |
| `y` / `Ctrl-Y` | copy selection (or code block when none) |
| `Alt-Y` / `Ctrl-Alt-Y` | copy current section / whole document |
| `←` / `→` | scroll code when wrap is off |
| `Y` | copy hovered link URL |
| `Backspace` | parent directory in file tree |
| mouse drag | select text; release to copy |
| double / triple click | select word / line |
| `Shift+click` | extend selection |
| click link | open link |
| hover link | show target in status bar; `Y` copies URL |
| click sidebars | open files / jump headings |
| `Ctrl-Z` | suspend; resume with `fg` |
| `r` | reload the file |
| `:` | command palette (type to filter, Enter runs) |
| `F1` / `?` / `h` | searchable help (type to filter) |
| palette `↑` / `↓`, `Enter`, `Esc` | select, run, close |
| `q` | quit |

## Lists

1. Parse CommonMark + GFM with `pulldown-cmark`
2. Lay out blocks for the current terminal width
3. Render images asynchronously and cache diagrams
   - PlantUML via `plantuml -tpng -pipe`
   - Mermaid via `mmdc`
4. Draw with `ratatui`

- [x] text rendering
- [x] inline images
- [x] diagrams
- [ ] remote images

## Code

```rust
fn main() {
    let greeting = "hello, terminal";
    println!("{greeting}");
}
```

## Image

![A generated test pattern](assets/sample.png)

![An SVG card: gradients, shapes and text](assets/sample.svg)

## PlantUML

A standalone image link to a diagram source file renders like a fence, with the
alt text used as the caption:

![A diagram loaded from sample.puml](assets/sample.puml)

```plantuml
@startuml
skinparam backgroundColor #1e222b
skinparam defaultFontColor #d8dee9
skinparam arrowColor #88c0d0
actor Reader
participant "md-rs" as App
participant Cache
Reader -> App: open notes.md
App -> Cache: hash(diagram)
alt cached
    Cache --> App: diagram.png
else not cached
    App -> App: run plantuml
    App -> Cache: store diagram.png
end
App --> Reader: rendered page
@enduml
```

## Mermaid

```mermaid
flowchart LR
    A[Markdown] --> B[pulldown-cmark]
    B --> C[Layout]
    C --> D[ratatui]
    C --> E[Image slots]
    E --> F{protocol}
    F -->|kitty/iTerm2/sixel| G[graphics]
    F -->|fallback| H[halfblocks]
```

## PlantUML as text

Add `ascii` (or use ` ```plantuml-text `) to a PlantUML fence to keep just that
diagram as terminal text while other diagrams use images.

```plantuml ascii
@startuml
Writer -> Reader: Markdown
Reader --> Writer: ASCII diagram
@enduml
```

## Footnotes

A footnote reference looks like this.[^why]

[^why]: Footnotes are parsed with `ENABLE_FOOTNOTES`.
