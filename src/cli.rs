use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{CommandFactory, Parser, ValueEnum};
use clap_complete::{Shell, generate};
use crossterm::cursor::Show;
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, SetTitle, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui_image::picker::{Picker, ProtocolType};

use crate::ansi;
use crate::ansi::PrintOptions;
use crate::app::{Action, App, AppSettings};
use crate::cache;
use crate::config;
use crate::diagrams;
use crate::doc::SourceStyle;
use crate::markdown::parse_document;
use crate::mdbook;
use crate::remote;
use crate::state;
use crate::theme::Theme;
use crate::tree;
use crate::ui;

#[derive(Parser, Debug)]
#[command(
    name = "md-rs",
    version,
    about = "A terminal Markdown reader with inline images and PlantUML/Mermaid diagrams",
    after_help = "Examples:\n  md-rs README.md\n  md-rs .\n  cat README.md | md-rs -\n  md-rs https://example.com/README.md\n  md-rs --image-diagrams README.md\n  CLICOLOR_FORCE=1 md-rs --print README.md | less -R\n  md-rs --print README.md\n  md-rs --doctor"
)]
struct Args {
    /// Markdown file, http(s) URL, or directory. Use - to read stdin.
    #[arg(value_name = "PATH")]
    file: Option<PathBuf>,

    /// Render the document to stdout instead of opening the TUI
    #[arg(short = 'p', long)]
    print: bool,

    /// Text width for --print (defaults to the terminal width, capped at 110)
    #[arg(long, value_name = "COLUMNS")]
    width: Option<u16>,

    /// Disable ANSI colors in --print
    #[arg(long)]
    no_color: bool,

    /// Disable OSC 8 hyperlinks in --print
    #[arg(long)]
    no_hyperlinks: bool,

    /// Do not load raster images or diagrams (text diagrams still render)
    #[arg(long)]
    no_images: bool,

    /// Render diagrams as terminal text (the default; kept for compatibility)
    #[arg(long, conflicts_with = "image_diagrams")]
    ascii_diagrams: bool,

    /// Render diagrams as raster images instead of terminal text (TUI key: a)
    #[arg(long, conflicts_with = "ascii_diagrams")]
    image_diagrams: bool,

    /// Image protocol: auto, halfblocks, sixel, kitty, iterm2
    #[arg(long, default_value = "auto", value_name = "PROTOCOL")]
    image_protocol: String,

    /// Check terminal graphics support and diagram tooling
    #[arg(long)]
    doctor: bool,

    /// Color theme (overrides config)
    #[arg(long, value_enum)]
    theme: Option<ThemeChoice>,

    /// Export the rendered document as standalone HTML (implies --print)
    #[arg(long)]
    html: bool,

    /// Include a table of contents in --print/--html output
    #[arg(long)]
    toc: bool,

    /// Prefix printed lines with 1-based line numbers
    #[arg(long)]
    line_numbers: bool,

    /// Source view style: full, header, numbers or plain (bat-like)
    #[arg(long, value_name = "STYLE")]
    style: Option<String>,

    /// Print only a 1-based inclusive line range, e.g. 20:80
    #[arg(long, value_name = "START:END")]
    range: Option<String>,

    /// Generate shell completions for bash, zsh, fish, powershell or elvish
    #[arg(long, value_enum, value_name = "SHELL")]
    completions: Option<Shell>,

    /// Print the md-rs man page to stdout
    #[arg(long)]
    man: bool,

    /// Show cache size and file count
    #[arg(long)]
    cache_info: bool,

    /// Remove expired cache files and enforce the size limit
    #[arg(long)]
    clean_cache: bool,

    /// Override cache size limit in MiB
    #[arg(long, value_name = "MB")]
    cache_max_mb: Option<u64>,

    /// Override cache retention in days
    #[arg(long, value_name = "DAYS")]
    cache_max_age_days: Option<u64>,

    /// Configuration file (TOML)
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
}

impl Args {
    /// Terminal text diagrams are the default; `--image-diagrams` opts out.
    fn text_diagrams(&self) -> bool {
        self.ascii_diagrams || !self.image_diagrams
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ThemeChoice {
    Auto,
    Dark,
    Light,
}

impl ThemeChoice {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

pub fn run() -> Result<()> {
    let args = Args::parse();

    if args.doctor {
        return doctor(&args.image_protocol);
    }
    if args.man {
        print!("{}", include_str!("../man/md-rs.1"));
        return Ok(());
    }
    if let Some(shell) = args.completions {
        generate(shell, &mut Args::command(), "md-rs", &mut io::stdout());
        return Ok(());
    }
    if args.cache_info || args.clean_cache {
        return cache_report(&args);
    }
    if let Some(value) = args.range.as_deref() {
        parse_print_range(value)?;
    }
    if args.cache_max_mb.is_none() && args.cache_max_age_days.is_none() {
        cache::enforce_limits_best_effort();
    } else {
        let _ = cache::enforce_limits_with(cache_max_bytes(&args), cache_max_age(&args));
    }

    let config = config::Config::load(args.config.as_deref())?;
    let resolved = config.resolve(args.theme.map(ThemeChoice::name))?;
    let source_style = match args.style.as_deref() {
        Some(value) => SourceStyle::parse(value).ok_or_else(|| {
            anyhow::anyhow!("invalid --style `{value}`; use full, header, numbers or plain")
        })?,
        None => resolved.source_style,
    };
    ui::configure_metrics(resolved.metrics);
    let print_width = resolved.print_width;
    let settings = AppSettings {
        theme: resolved.theme.clone(),
        theme_dark: resolved.theme_dark.clone(),
        theme_light: resolved.theme_light.clone(),
        code_theme: resolved.code_theme.clone(),
        explorer_open: resolved.explorer_open,
        toc_open: resolved.toc_open,
        toc_max_level: resolved.toc_max_level,
        sticky_heading: resolved.sticky_heading,
        show_hidden: resolved.show_hidden,
        respect_gitignore: resolved.respect_gitignore,
        follow_symlinks: resolved.follow_symlinks,
        code_labels: resolved.code_labels,
        code_line_numbers: resolved.code_line_numbers,
        source_style,
        keymap: resolved.keymap,
    };

    let print_mode =
        args.print || args.html || args.toc || args.line_numbers || args.range.is_some();

    if let Some(target) = args
        .file
        .as_ref()
        .and_then(|path| path.to_str())
        .filter(|target| remote::is_url(target))
    {
        let path = remote::fetch(target)?;
        if print_mode {
            return run_print(
                &path,
                args.width.or(print_width),
                args.no_color,
                args.no_hyperlinks,
                &resolved.theme,
                resolved.code_theme.as_deref(),
                args.text_diagrams(),
                args.no_images,
                source_style,
                &args,
            );
        }
        return run_tui(TuiSource::Remote(path, target.to_string()), &args, settings);
    }

    if print_mode {
        let file = args.file.clone().or_else(|| {
            if !io::stdin().is_terminal() {
                Some(PathBuf::from("-"))
            } else {
                None
            }
        });
        let Some(file) = file else {
            Args::command().print_help()?;
            return Ok(());
        };
        return run_print(
            &file,
            args.width.or(print_width),
            args.no_color,
            args.no_hyperlinks,
            &resolved.theme,
            resolved.code_theme.as_deref(),
            args.text_diagrams(),
            args.no_images,
            source_style,
            &args,
        );
    }

    let source = match args.file.clone() {
        Some(path) if path == Path::new("-") => TuiSource::Stdin,
        Some(path) if path.is_dir() => TuiSource::Directory(path),
        Some(path) => TuiSource::File(path),
        None => {
            if !io::stdout().is_terminal() {
                Args::command().print_help()?;
                return Ok(());
            }
            if !io::stdin().is_terminal() {
                TuiSource::Stdin
            } else {
                let state = state::State::load();
                if let Some(path) = state.last_file.clone().filter(|path| path.is_file()) {
                    if let Some(url) = state.remote_alias(&path) {
                        TuiSource::Remote(path, url.to_string())
                    } else {
                        TuiSource::File(path)
                    }
                } else {
                    TuiSource::Directory(
                        std::env::current_dir().context("cannot determine current directory")?,
                    )
                }
            }
        }
    };
    run_tui(source, &args, settings)
}

fn run_print(
    file: &Path,
    width: Option<u16>,
    no_color: bool,
    no_hyperlinks: bool,
    theme: &Theme,
    code_theme: Option<&str>,
    ascii_diagrams: bool,
    no_images: bool,
    source_style: SourceStyle,
    args: &Args,
) -> Result<()> {
    let (raw, path, base_dir, fallback) = if file == Path::new("-") {
        let mut raw = String::new();
        io::stdin()
            .read_to_string(&mut raw)
            .context("cannot read Markdown from stdin")?;
        (
            raw,
            None,
            std::env::current_dir().context("cannot determine current directory")?,
            "stdin".to_string(),
        )
    } else {
        let raw =
            fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
        let absolute = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        let base_dir = absolute
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let fallback = file
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "untitled".to_string());
        (raw, Some(file.to_path_buf()), base_dir, fallback)
    };

    let expanded = if file != Path::new("-") && mdbook::detect(file).is_some() {
        mdbook::expand_includes(&raw, &base_dir)
    } else {
        raw
    };
    let prepared = crate::markdown::prepare_source(&expanded, file);
    let mut document = parse_document(&prepared, path, base_dir, fallback);
    crate::markdown::mark_source_document(&mut document, file);
    if crate::markdown::language_for(file).is_some() {
        document.source_style = source_style;
        document.source_changes = crate::git::changed_lines(file);
    }
    let width = width.unwrap_or_else(print_width);
    let force_color = std::env::var("CLICOLOR_FORCE").is_ok_and(|value| value != "0");
    let color = !no_color
        && std::env::var_os("NO_COLOR").is_none()
        && (force_color || io::stdout().is_terminal());
    let hyperlinks = color && !no_hyperlinks;
    let (start, end) = match args.range.as_deref() {
        Some(range) => parse_print_range(range)?,
        None => (None, None),
    };
    let options = PrintOptions {
        toc: args.toc,
        line_numbers: args.line_numbers,
        start,
        end,
    };
    let layout = ansi::build_layout(
        &document,
        width,
        theme,
        code_theme,
        ascii_diagrams,
        no_images,
        end,
    );
    if args.html {
        crate::html::print_layout(&layout, &document.title, theme, options)
    } else {
        ansi::print_layout(&layout, color, hyperlinks, options)
    }
}

fn parse_print_range(range: &str) -> Result<(Option<usize>, Option<usize>)> {
    let (start, end) = range
        .split_once(':')
        .or_else(|| range.split_once('-'))
        .ok_or_else(|| anyhow::anyhow!("range must look like START:END, e.g. 20:80"))?;
    let start = if start.trim().is_empty() {
        1
    } else {
        start
            .trim()
            .parse::<usize>()
            .map_err(|_| anyhow::anyhow!("invalid range start `{start}`"))?
    };
    if start == 0 {
        bail!("range starts at line 1");
    }
    let end = if end.trim().is_empty() {
        None
    } else {
        let end = end
            .trim()
            .parse::<usize>()
            .map_err(|_| anyhow::anyhow!("invalid range end `{end}`"))?;
        if end < start {
            bail!("range end must be >= start");
        }
        Some(end)
    };
    Ok((Some(start - 1), end))
}

fn cache_max_bytes(args: &Args) -> u64 {
    args.cache_max_mb
        .or_else(|| {
            std::env::var("MD_RS_CACHE_MAX_MB")
                .ok()
                .and_then(|value| value.trim().parse::<u64>().ok())
        })
        .unwrap_or(cache::DEFAULT_MAX_MB)
        .saturating_mul(1024 * 1024)
}

fn cache_max_age(args: &Args) -> Duration {
    let days = args
        .cache_max_age_days
        .or_else(|| {
            std::env::var("MD_RS_CACHE_MAX_AGE_DAYS")
                .ok()
                .and_then(|value| value.trim().parse::<u64>().ok())
        })
        .unwrap_or(cache::DEFAULT_MAX_AGE_DAYS);
    Duration::from_secs(days.saturating_mul(24 * 60 * 60))
}

fn cache_report(args: &Args) -> Result<()> {
    let before = cache::stats();
    println!(
        "cache: {} · {} files · {}",
        cache::root().display(),
        before.files,
        cache::CacheStats::human_bytes(before.bytes)
    );
    if args.clean_cache {
        let stats = cache::prune(
            cache::root(),
            cache_max_bytes(args),
            cache_max_age(args),
            std::time::SystemTime::now(),
        )?;
        println!(
            "removed {} files · {} → {} files · {}",
            stats.removed_files,
            cache::CacheStats::human_bytes(stats.removed_bytes),
            stats.files,
            cache::CacheStats::human_bytes(stats.bytes)
        );
    }
    Ok(())
}

fn print_width() -> u16 {
    if !io::stdout().is_terminal() {
        return 100;
    }
    crossterm::terminal::size()
        .map(|(width, _)| width.saturating_sub(2).clamp(20, 110))
        .unwrap_or(100)
}

#[cfg(unix)]
fn attach_tty() -> Result<()> {
    use std::os::fd::AsRawFd;

    let tty = fs::OpenOptions::new()
        .read(true)
        .open("/dev/tty")
        .context("cannot open /dev/tty for TUI input")?;
    // SAFETY: `tty` holds a valid file descriptor and `dup2` only replaces fd 0.
    if unsafe { libc::dup2(tty.as_raw_fd(), 0) } < 0 {
        bail!(
            "cannot attach stdin to /dev/tty: {}",
            io::Error::last_os_error()
        );
    }
    Ok(())
}

#[cfg(not(unix))]
fn attach_tty() -> Result<()> {
    bail!("TUI stdin is only supported on Unix")
}

enum TuiSource {
    File(PathBuf),
    Directory(PathBuf),
    Remote(PathBuf, String),
    Stdin,
}

fn run_tui(source: TuiSource, args: &Args, settings: AppSettings) -> Result<()> {
    if !io::stdout().is_terminal() {
        bail!("not a terminal; use --print to render to stdout");
    }

    let (file, root, stdin_text, start_picker, alias) = match source {
        TuiSource::File(path) => (Some(path), None, None, false, None),
        TuiSource::Directory(dir) => {
            let dir = fs::canonicalize(&dir).unwrap_or(dir);
            let options = tree::TreeOptions {
                show_hidden: settings.show_hidden,
                respect_gitignore: settings.respect_gitignore,
                follow_symlinks: settings.follow_symlinks,
                ..tree::TreeOptions::default()
            };
            if let Some(path) = mdbook::default_document(&dir)
                .or_else(|| tree::default_document_with_options(&dir, options))
            {
                (Some(path), Some(dir), None, true, None)
            } else if let Some(path) = crate::recent::load().into_iter().next() {
                (Some(path), None, None, true, None)
            } else {
                bail!("no Markdown or text files found under {}", dir.display());
            }
        }
        TuiSource::Remote(path, label) => {
            let root = std::env::current_dir().ok();
            (Some(path), root, None, false, Some(label))
        }
        TuiSource::Stdin => {
            if io::stdin().is_terminal() {
                bail!("stdin is a terminal; pipe Markdown into `md-rs -`");
            }
            let mut raw = String::new();
            io::stdin()
                .read_to_string(&mut raw)
                .context("cannot read Markdown from stdin")?;
            attach_tty()?;
            (None, None, Some(raw), false, None)
        }
    };
    enable_raw_mode().context("cannot enable raw mode")?;
    let _guard = TerminalGuard;
    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )
    .context("cannot enter alternate screen")?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("cannot initialize terminal")?;
    terminal.hide_cursor().ok();
    terminal.clear().ok();

    let mut picker = crate::picker::detect();
    apply_protocol_override(&mut picker, &args.image_protocol)?;

    let (term_width, term_height) = terminal.size().map(|size| (size.width, size.height))?;
    let mut app = if let Some(raw) = stdin_text {
        App::load_stdin(
            raw,
            picker,
            term_width,
            term_height,
            settings,
            !args.no_images,
            args.text_diagrams(),
        )?
    } else {
        App::load(
            file.expect("file source"),
            root,
            picker,
            term_width,
            term_height,
            settings,
            !args.no_images,
            args.text_diagrams(),
        )?
    };
    if let Some(label) = alias {
        app.set_source_alias(label);
    }
    app.record_recent();
    let _ = execute!(io::stdout(), SetTitle(app.window_title()));
    if start_picker {
        app.open_quick_open();
    }

    let result = event_loop(&mut terminal, &mut app);
    app.save_progress();
    terminal.show_cursor().ok();
    result
}

fn event_loop(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, app: &mut App) -> Result<()> {
    let mut dirty = true;
    let mut title = app.window_title();
    loop {
        while let Some(result) = app.try_result() {
            app.on_result(result);
            dirty = true;
        }
        if app.tick_animation() {
            dirty = true;
        }
        if dirty {
            let desired = app.window_title();
            if desired != title {
                if execute!(io::stdout(), SetTitle(desired.clone())).is_ok() {
                    title = desired;
                }
            }
            terminal.draw(|frame| ui::draw(frame, app))?;
            dirty = false;
        }

        if !event::poll(Duration::from_millis(40))? {
            continue;
        }
        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if key.code == crossterm::event::KeyCode::Char('z')
                    && key
                        .modifiers
                        .contains(crossterm::event::KeyModifiers::CONTROL)
                {
                    suspend_tui(terminal)?;
                    title.clear();
                    dirty = true;
                    continue;
                }
                if let Action::Quit = app.on_key(key) {
                    break;
                }
                dirty = true;
            }
            Event::Paste(text) => {
                if app.on_paste(&text) {
                    dirty = true;
                }
            }
            Event::Resize(width, height) => {
                app.resize(width, height);
                dirty = true;
            }
            Event::Mouse(mouse) => {
                if app.on_mouse(mouse) {
                    dirty = true;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(unix)]
fn suspend_tui(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    disable_raw_mode().context("cannot leave raw mode before suspend")?;
    execute!(
        io::stdout(),
        Show,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen
    )
    .context("cannot restore terminal before suspend")?;
    let _ = io::stdout().flush();
    // SIGTSTP stops the process here; execution resumes after the shell sends SIGCONT.
    unsafe {
        libc::raise(libc::SIGTSTP);
    }
    enable_raw_mode().context("cannot restore raw mode after resume")?;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )
    .context("cannot restore terminal after resume")?;
    terminal.clear().context("cannot redraw after resume")?;
    Ok(())
}

#[cfg(not(unix))]
fn suspend_tui(_terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    bail!("suspend is only supported on Unix")
}

fn apply_protocol_override(picker: &mut Picker, value: &str) -> Result<()> {
    match value.to_ascii_lowercase().as_str() {
        "" | "auto" => {}
        "halfblocks" | "half-blocks" | "blocks" => {
            picker.set_protocol_type(ProtocolType::Halfblocks);
        }
        "sixel" => picker.set_protocol_type(ProtocolType::Sixel),
        "kitty" => picker.set_protocol_type(ProtocolType::Kitty),
        "iterm2" | "iterm" => picker.set_protocol_type(ProtocolType::Iterm2),
        other => {
            bail!("unknown image protocol `{other}` (use auto, halfblocks, sixel, kitty or iterm2)")
        }
    }
    Ok(())
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(
            stdout,
            Show,
            DisableMouseCapture,
            DisableBracketedPaste,
            LeaveAlternateScreen,
            SetTitle("")
        );
    }
}

fn doctor(image_protocol: &str) -> Result<()> {
    use std::fmt::Write as _;

    let mut picker = if io::stdin().is_terminal() && io::stdout().is_terminal() {
        let raw = enable_raw_mode().is_ok();
        let picker = crate::picker::detect();
        if raw {
            let _ = disable_raw_mode();
        }
        picker
    } else {
        Picker::halfblocks()
    };
    apply_protocol_override(&mut picker, image_protocol)?;
    let font = picker.font_size();

    let mut report = String::new();
    let _ = writeln!(report, "md-rs {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        report,
        "terminal: TERM={} COLORTERM={}",
        std::env::var("TERM").unwrap_or_else(|_| "-".to_string()),
        std::env::var("COLORTERM").unwrap_or_else(|_| "-".to_string())
    );
    let _ = writeln!(
        report,
        "images: protocol={} font={}x{}px tmux={}",
        protocol_label(picker.protocol_type()),
        font.width,
        font.height,
        picker.tmux_detected()
    );
    let _ = writeln!(report, "plantuml: {}", diagrams::plantuml_version_report());
    let probe = diagrams::render(
        crate::doc::DiagramKind::PlantUml,
        "@startuml\nAlice -> Bob: doctor\n@enduml",
    );
    let _ = writeln!(
        report,
        "plantuml render: {}",
        match probe {
            Ok(path) => format!("ok ({})", path.display()),
            Err(error) => format!("failed: {error:#}"),
        }
    );
    let _ = writeln!(report, "plantuml text: {}", diagrams::plantuml_text_probe());
    let _ = writeln!(
        report,
        "java: {}",
        java_version().unwrap_or_else(|| "not found".to_string())
    );
    let _ = writeln!(
        report,
        "locale: LANG={} LC_ALL={} LC_CTYPE={}",
        std::env::var("LANG").unwrap_or_else(|_| "-".to_string()),
        std::env::var("LC_ALL").unwrap_or_else(|_| "-".to_string()),
        std::env::var("LC_CTYPE").unwrap_or_else(|_| "-".to_string())
    );
    let _ = writeln!(report, "graphviz: {}", diagrams::graphviz_report());
    let _ = writeln!(report, "curl: {}", tool_report("curl"));
    let _ = writeln!(report, "git: {}", git_report());
    let _ = writeln!(report, "rg: {}", tool_report("rg"));
    let _ = writeln!(report, "fonts: {}", crate::images::font_report());
    let _ = writeln!(report, "env: {}", java_env_report());
    match which("mmdc") {
        Some(path) => {
            let _ = writeln!(report, "mmdc: {} ({})", path.display(), version_of(&path));
        }
        None => {
            let _ = writeln!(
                report,
                "mmdc: not found (set MD_RS_MERMAID_CMD or install @mermaid-js/mermaid-cli)"
            );
        }
    }
    let _ = writeln!(
        report,
        "npx: {}",
        which("npx")
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "not found".to_string())
    );
    if let Some(probe) = diagrams::mermaid_probe() {
        let _ = writeln!(report, "mermaid render: {probe}");
    }
    let _ = writeln!(report, "diagram cache: {}", diagrams::cache_dir().display());
    let _ = writeln!(
        report,
        "cache key example: {}",
        &diagrams::cache_key(crate::doc::DiagramKind::PlantUml, "A -> B")[..16]
    );
    write_stdout(&report)
}

fn write_stdout(text: &str) -> Result<()> {
    use std::io::Write;
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|_| stdout.flush())
    {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn protocol_label(protocol: ProtocolType) -> &'static str {
    match protocol {
        ProtocolType::Halfblocks => "halfblocks",
        ProtocolType::Sixel => "sixel",
        ProtocolType::Kitty => "kitty",
        ProtocolType::Iterm2 => "iterm2",
    }
}

fn java_version() -> Option<String> {
    let output = Command::new("java").arg("-version").output().ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

fn tool_report(name: &str) -> String {
    match which(name) {
        Some(path) => {
            let version = version_of(&path);
            let version: String = version.chars().take(100).collect();
            format!("{} ({version})", path.display())
        }
        None => "not found".to_string(),
    }
}

/// `git` presence plus whether the current directory is a usable work tree.
/// Mounted repositories often fail with `dubious ownership`, which silently
/// disables the source-view change markers.
fn git_report() -> String {
    let Some(path) = which("git") else {
        return "not found".to_string();
    };
    let mut report = format!("{} ({})", path.display(), version_of(&path));
    let output = Command::new(&path)
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
        .output();
    match output {
        Ok(output) if output.status.success() => report.push_str(" · work tree: yes"),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("dubious ownership") {
                let line = stderr
                    .lines()
                    .map(str::trim)
                    .find(|line| line.contains("dubious ownership"))
                    .unwrap_or("dubious ownership");
                report.push_str(&format!(" · work tree: blocked ({line})"));
            } else {
                report.push_str(" · work tree: no");
            }
        }
        Err(_) => report.push_str(" · work tree: unknown"),
    }
    report
}

/// JVM-wide options that silently change PlantUML behaviour.
fn java_env_report() -> String {
    let mut parts = Vec::new();
    for name in [
        "JAVA_TOOL_OPTIONS",
        "_JAVA_OPTIONS",
        "JDK_JAVA_OPTIONS",
        "MD_RS_PLANTUML_ARGS",
    ] {
        if let Ok(value) = std::env::var(name)
            && !value.trim().is_empty()
        {
            let value: String = value.trim().chars().take(120).collect();
            parts.push(format!("{name}={value}"));
        }
    }
    if parts.is_empty() {
        "no JAVA_TOOL_OPTIONS/_JAVA_OPTIONS".to_string()
    } else {
        parts.join(" · ")
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn version_of(path: &Path) -> String {
    Command::new(path)
        .arg("--version")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            text.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("unknown")
                .to_string()
        })
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_diagrams_are_the_default() {
        let args = Args::try_parse_from(["md-rs", "README.md"]).unwrap();
        assert!(args.text_diagrams());

        let args = Args::try_parse_from(["md-rs", "--image-diagrams", "README.md"]).unwrap();
        assert!(!args.text_diagrams());

        let args = Args::try_parse_from(["md-rs", "--ascii-diagrams", "README.md"]).unwrap();
        assert!(args.text_diagrams());
    }
}
