use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use ratatui_image::FontSize;
use ratatui_image::picker::cap_parser::{Parser, QueryStdioOptions, Response};
use ratatui_image::picker::{Picker, ProtocolType};

/// How long to wait for the terminal to answer the capability query.
///
/// The query runs once at startup and is synchronous on purpose.  The library
/// helper (`Picker::from_query_stdio`) reads stdin on a detached thread; if the
/// terminal never answers, that thread stays blocked on stdin and eats the
/// user's first mouse/keyboard events.  Reading here with a deadline keeps the
/// event stream intact.
const QUERY_TIMEOUT: Duration = Duration::from_millis(700);

pub fn detect() -> Picker {
    match query() {
        Some((protocol, font_size)) => {
            #[allow(deprecated)]
            let mut picker = Picker::from_fontsize(
                font_size
                    .or_else(font_size_fallback)
                    .unwrap_or(FontSize::new(10, 20)),
            );
            if let Some(protocol) = protocol {
                picker.set_protocol_type(protocol);
            }
            picker
        }
        None => Picker::halfblocks(),
    }
}

fn query() -> Option<(Option<ProtocolType>, Option<FontSize>)> {
    let is_tmux = Picker::halfblocks().tmux_detected();
    let query = Parser::query(is_tmux, QueryStdioOptions::default());
    let mut stdout = io::stdout();
    stdout.write_all(query.as_bytes()).ok()?;
    stdout.flush().ok()?;

    let mut parser = Parser::new();
    let mut responses = Vec::new();
    let deadline = Instant::now() + QUERY_TIMEOUT;
    let mut stdin = io::stdin();
    let mut buffer = [0u8; 128];

    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if !readable(remaining) {
            break;
        }
        let read = stdin.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        let mut parsed = Vec::new();
        for byte in &buffer[..read] {
            parsed.append(&mut parser.push(char::from(*byte)));
        }
        let finished = parsed
            .iter()
            .any(|response| matches!(response, Response::Status));
        responses.append(&mut parsed);
        if finished {
            break;
        }
    }

    interpret(responses)
}

fn interpret(responses: Vec<Response>) -> Option<(Option<ProtocolType>, Option<FontSize>)> {
    if responses.is_empty() {
        return None;
    }
    let mut protocol = None;
    let mut font_size = None;
    for response in responses {
        match response {
            Response::Kitty => protocol = Some(ProtocolType::Kitty),
            Response::Sixel if protocol.is_none() => protocol = Some(ProtocolType::Sixel),
            Response::CellSize(Some((width, height))) => {
                font_size = Some(FontSize::new(width, height));
            }
            _ => {}
        }
    }
    Some((protocol, font_size))
}

fn font_size_fallback() -> Option<FontSize> {
    let size = crossterm::terminal::window_size().ok()?;
    if size.width == 0 || size.height == 0 || size.columns == 0 || size.rows == 0 {
        return None;
    }
    let width = size.width / size.columns;
    let height = size.height / size.rows;
    (width > 0 && height > 0).then(|| FontSize::new(width, height))
}

#[cfg(unix)]
fn readable(timeout: Duration) -> bool {
    let mut poll_fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = timeout.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY: `poll_fd` is a single valid pollfd for the duration of the call.
    unsafe { libc::poll(&mut poll_fd, 1, millis) > 0 }
}

#[cfg(not(unix))]
fn readable(_timeout: Duration) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protocol(responses: Vec<Response>) -> Option<ProtocolType> {
        interpret(responses).and_then(|(protocol, _)| protocol)
    }

    #[test]
    fn interprets_kitty_and_sixel() {
        assert_eq!(protocol(vec![Response::Kitty]), Some(ProtocolType::Kitty));
        assert_eq!(protocol(vec![Response::Sixel]), Some(ProtocolType::Sixel));
    }

    #[test]
    fn kitty_wins_when_sixel_also_reported() {
        assert_eq!(
            protocol(vec![Response::Sixel, Response::Kitty]),
            Some(ProtocolType::Kitty)
        );
    }

    #[test]
    fn interprets_cell_size() {
        let (protocol, font_size) = interpret(vec![Response::CellSize(Some((8, 16)))]).unwrap();
        assert_eq!(protocol, None);
        let font_size = font_size.unwrap();
        assert_eq!((font_size.width, font_size.height), (8, 16));
    }

    #[test]
    fn empty_responses_mean_no_detection() {
        assert!(interpret(Vec::new()).is_none());
    }
}
