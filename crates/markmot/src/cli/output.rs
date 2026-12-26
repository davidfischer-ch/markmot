//! What the command writes.

use std::io::{self, Write};

/// What became of the program reading the standard output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reader {
    /// It took the whole text.
    Listening,
    /// It closed the output before the end, as `head` does once it has its lines.
    Gone,
}

/// Write `text`, all a run prints, to the standard output. A reader gone before the end is no
/// error.
pub(super) fn show(text: &str) -> Result<Reader, String> {
    match write(text) {
        Ok(()) => Ok(Reader::Listening),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(Reader::Gone),
        Err(error) => Err(unwritten(&error)),
    }
}

/// Write `text`, a part of what a run prints, to the standard output. A reader gone ends the run.
pub(super) fn print(text: &str) -> Result<(), String> {
    write(text).map_err(|error| unwritten(&error))
}

/// Return whether a terminal obeys `character` instead of showing it: a control character, or a
/// mark that turns the direction of the text.
pub(super) fn is_obeyed(character: char) -> bool {
    character.is_control() || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Return `text`, a name or a message, the characters a terminal would obey escaped.
pub(super) fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if is_obeyed(character) {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

/// Write `message` to the standard error, on a line of its own.
pub(super) fn warn(message: &str) {
    // Nothing is left to report on once the standard error is closed.
    let _ = writeln!(io::stderr(), "markmot: {}", escaped(message));
}

/// Write `lines`, whose control characters are escaped, to the standard error as they are.
pub(super) fn write_lines(lines: &str) {
    // Nothing is left to report on once the standard error is closed.
    let _ = writeln!(io::stderr(), "{lines}");
}

/// Return the first characters of `text`, `limit` at most, the last one a `…` when some are left out.
pub(super) fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// Return `count` with `noun` after it, in the plural unless there is one.
pub(super) fn counted(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        _ => format!("{count} {noun}s"),
    }
}

/// Write `text` to the standard output at once.
fn write(text: &str) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(text.as_bytes())?;
    output.flush()
}

/// Return the message of the standard output that `error` keeps from being written.
fn unwritten(error: &io::Error) -> String {
    format!("standard output: {error}")
}
