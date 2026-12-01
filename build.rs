use std::path::PathBuf;

fn main() {
    for variable in [
        "MD_RS_BUNDLED_PLANTUML",
        "MD_RS_PLANTUML_JAR",
        "MD_RS_CACHE_DIR",
        "XDG_CACHE_HOME",
        "HOME",
        "USERPROFILE",
    ] {
        println!("cargo:rerun-if-env-changed={variable}");
    }
    if std::env::var_os("CARGO_FEATURE_BUNDLED_PLANTUML").is_none() {
        return;
    }
    let path = bundled_asset().unwrap_or_else(|| {
        panic!(
            "bundled-plantuml is enabled but no PlantUML asset was found.\n\
             Commit the jar at assets/plantuml.jar (the default),\n\
             or set MD_RS_BUNDLED_PLANTUML=/path/to/plantuml.jar (or a native executable),\n\
             or place plantuml.jar / plantuml-*.jar in the project root,\n\
             or place a jar at ~/.cache/md-rs/tools/plantuml.jar.\n\
             For the packaged alias run:\n\
             MD_RS_BUNDLED_PLANTUML=/path/to/plantuml.jar cargo musl-bundled"
        )
    });
    assert!(
        path.is_file(),
        "bundled PlantUML asset does not point to a file: {}",
        path.display()
    );
    println!("cargo:rerun-if-changed={}", path.display());
    println!(
        "cargo:rustc-env=MD_RS_BUNDLED_PLANTUML_PATH={}",
        path.display()
    );
}

fn bundled_asset() -> Option<PathBuf> {
    for variable in ["MD_RS_BUNDLED_PLANTUML", "MD_RS_PLANTUML_JAR"] {
        if let Some(value) = std::env::var_os(variable)
            && !value.is_empty()
        {
            return Some(PathBuf::from(value));
        }
    }
    if let Some(path) = project_asset() {
        return Some(path);
    }
    if let Some(root) = std::env::var_os("MD_RS_CACHE_DIR") {
        let path = PathBuf::from(root).join("tools").join("plantuml.jar");
        if path.is_file() {
            return Some(path);
        }
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".cache"))
        })?;
    let path = cache.join("md-rs").join("tools").join("plantuml.jar");
    path.is_file().then_some(path)
}

/// A jar shipped next to the sources. `assets/plantuml.jar` is committed and
/// is the default bundle; the other locations let a local build override it.
fn project_asset() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR")?);
    for candidate in ["assets/plantuml.jar", "plantuml.jar", "tools/plantuml.jar"] {
        let path = root.join(candidate);
        println!("cargo:rerun-if-changed={}", path.display());
        if path.is_file() {
            return Some(path);
        }
    }
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&root)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("plantuml-") && name.ends_with(".jar"))
        })
        .collect();
    versions.sort();
    versions.pop()
}
