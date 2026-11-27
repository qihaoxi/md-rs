#[cfg(not(feature = "bundled-plantuml"))]
compile_error!("md-rs-bundled-plantuml requires the bundled-plantuml feature");

fn main() {
    md_rs::run();
}
