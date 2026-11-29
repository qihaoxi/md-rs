mod ansi;
mod app;
mod cache;
mod cli;
mod clipboard;
mod config;
mod diagrams;
mod doc;
mod git;
mod highlight;
mod html;
mod images;
mod keymap;
mod layout;
mod links;
mod markdown;
mod math;
mod mdbook;
mod picker;
mod recent;
mod remote;
mod state;
mod theme;
mod tree;
mod ui;

/// Entry point shared by the `md-rs` and `md-rs-bundled-plantuml` binaries.
pub fn run() {
    if let Err(error) = cli::run() {
        if is_broken_pipe(&error) {
            return;
        }
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

fn is_broken_pipe(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::BrokenPipe)
    })
}
