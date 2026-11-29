use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Parser;
use sha2::{Digest, Sha256};

#[derive(Debug, Parser)]
#[command(about = "Copy built musl binaries into dist/ and refresh SHA256SUMS")]
struct Args {
    /// Target triple that was built (matches the cargo alias).
    #[arg(long, default_value = "x86_64-unknown-linux-musl")]
    target: String,

    /// Output directory, defaults to <manifest>/dist.
    #[arg(long, value_name = "DIR")]
    dist: Option<PathBuf>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = Args::parse();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let release = target_dir.join(&args.target).join("release");
    let dist = args.dist.unwrap_or_else(|| root.join("dist"));
    fs::create_dir_all(&dist).with_context(|| format!("cannot create {}", dist.display()))?;

    let artifacts = [
        ("md-rs", format!("md-rs-{}", args.target)),
        (
            "md-rs-bundled-plantuml",
            format!("md-rs-{}-bundled-plantuml", args.target),
        ),
    ];
    let mut sums = Vec::new();
    for (source, name) in artifacts {
        let from = release.join(source);
        if !from.is_file() {
            bail!(
                "missing {}; run `cargo musl` / `cargo musl-bundled` first",
                from.display()
            );
        }
        let to = dist.join(&name);
        // Rename into place: a running binary may keep the old file busy on
        // Linux, while replacing the directory entry is always allowed.
        let temporary = dist.join(format!(".{name}.tmp"));
        let _ = fs::remove_file(&temporary);
        fs::copy(&from, &temporary)
            .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&temporary)?.permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&temporary, permissions)?;
        }
        fs::rename(&temporary, &to).with_context(|| format!("cannot install {}", to.display()))?;
        let bytes = fs::read(&to).with_context(|| format!("cannot read {}", to.display()))?;
        sums.push(format!("{}  {name}", hex(&Sha256::digest(&bytes))));
    }

    let checksums = format!("{}\n", sums.join("\n"));
    fs::write(dist.join("SHA256SUMS"), &checksums)
        .with_context(|| format!("cannot write {}", dist.join("SHA256SUMS").display()))?;
    update_readme(&dist.join("README.md"), &sums)?;
    println!("packaged {} artifacts into {}", sums.len(), dist.display());
    print!("{checksums}");
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn update_readme(path: &Path, sums: &[String]) -> Result<()> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(());
    };
    const MARKER: &str = "## SHA256\n\n```text\n";
    let Some(start) = text.find(MARKER) else {
        return Ok(());
    };
    let content = start + MARKER.len();
    let Some(end) = text[content..].find("```") else {
        return Ok(());
    };
    let updated = format!(
        "{}{}\n{}",
        &text[..content],
        sums.join("\n"),
        &text[content + end..]
    );
    fs::write(path, updated).with_context(|| format!("cannot update {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn hex_matches_known_digest() {
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn updates_only_the_sha256_block() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("md-rs-dist-readme-{stamp}.md"));
        fs::write(
            &path,
            "intro\n\n## SHA256\n\n```text\nold-hash  old-file\n```\n\ntail\n",
        )
        .unwrap();
        update_readme(&path, &["new-hash  new-file".to_string()]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("intro\n\n## SHA256\n\n```text\nnew-hash  new-file\n```\n\ntail\n")
        );
        let _ = fs::remove_file(path);
    }
}
