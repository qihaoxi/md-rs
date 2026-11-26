use std::io::{self, Write};
use std::process::{Command, Stdio};

use anyhow::{Result, bail};

/// Copy text to the system clipboard.
///
/// Tries a local clipboard tool (`wl-copy`, `xclip`, `xsel`) and also emits an
/// OSC 52 sequence, which works in many terminals and through tmux/SSH.
pub fn copy(text: &str) -> Result<()> {
    let mut copied = false;

    if let Some((program, args)) = local_tool()
        && let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        copied = child.wait().map(|status| status.success()).unwrap_or(false);
    }

    // OSC 52: fallback for tmux/SSH and terminals without a local clipboard tool.
    // Some terminals limit the payload; skip very large selections.
    if text.len() <= 200_000 {
        let encoded = base64_encode(text.as_bytes());
        let mut stdout = io::stdout();
        if write!(stdout, "\x1b]52;c;{encoded}\x07").is_ok() && stdout.flush().is_ok() {
            copied = true;
        }
    }

    if copied {
        Ok(())
    } else {
        bail!("no clipboard tool or OSC 52 support available")
    }
}

fn local_tool() -> Option<(&'static str, &'static [&'static str])> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && in_path("wl-copy") {
        return Some(("wl-copy", &[][..]));
    }
    if std::env::var_os("DISPLAY").is_some() {
        if in_path("xclip") {
            return Some(("xclip", &["-selection", "clipboard", "-in"][..]));
        }
        if in_path("xsel") {
            return Some(("xsel", &["--clipboard", "--input"][..]));
        }
    }
    None
}

fn in_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| dir.join(name).is_file())
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let value = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((value >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((value >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((value >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(value & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64_encode;

    #[test]
    fn base64_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode("你好".as_bytes()), "5L2g5aW9");
    }
}
