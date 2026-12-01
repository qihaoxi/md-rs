use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::doc::DiagramKind;

#[cfg(feature = "bundled-plantuml")]
const BUNDLED_PLANTUML: &[u8] = include_bytes!(env!("MD_RS_BUNDLED_PLANTUML_PATH"));

#[derive(Debug, Clone)]
pub enum TextState {
    Loading,
    Ready(String),
    Failed(String),
}

/// Where diagram PNGs are cached.
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MD_RS_CACHE_DIR") {
        return PathBuf::from(dir).join("diagrams");
    }
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("md-rs")
        .join("diagrams")
}

pub fn cache_key(kind: DiagramKind, source: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"md-rs-diagram-v1\0");
    hasher.update(kind.label().as_bytes());
    hasher.update(b"\0");
    hasher.update(source.as_bytes());
    let digest = hasher.finalize();
    hex(&digest)
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// The `@start...` keyword of the diagram, used to explain what failed.
fn plantuml_diagram_tag(source: &str) -> String {
    source
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("@start"))
        .and_then(|line| line.split_whitespace().next())
        .unwrap_or("@startuml")
        .to_string()
}

/// Pick the line a user can act on: PlantUML often prints an `ERROR` banner
/// plus a stack trace, and the useful message is somewhere in between.
fn first_error_line(combined: &str) -> String {
    let interesting = |line: &str| {
        line.contains("Exception")
            || line.contains("not supported")
            || line.contains("not recognized")
            || line.contains("Syntax Error")
            || line.contains("Cannot find")
            || line.contains("No @startuml")
    };
    let lines: Vec<&str> = combined
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "ERROR" && *line != "1")
        .collect();
    let line = lines
        .iter()
        .find(|line| interesting(line))
        .or_else(|| lines.iter().find(|line| !line.starts_with("at ")))
        .copied()
        .unwrap_or("render failed");
    // An uncaught JVM exception only shows the class; add the top frame so the
    // failing PlantUML component is visible without the full stack trace.
    let frame = lines.iter().find(|line| line.starts_with("at "));
    let message = match frame {
        Some(frame) if line.starts_with("Exception in thread") => {
            format!("{line} ({})", frame.trim_start_matches("at "))
        }
        _ => line.to_string(),
    };
    message.chars().take(300).collect()
}

/// Where a replacement jar should be placed, shown as `~/...`.
fn cache_jar_hint() -> String {
    let path = cache_dir()
        .parent()
        .map(|root| root.join("tools").join("plantuml.jar"))
        .unwrap_or_else(|| PathBuf::from("~/.cache/md-rs/tools/plantuml.jar"));
    let text = path.display().to_string();
    match dirs::home_dir() {
        Some(home) => {
            let home = home.display().to_string();
            if let Some(rest) = text.strip_prefix(&home) {
                format!("~{rest}")
            } else {
                text
            }
        }
        None => text,
    }
}

fn plantuml_failure(
    status: impl std::fmt::Display,
    stderr: &str,
    stdout: &str,
    source: &str,
) -> String {
    let combined = format!("{stderr}\n{stdout}");
    let detail = first_error_line(&combined);
    let unsupported = combined.contains("Diagram not supported")
        || combined.contains("not recognized")
        || combined.contains("No @startuml");
    if unsupported {
        return format!(
            "PlantUML cannot render {} ({detail}) with {}. \
             Put a jar that supports it at {} or set MD_RS_PLANTUML.",
            plantuml_diagram_tag(source),
            plantuml_label(),
            cache_jar_hint(),
        );
    }
    format!(
        "PlantUML failed for {} ({status}): {detail}",
        plantuml_diagram_tag(source)
    )
}

enum PlantumlProgram {
    Jar(PathBuf),
    Executable(PathBuf),
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn plantuml_command() -> Command {
    let mut command = match plantuml_program() {
        PlantumlProgram::Jar(path) => {
            let mut command = Command::new("java");
            command.arg("-jar").arg(path);
            command
        }
        PlantumlProgram::Executable(path) => Command::new(path),
    };
    // A stale `GRAPHVIZ_DOT` makes the text exporter abort with
    // `IllegalStateException` for class diagrams, while PNG rendering still
    // works. Ignore the variable when it points nowhere so PlantUML falls back
    // to its own layout instead of failing.
    if let Some(dot) = std::env::var_os("GRAPHVIZ_DOT")
        && !is_executable_file(Path::new(&dot))
    {
        command.env_remove("GRAPHVIZ_DOT");
    }
    command
}

/// Graphviz status for `--doctor`.
pub fn graphviz_report() -> String {
    let mut parts = Vec::new();
    match std::env::var_os("GRAPHVIZ_DOT") {
        Some(value) => {
            let path = PathBuf::from(&value);
            if is_executable_file(&path) {
                match executable_version(&path) {
                    Some(version) => {
                        parts.push(format!("GRAPHVIZ_DOT={} ({version})", path.display()));
                    }
                    None => parts.push(format!(
                        "GRAPHVIZ_DOT={} (not runnable; text diagrams fall back to smetana)",
                        path.display()
                    )),
                }
            } else {
                parts.push(format!(
                    "GRAPHVIZ_DOT={} (missing or not executable; ignored)",
                    path.display()
                ));
            }
        }
        None => parts.push("GRAPHVIZ_DOT not set".to_string()),
    }
    match find_in_path("dot") {
        Some(path) => {
            parts.push(format!("dot={}", path.display()));
            if let Some(version) = executable_version(&path) {
                parts.push(version);
            }
        }
        None => parts.push("dot not found (PlantUML uses its built-in layout)".to_string()),
    }
    parts.join(" · ")
}

fn executable_version(path: &Path) -> Option<String> {
    let output = Command::new(path).arg("-V").output().ok()?;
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

fn plantuml_program() -> PlantumlProgram {
    if let Ok(program) = std::env::var("MD_RS_PLANTUML") {
        let path = PathBuf::from(program);
        return if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"))
        {
            PlantumlProgram::Jar(path)
        } else {
            PlantumlProgram::Executable(path)
        };
    }
    if let Ok(jar) = std::env::var("MD_RS_PLANTUML_JAR") {
        let path = PathBuf::from(jar);
        if path.is_file() {
            return PlantumlProgram::Jar(path);
        }
    }
    if let Some((path, is_jar)) = bundled_plantuml() {
        return if is_jar {
            PlantumlProgram::Jar(path)
        } else {
            PlantumlProgram::Executable(path)
        };
    }
    if let Some(jar) = cache_jar_path() {
        return PlantumlProgram::Jar(jar);
    }
    if let Some(path) = find_in_path("plantuml") {
        return PlantumlProgram::Executable(path);
    }
    PlantumlProgram::Executable(PathBuf::from("plantuml"))
}

pub fn plantuml_label() -> String {
    match plantuml_program() {
        PlantumlProgram::Jar(path) => format!("java -jar {}", path.display()),
        PlantumlProgram::Executable(path) => path.display().to_string(),
    }
}

fn plantuml_identity() -> String {
    match plantuml_program() {
        PlantumlProgram::Jar(path) => {
            format!("jar:{}:{}", path.display(), path_mtime(&path))
        }
        PlantumlProgram::Executable(path) => {
            format!("exe:{}:{}", path.display(), path_mtime(&path))
        }
    }
}

fn cache_jar_path() -> Option<PathBuf> {
    let root = cache_dir().parent().map(Path::to_path_buf)?;
    let jar = root.join("tools").join("plantuml.jar");
    jar.is_file().then_some(jar)
}

#[cfg(not(feature = "bundled-plantuml"))]
fn bundled_plantuml() -> Option<(PathBuf, bool)> {
    None
}

#[cfg(feature = "bundled-plantuml")]
fn bundled_plantuml() -> Option<(PathBuf, bool)> {
    let is_jar = env!("MD_RS_BUNDLED_PLANTUML_PATH")
        .to_ascii_lowercase()
        .ends_with(".jar");
    let digest = Sha256::digest(BUNDLED_PLANTUML);
    let hash = hex(&digest);
    let root = cache_dir().parent().map(Path::to_path_buf)?;
    let tools = root.join("tools");
    fs::create_dir_all(&tools).ok()?;
    let extension = if is_jar {
        "jar"
    } else if cfg!(windows) {
        "exe"
    } else {
        "bin"
    };
    let path = tools.join(format!("bundled-{}.{extension}", &hash[..16]));
    if path.is_file()
        && fs::metadata(&path)
            .map(|metadata| metadata.len() as usize == BUNDLED_PLANTUML.len())
            .unwrap_or(false)
    {
        return Some((path, is_jar));
    }
    static EXTRACT_COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp = tools.join(format!(
        ".bundled-{}-{}.tmp",
        &hash[..16],
        EXTRACT_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_file(&tmp);
    fs::write(&tmp, BUNDLED_PLANTUML).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&tmp).ok()?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&tmp, permissions).ok()?;
    }
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).ok()?;
    Some((path, is_jar))
}

fn path_mtime(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn plantuml_version_report() -> String {
    let label = plantuml_label();
    let mut command = plantuml_command();
    command.arg("-version");
    match command.output() {
        Ok(output) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            let line = text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("(no version output)");
            // PlantUML still prints its version when Graphviz checks fail, and
            // exits 16 with `Error: Dot executable does not exist`.
            let error = text
                .lines()
                .map(str::trim)
                .find(|line| line.starts_with("Error:"));
            match error {
                Some(error) => format!("{label} — {line} ({error})"),
                None if output.status.success() => format!("{label} — {line}"),
                None => format!("{label} — {line} (exited with {})", output.status),
            }
        }
        Err(_) => format!("{label} not found (install PlantUML or set MD_RS_PLANTUML)"),
    }
}

/// Whether a real Mermaid renderer is configured or installed.
pub fn mermaid_available() -> bool {
    if std::env::var("MD_RS_MERMAID_CMD").is_ok_and(|value| !value.trim().is_empty()) {
        return true;
    }
    if find_in_path("mmdc").is_some() {
        return true;
    }
    std::env::var_os("MD_RS_MERMAID_NPX").is_some() && find_in_path("npx").is_some()
}

/// Render a tiny Mermaid diagram for `--doctor`. Returns `None` when only npx
/// is available, so the probe never triggers a package download.
pub fn mermaid_probe() -> Option<String> {
    let configured = std::env::var("MD_RS_MERMAID_CMD").is_ok_and(|value| !value.trim().is_empty());
    if !configured && find_in_path("mmdc").is_none() {
        return None;
    }
    // The pid keeps the probe out of the diagram cache.
    let source = format!(
        "flowchart LR\n  A[doctor] --> B[ok {}]\n",
        std::process::id()
    );
    Some(match render(DiagramKind::Mermaid, &source) {
        Ok(path) => format!("ok ({})", path.display()),
        Err(error) => format!("failed: {error:#}"),
    })
}

/// Whether PlantUML's text backend works in this environment, for `--doctor`.
pub fn plantuml_text_probe() -> String {
    // Include the pid so the probe is not served from the text cache.
    let source = format!(
        "@startuml\n用户 -> 系统: 文本渲染探测 {}\n@enduml",
        std::process::id()
    );
    match render_text(DiagramKind::PlantUml, &source) {
        Ok(text) => format!("ok ({} lines)", text.lines().count()),
        Err(error) => format!("failed: {error:#}"),
    }
}

/// Render a diagram as terminal text (PlantUML's `-tutxt` / `-ttxt` mode).
pub fn render_text(kind: DiagramKind, source: &str) -> Result<String> {
    match kind {
        DiagramKind::PlantUml => render_plantuml_text(source),
        DiagramKind::Mermaid => render_mermaid_text(source),
    }
}

fn render_mermaid_text(source: &str) -> Result<String> {
    let mut direction = "LR".to_string();
    let mut edges: Vec<(String, String, Option<String>)> = Vec::new();
    let mut labels: HashMap<String, String> = HashMap::new();
    let mut saw_header = false;
    for raw in source.lines() {
        let line = raw.trim();
        if let Some((left, right, _)) = parse_mermaid_edge(line) {
            for token in [left, right] {
                let (id, label) = mermaid_node(token);
                if !id.is_empty() {
                    labels.entry(id).or_insert(label);
                }
            }
        }
    }
    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("flowchart")
            .or_else(|| line.strip_prefix("graph"))
        {
            direction = rest
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("LR")
                .to_string();
            saw_header = true;
            continue;
        }
        if matches!(
            line.split_whitespace().next().unwrap_or(""),
            "sequenceDiagram"
                | "classDiagram"
                | "stateDiagram"
                | "stateDiagram-v2"
                | "gantt"
                | "pie"
                | "journey"
                | "erDiagram"
                | "mindmap"
                | "timeline"
                | "gitGraph"
        ) {
            bail!("Mermaid ASCII currently supports flowchart/graph diagrams only");
        }
        if line.starts_with("subgraph")
            || line == "end"
            || line.starts_with("style ")
            || line.starts_with("classDef ")
            || line.starts_with("class ")
            || line.starts_with("click ")
            || line.starts_with("linkStyle ")
        {
            continue;
        }
        let Some((left, right, label)) = parse_mermaid_edge(line) else {
            continue;
        };
        let left = mermaid_node(left);
        let right = mermaid_node(right);
        let left = labels.get(&left.0).cloned().unwrap_or(left.1);
        let right = labels.get(&right.0).cloned().unwrap_or(right.1);
        if !left.is_empty() && !right.is_empty() {
            edges.push((left, right, label));
        }
    }
    if !saw_header || edges.is_empty() {
        bail!("Mermaid ASCII found no flowchart edges");
    }
    let mut out = String::new();
    let vertical = direction.starts_with("TB") || direction.starts_with("TD");
    for (index, (left, right, label)) in edges.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if vertical {
            out.push_str(&format!("[{left}]\n"));
            if let Some(label) = label {
                out.push_str(&format!("  │ {label}\n"));
            } else {
                out.push_str("  │\n");
            }
            out.push_str(&format!("  ▼\n[{right}]\n"));
        } else if let Some(label) = label {
            out.push_str(&format!("[{left}] ──{label}──▶ [{right}]\n"));
        } else {
            out.push_str(&format!("[{left}] ──▶ [{right}]\n"));
        }
    }
    Ok(out)
}

fn parse_mermaid_edge(line: &str) -> Option<(&str, &str, Option<String>)> {
    const ARROWS: [&str; 7] = ["-.->", "==>", "-->", "---", "->", "=>", "--"];
    let (position, arrow) = ARROWS
        .iter()
        .filter_map(|arrow| line.find(arrow).map(|position| (position, *arrow)))
        .min_by_key(|(position, arrow)| (*position, usize::MAX - arrow.len()))?;
    let left = line[..position].trim().trim_end_matches('&').trim();
    let mut rest = line[position + arrow.len()..].trim();
    let mut label = None;
    if let Some(stripped) = rest.strip_prefix('|')
        && let Some(end) = stripped.find('|')
    {
        label = Some(stripped[..end].trim().to_string());
        rest = stripped[end + 1..].trim();
    }
    let right = rest.split(['&', ';']).next().unwrap_or(rest).trim();
    if left.is_empty() || right.is_empty() {
        return None;
    }
    Some((left, right, label))
}

fn mermaid_node(token: &str) -> (String, String) {
    let token = token.trim();
    let open = token.find(['[', '(', '{']).unwrap_or(token.len());
    let id = token[..open].trim().trim_matches('"').to_string();
    (id, mermaid_node_label(token))
}

fn mermaid_node_label(token: &str) -> String {
    let token = token.trim();
    let open = token.find(['[', '(', '{']).unwrap_or(token.len());
    if open == token.len() {
        return token.trim_matches('"').to_string();
    }
    let close = match token.as_bytes().get(open).copied() {
        Some(b'[') => ']',
        Some(b'(') => ')',
        Some(b'{') => '}',
        _ => return token.to_string(),
    };
    if let Some(end) = token[open + 1..].find(close) {
        let label = &token[open + 1..open + 1 + end];
        let label = label
            .replace("<br>", " ")
            .replace("<br/>", " ")
            .replace("&nbsp;", " ");
        return label.trim_matches('"').trim().to_string();
    }
    token.to_string()
}

fn run_plantuml_text(
    flag: &str,
    extra_args: &[String],
    source: &str,
    drop_graphviz_dot: bool,
) -> Result<String> {
    let label = plantuml_label();
    let mut command = plantuml_command();
    if drop_graphviz_dot {
        command.env_remove("GRAPHVIZ_DOT");
    }
    command
        .args([flag, "-pipe"])
        .args(extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot run `{label}`; install PlantUML or set MD_RS_PLANTUML"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(source.as_bytes())
            .context("cannot write PlantUML source to text renderer")?;
    }
    let rendered = child
        .wait_with_output()
        .context("PlantUML text renderer failed")?;
    let stderr = String::from_utf8_lossy(&rendered.stderr);
    let stdout = String::from_utf8_lossy(&rendered.stdout);
    if !rendered.status.success() {
        bail!(
            "{}",
            plantuml_failure(rendered.status, &stderr, &stdout, source)
        );
    }
    if stdout.trim().is_empty() {
        bail!(
            "PlantUML produced no text output. stderr: {}",
            stderr.trim()
        );
    }
    if stdout.contains("No @startuml")
        || stdout.contains("Diagram not supported")
        || stdout.contains("is not recognized")
    {
        bail!(
            "{}",
            plantuml_failure("text output", &stderr, &stdout, source)
        );
    }
    Ok(stdout.into_owned())
}

fn render_plantuml_text(source: &str) -> Result<String> {
    let dir = cache_dir();
    fs::create_dir_all(&dir)
        .with_context(|| format!("cannot create diagram cache {}", dir.display()))?;
    let extra_args = plantuml_args()?;
    let text_mode = std::env::var("MD_RS_PLANTUML_TEXT").unwrap_or_else(|_| "unicode".to_string());
    let flag = if text_mode.eq_ignore_ascii_case("ascii") {
        "-ttxt"
    } else {
        "-tutxt"
    };
    let cache_source = format!(
        "text\0{flag}\0args={}\0renderer={}\0{source}",
        extra_args.join("\0"),
        plantuml_identity()
    );
    let output = dir.join(format!(
        "plantuml-text-{}.txt",
        &cache_key(DiagramKind::PlantUml, &cache_source)[..24]
    ));
    if let Ok(cached) = fs::read_to_string(&output)
        && !cached.trim().is_empty()
    {
        return Ok(cached);
    }

    let source = ensure_plantuml_wrapper(source);
    // PlantUML's text backend cannot draw every diagram (activity `fork` inside
    // `partition` fails with `height=0.0`), so a failure is reported and the
    // caller falls back to the raster image. Class diagrams additionally need
    // Graphviz; retry with PlantUML's built-in layout before giving up.
    let text = match run_plantuml_text(flag, &extra_args, &source, false) {
        Ok(text) => text,
        Err(error) => {
            let message = format!("{error:#}");
            let graphviz = message.contains("IllegalStateException")
                || message.contains("Graphviz")
                || message.contains("graphviz")
                || message.contains("Stream closed");
            if graphviz {
                let rewritten = with_smetana_layout(&source);
                match run_plantuml_text(flag, &extra_args, &rewritten, true) {
                    Ok(text) => text,
                    Err(_) => return Err(error),
                }
            } else {
                return Err(error);
            }
        }
    };
    fs::write(&output, &text)
        .with_context(|| format!("cannot cache PlantUML text at {}", output.display()))?;
    Ok(text)
}

/// Force PlantUML's built-in layout (`smetana`). The text exporter otherwise
/// shells out to Graphviz for class diagrams and aborts with
/// `IllegalStateException` when `dot` is missing or broken.
fn with_smetana_layout(source: &str) -> String {
    if source.contains("!pragma layout") {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len() + 24);
    let mut inserted = false;
    for line in source.lines() {
        out.push_str(line);
        out.push('\n');
        if !inserted && line.trim_start().starts_with("@start") {
            out.push_str("!pragma layout smetana\n");
            inserted = true;
        }
    }
    if !inserted {
        out.insert_str(0, "!pragma layout smetana\n");
    }
    out
}

/// Render a diagram to a PNG in the cache and return its path.
///
/// Rendering shells out to the canonical tools:
/// - PlantUML: `plantuml -tpng -pipe` (or `$MD_RS_PLANTUML`)
/// - Mermaid: `mmdc` (or `$MD_RS_MERMAID_CMD`, with `{input}`/`{output}` placeholders)
pub fn render(kind: DiagramKind, source: &str) -> Result<PathBuf> {
    let dir = cache_dir();
    fs::create_dir_all(&dir)
        .with_context(|| format!("cannot create diagram cache {}", dir.display()))?;
    // Renderer options that affect the output must be part of the cache key.
    let extra_args = if kind == DiagramKind::PlantUml {
        plantuml_args()?
    } else {
        Vec::new()
    };
    let cache_source = if kind == DiagramKind::PlantUml {
        format!(
            "args={}\0renderer={}\0{source}",
            extra_args.join("\0"),
            plantuml_identity()
        )
    } else {
        source.to_string()
    };
    let output = dir.join(format!(
        "{}-{}.png",
        kind.label(),
        &cache_key(kind, &cache_source)[..24]
    ));
    if output.is_file() && fs::metadata(&output).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(output);
    }

    static WORK_COUNTER: AtomicU64 = AtomicU64::new(0);
    let work = dir.join(format!(
        ".work-{}-{}-{}",
        std::process::id(),
        WORK_COUNTER.fetch_add(1, Ordering::Relaxed),
        &cache_key(kind, source)[..12]
    ));
    fs::create_dir_all(&work)
        .with_context(|| format!("cannot create temporary directory {}", work.display()))?;

    let result = match kind {
        DiagramKind::PlantUml => render_plantuml(source, &extra_args, &work, &output),
        DiagramKind::Mermaid => render_mermaid(source, &work, &output),
    };
    let _ = fs::remove_dir_all(&work);
    result?;

    if !output.is_file() || fs::metadata(&output).map(|m| m.len() == 0).unwrap_or(true) {
        bail!("renderer produced no output for {}", kind.label());
    }
    Ok(output)
}

fn plantuml_args() -> Result<Vec<String>> {
    match std::env::var("MD_RS_PLANTUML_ARGS") {
        Ok(value) if !value.trim().is_empty() => shell_words::split(&value)
            .with_context(|| format!("cannot parse MD_RS_PLANTUML_ARGS `{value}`")),
        _ => Ok(Vec::new()),
    }
}

fn render_plantuml(source: &str, extra_args: &[String], work: &Path, output: &Path) -> Result<()> {
    let source = ensure_plantuml_wrapper(source);
    let label = plantuml_label();
    let mut command = plantuml_command();
    command
        .args(["-tpng", "-pipe"])
        .args(extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot run `{label}`; install PlantUML or set MD_RS_PLANTUML"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(source.as_bytes())
            .context("cannot write PlantUML source to renderer")?;
    }
    let rendered = child
        .wait_with_output()
        .context("PlantUML renderer failed")?;
    if !rendered.status.success() {
        let stderr = String::from_utf8_lossy(&rendered.stderr);
        let stdout = String::from_utf8_lossy(&rendered.stdout);
        bail!(
            "{}",
            plantuml_failure(rendered.status, &stderr, &stdout, &source)
        );
    }
    if !rendered.stdout.starts_with(b"\x89PNG\r\n\x1a\n") {
        let stderr = String::from_utf8_lossy(&rendered.stderr);
        let stdout = String::from_utf8_lossy(&rendered.stdout);
        bail!(
            "{}",
            plantuml_failure("no PNG produced", &stderr, &stdout, &source)
        );
    }
    write_atomic(work, output, &rendered.stdout)
}

fn process_error_hint(output: &std::process::Output) -> String {
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let line = lines
        .iter()
        .copied()
        .find(|line| line.to_lowercase().contains("error"))
        .or_else(|| lines.last().copied())
        .unwrap_or("no output");
    line.chars().take(300).collect()
}

fn render_mermaid(source: &str, work: &Path, output: &Path) -> Result<()> {
    let input = work.join("diagram.mmd");
    let png = work.join("diagram.png");
    fs::write(&input, source).context("cannot write Mermaid source")?;

    if let Ok(template) = std::env::var("MD_RS_MERMAID_CMD") {
        if template.trim().is_empty() {
            bail!("MD_RS_MERMAID_CMD is empty");
        }
        run_template(&template, &input, &png)?;
    } else if let Some(mmdc) = find_in_path("mmdc") {
        let output = Command::new(mmdc)
            .arg("-i")
            .arg(&input)
            .arg("-o")
            .arg(&png)
            .args(["-b", "transparent", "-q"])
            .output()
            .context("cannot run mmdc")?;
        if !output.status.success() {
            bail!(
                "mermaid-cli (mmdc) failed with {}: {}",
                output.status,
                process_error_hint(&output)
            );
        }
    } else if find_in_path("npx").is_some() {
        if std::env::var_os("MD_RS_MERMAID_NPX").is_none() {
            bail!(
                "mmdc not found. Install @mermaid-js/mermaid-cli, set MD_RS_MERMAID_CMD, \
                 or set MD_RS_MERMAID_NPX=1 to let npx download it on demand"
            );
        }
        let output = Command::new("npx")
            .args(["-y", "@mermaid-js/mermaid-cli", "-i"])
            .arg(&input)
            .arg("-o")
            .arg(&png)
            .args(["-b", "transparent", "-q"])
            .output()
            .context("cannot run npx @mermaid-js/mermaid-cli")?;
        if !output.status.success() {
            bail!(
                "npx @mermaid-js/mermaid-cli failed with {}: {}",
                output.status,
                process_error_hint(&output)
            );
        }
    } else {
        bail!(
            "mermaid rendering needs `mmdc` (npm i -g @mermaid-js/mermaid-cli) \
             or set MD_RS_MERMAID_CMD"
        );
    }

    let bytes = fs::read(&png).context("mermaid renderer produced no PNG")?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        bail!("mermaid renderer output is not a PNG");
    }
    write_atomic(work, output, &bytes)
}

fn run_template(template: &str, input: &Path, output: &Path) -> Result<()> {
    let input_str = input.to_string_lossy();
    let output_str = output.to_string_lossy();
    let words = shell_words::split(template)
        .with_context(|| format!("cannot parse MD_RS_MERMAID_CMD `{template}`"))?;
    let mut parts = words.into_iter().map(|part| {
        part.replace("{input}", &input_str)
            .replace("{output}", &output_str)
    });
    let Some(program) = parts.next() else {
        bail!("MD_RS_MERMAID_CMD is empty");
    };
    let output = Command::new(&program)
        .args(parts)
        .output()
        .with_context(|| format!("cannot run MD_RS_MERMAID_CMD `{template}`"))?;
    if !output.status.success() {
        bail!(
            "MD_RS_MERMAID_CMD failed with {}: {}",
            output.status,
            process_error_hint(&output)
        );
    }
    Ok(())
}

fn write_atomic(work: &Path, output: &Path, bytes: &[u8]) -> Result<()> {
    let temp = work.join("result.png");
    fs::write(&temp, bytes).context("cannot write rendered PNG")?;
    fs::rename(&temp, output)
        .with_context(|| format!("cannot move rendered PNG to {}", output.display()))?;
    Ok(())
}

fn ensure_plantuml_wrapper(source: &str) -> String {
    let trimmed = source.trim();
    let has_start = trimmed.starts_with("@start");
    let has_end = trimmed
        .lines()
        .last()
        .map(|line| line.trim_start().starts_with("@end"))
        .unwrap_or(false);
    if has_start && has_end {
        return format!("{trimmed}\n");
    }
    let mut out = String::new();
    if !has_start {
        out.push_str("@startuml\n");
    }
    out.push_str(trimmed);
    out.push('\n');
    if !has_end {
        out.push_str("@enduml\n");
    }
    out
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

#[allow(dead_code)]
fn unused(_: &dyn std::fmt::Debug) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_mermaid_flowchart_as_text() {
        let text =
            render_mermaid_text("flowchart LR\nA[Start] --> B{Ready?}\nB -->|yes| C[Done]\n")
                .unwrap();
        assert!(text.contains("[Start]"));
        assert!(text.contains("[Ready?]"));
        assert!(text.contains("yes"));
        assert!(text.contains("[Done]"));
    }

    #[test]
    fn mermaid_ascii_rejects_sequence_diagrams() {
        assert!(render_mermaid_text("sequenceDiagram\nA->>B: hi\n").is_err());
    }

    #[test]
    fn cache_keys_are_stable_and_distinct() {
        let a = cache_key(DiagramKind::PlantUml, "A -> B");
        let b = cache_key(DiagramKind::PlantUml, "A -> B");
        let c = cache_key(DiagramKind::Mermaid, "A -> B");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 64);
    }

    #[test]
    fn mermaid_text_uses_builtin_fallback() {
        let text = render_text(DiagramKind::Mermaid, "flowchart LR\nA-->B").unwrap();
        assert!(text.contains("A"));
        assert!(text.contains("B"));
    }

    #[test]
    #[ignore = "requires a recent PlantUML with nwdiag support"]
    fn renders_network_diagram() {
        let path = render(
            DiagramKind::PlantUml,
            "@startnwdiag\nnetwork dmz {\n  web01 [address = \"210.x.x.1\"];\n}\n@endnwdiag",
        )
        .unwrap();
        assert!(path.is_file());
    }

    #[test]
    #[ignore = "requires the plantuml executable"]
    fn renders_plantuml_as_text() {
        let text = render_text(DiagramKind::PlantUml, "Alice -> Bob: hello").unwrap();
        assert!(text.contains("Alice"));
        assert!(text.contains("Bob"));
    }

    #[test]
    fn plantuml_wrapping() {
        assert!(ensure_plantuml_wrapper("A -> B").contains("@startuml"));
        assert!(ensure_plantuml_wrapper("A -> B").contains("@enduml"));
        let wrapped = ensure_plantuml_wrapper("@startuml\nA -> B\n@enduml");
        assert_eq!(wrapped.matches("@startuml").count(), 1);
        assert_eq!(wrapped.matches("@enduml").count(), 1);
    }

    #[test]
    fn unsupported_diagram_message_names_the_type() {
        let message = plantuml_failure(
            "exit status: 200",
            "",
            "  Diagram not supported by this release of PlantUML  ",
            "@startsdl\n@start\n@end",
        );
        assert!(message.contains("@startsdl"), "{message}");
        assert!(message.contains("not supported"), "{message}");
        assert!(message.contains("MD_RS_PLANTUML"), "{message}");
    }

    #[test]
    fn failure_message_keeps_the_real_cause() {
        let message = plantuml_failure(
            "exit status: 200",
            "java.lang.IllegalArgumentException: height=0.0\n\tat net.sourceforge.plantuml.Foo.bar(Foo.java:1)\n",
            "",
            "@startuml\nstart\n@enduml",
        );
        assert!(message.contains("height=0.0"), "{message}");
        assert!(message.contains("@startuml"), "{message}");
        assert!(!message.contains("\tat "), "{message}");
    }

    #[test]
    fn error_line_skips_plantuml_banner() {
        let line = first_error_line("ERROR\n1\njava.lang.RuntimeException: boom\n\tat foo\n");
        assert_eq!(line, "java.lang.RuntimeException: boom");
    }

    #[test]
    fn jvm_crash_message_names_the_component() {
        let stderr = "Exception in thread \"main\" java.lang.IllegalStateException\n\
                      \tat net.sourceforge.plantuml.dot.AbstractGraphviz.createFile3(AbstractGraphviz.java:102)\n\
                      \tat net.sourceforge.plantuml.dot.CucaDiagramTxtMaker.<init>(CucaDiagramTxtMaker.java:130)\n";
        let message = plantuml_failure("exit status: 1", stderr, "", "@startuml\nclass A\n@enduml");
        assert!(message.contains("IllegalStateException"), "{message}");
        assert!(
            message.contains("AbstractGraphviz.createFile3"),
            "{message}"
        );
    }

    #[test]
    fn smetana_retry_inserts_the_pragma_once() {
        let source = "@startuml\nclass A\n@enduml\n";
        let rewritten = with_smetana_layout(source);
        assert!(
            rewritten.starts_with("@startuml\n!pragma layout smetana\nclass A\n"),
            "{rewritten}"
        );
        assert_eq!(rewritten.matches("!pragma layout").count(), 1);

        let custom = "@startuml\n!pragma layout elk\nclass A\n@enduml\n";
        assert_eq!(with_smetana_layout(custom), custom);
    }
}
