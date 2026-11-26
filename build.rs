use std::path::Path;

fn main() {
    println!("cargo:rerun-if-env-changed=MD_RS_BUNDLED_PLANTUML");
    if std::env::var_os("CARGO_FEATURE_BUNDLED_PLANTUML").is_none() {
        return;
    }
    let path = std::env::var("MD_RS_BUNDLED_PLANTUML").expect(
        "bundled-plantuml is enabled; set MD_RS_BUNDLED_PLANTUML to a PlantUML jar or native executable",
    );
    assert!(
        Path::new(&path).is_file(),
        "MD_RS_BUNDLED_PLANTUML does not point to a file: {path}"
    );
    println!("cargo:rerun-if-changed={path}");
    println!("cargo:rustc-env=MD_RS_BUNDLED_PLANTUML_PATH={path}");
}
