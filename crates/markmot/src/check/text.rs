//! The checks of the characters of a page: emphasis, the marks of a merge, a wrong encoding.

use std::sync::LazyLock;

use regex::{Match, Regex};

use super::Report;
use super::catalog::Id;
use super::page::Page;

/// What a wrong encoding leaves: the replacement character, UTF-8 read as Windows-1252, or a
/// control character, but for the one that hides code.
static BROKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\x{FFFD}|[ÂÃ][\x{80}-\x{BF}]|Ã[\x{152}\x{153}\x{160}\x{161}\x{178}\x{17D}\x{17E}\x{192}\x{2C6}\x{2DC}\x{2020}-\x{2022}\x{2030}\x{2039}\x{203A}\x{20AC}\x{2122}]|â€|ï»¿|[\x00-\x08\x0B\x0E-\x19\x1B-\x1F\x7F-\x9F]",
    )
    .expect("a valid pattern")
});
/// The characters Windows-1252 gives the bytes 0x80 to 0x9F, a space for a byte it leaves out.
const WINDOWS_1252: &str = "€ ‚ƒ„…†‡ˆ‰Š‹Œ Ž  ‘’“”•–—˜™š›œ žŸ";
/// The characters a fix quotes at most of the page.
const QUOTED: usize = 60;

/// Check the characters of `page`.
pub(super) fn check(page: &Page, report: &mut Report) {
    merge_marks(page, report);
    broken_characters(page, report);
    for (offset, line) in page.lines_of(&page.prose) {
        for mark in ['*', '_'] {
            emphasis(page, offset, line, mark, report);
        }
    }
}

/// Check that no merge conflict is left. One in raw HTML may be an example.
fn merge_marks(page: &Page, report: &mut Report) {
    for conflict in &page.source.conflicts {
        let offset = page.source.lines[conflict.start].start;
        let above = page.html.partition_point(|block| block.start <= offset);
        if above > 0 && offset < page.html[above - 1].end {
            continue;
        }
        report.add(
            Id::MergeMarks,
            offset,
            format!("a merge conflict is left here, up to line {}", conflict.end),
            "keep one of the two versions, and delete the lines <<<<<<<, ======= and >>>>>>>",
        );
    }
}

/// Check that no line holds characters a wrong encoding damaged: the first of each is reported.
fn broken_characters(page: &Page, report: &mut Report) {
    for range in &page.source.lines {
        let line = &page.visible[range.clone()];
        let Some(found) = BROKEN.find_iter(line).find(|found| is_damage(line, found)) else {
            continue;
        };
        let offset = range.start + found.start();
        let first = found.as_str().chars().next().unwrap_or_default();
        let (message, fix) = if let Some((damaged, meant)) = decoded(&page.source.text[offset..]) {
            (
                format!("{damaged} is {meant} read in a wrong encoding"),
                format!("write {meant}, and look for others in the page"),
            )
        } else if first == '\u{fffd}' {
            (
                "U+FFFD stands for a character that is lost".to_owned(),
                "write the character that was there".to_owned(),
            )
        } else if first.is_control() {
            (
                format!(
                    "the page holds a control character, U+{:04X}",
                    u32::from(first)
                ),
                "delete it: most editors do not show it".to_owned(),
            )
        } else {
            (
                format!("{} was read in a wrong encoding", found.as_str()),
                "write the character that was meant".to_owned(),
            )
        };
        report.add(Id::BrokenCharacters, offset, message, fix);
    }
}

/// Return whether `found`, in `line`, is certain to come from a wrong encoding.
fn is_damage(line: &str, found: &Match) -> bool {
    let before = line[..found.start()].chars().next_back();
    let after = line[found.end()..].chars().next();
    let mut characters = found.as_str().chars();
    match (characters.next(), characters.next()) {
        // One that touches no letter may be the character the page is about.
        (Some('\u{fffd}'), _) => [before, after]
            .into_iter()
            .flatten()
            .any(|beside| beside.is_alphanumeric() || beside == '\u{fffd}'),
        // A word in capitals may end on this letter: `«MAÇÃ»`.
        (Some('Â' | 'Ã'), Some('\u{a0}'..='\u{bf}')) => {
            !before.is_some_and(|before| before.is_uppercase() || before == '«')
        }
        _ => true,
    }
}

/// Return the characters `text` opens on that are the bytes of one read as Windows-1252, and that
/// one; `None` when they are not.
fn decoded(text: &str) -> Option<(String, char)> {
    let first = text.chars().next().and_then(byte_of)?;
    let count = match first {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let damaged: String = text.chars().take(count).collect();
    let bytes: Vec<u8> = damaged.chars().filter_map(byte_of).collect();
    let meant = std::str::from_utf8(&bytes).ok()?.chars().next()?;
    (!meant.is_control() && !meant.is_whitespace()).then_some((damaged, meant))
}

/// Return the byte Windows-1252 gives `character`, `None` when it has none.
fn byte_of(character: char) -> Option<u8> {
    u8::try_from(character).ok().or_else(|| {
        let index = WINDOWS_1252
            .chars()
            .position(|known| known == character && known != ' ')?;
        u8::try_from(0x80 + index).ok()
    })
}

/// A run of `*` or `_` left as text.
struct Run {
    /// Where it starts in the line.
    start: usize,
    /// Where it ends.
    end: usize,
}

/// Check that no two runs of two `mark` in `line`, which starts at `offset`, hold a text with a
/// space at one end. A pair that may be a power or a pattern of paths is left alone.
fn emphasis(page: &Page, offset: usize, line: &str, mark: char, report: &mut Report) {
    if !line.contains(mark) {
        return;
    }
    let mut runs: Vec<Run> = Vec::new();
    for (start, _) in line.match_indices(mark) {
        match runs.last_mut() {
            Some(run) if run.end == start => run.end += 1,
            _ => runs.push(Run {
                start,
                end: start + 1,
            }),
        }
    }
    let mut index = 0;
    while let [open, close, ..] = &runs[index..] {
        index += 1;
        let inside = &line[open.end..close.start];
        let words = inside.trim();
        if open.end - open.start != 2
            || close.end - close.start != 2
            || words.len() == inside.len()
            || words.chars().filter(|word| word.is_alphabetic()).count() < 2
        {
            continue;
        }
        let before = line[..open.start].chars().next_back();
        let opens = before.is_none_or(|before| {
            before.is_whitespace() || matches!(before, '(' | '[' | '"' | '\'' | '«' | '“')
        });
        let after = line[close.end..].chars().next();
        let closes = after.is_none_or(|after| {
            after.is_whitespace()
                || matches!(
                    after,
                    '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '"' | '\'' | '»' | '”'
                )
        });
        // With a space at both ends, `**` is a mark at the start of a line only, and `__` may be a
        // blank to fill in anywhere.
        let spaced =
            inside.starts_with(char::is_whitespace) && inside.ends_with(char::is_whitespace);
        let opens_line = line[..open.start].trim_start_matches([' ', '>']).is_empty();
        if !opens || !closes || (spaced && (mark == '_' || !opens_line)) {
            continue;
        }
        index += 1;
        let marks = &line[open.start..open.end];
        let typed = page.source.text[offset + open.end..offset + close.start].trim();
        let mut fix = format!("write {marks}{typed}{marks}");
        if typed.chars().count() > QUOTED || typed.contains(mark) {
            fix = format!("delete the spaces between the {marks} and the text");
        }
        report.add(
            Id::EmphasisSpaces,
            offset + open.start,
            format!("a space inside the {marks} keeps this text from being in bold"),
            fix,
        );
    }
}
