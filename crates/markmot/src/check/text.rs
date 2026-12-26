//! The checks of the characters of a page: emphasis, the marks of a merge, a wrong encoding.

use std::sync::LazyLock;

use regex::{Match, Regex};

use super::Report;
use super::catalog::Id;
use super::page::Page;
use super::words::is_spaceless;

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
/// The characters that nobody sees, and the name of each.
const INVISIBLE: [(char, &str); 18] = [
    ('\u{ad}', "a soft hyphen"),
    ('\u{61c}', "a direction mark"),
    ('\u{200b}', "a zero width space"),
    ('\u{200c}', "a zero width non-joiner"),
    ('\u{200d}', "a zero width joiner"),
    ('\u{200e}', "a direction mark"),
    ('\u{200f}', "a direction mark"),
    ('\u{202a}', "a direction mark"),
    ('\u{202b}', "a direction mark"),
    ('\u{202c}', "a direction mark"),
    ('\u{202d}', "a direction mark"),
    ('\u{202e}', "a direction mark"),
    ('\u{2060}', "a word joiner"),
    ('\u{2066}', "a direction mark"),
    ('\u{2067}', "a direction mark"),
    ('\u{2068}', "a direction mark"),
    ('\u{2069}', "a direction mark"),
    ('\u{feff}', "a byte order mark"),
];
/// The invisible characters read at most beside one, for the characters that a reader sees.
const BESIDE: usize = 4;
/// The letters a page has at least for the share of its bold to be counted.
const BOLD_FROM: usize = 300;
/// The share of these letters, in percent, that may be in bold.
const BOLD_SHARE: usize = 25;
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
    invisible(page, report);
    bold(page, report);
}

/// Check that no line holds a character that nobody sees, but for those that an emoji or a script
/// needs: the first of each line is reported.
fn invisible(page: &Page, report: &mut Report) {
    if !report.checks.runs(Id::InvisibleCharacters, page.flavor) {
        return;
    }
    for range in &page.source.lines {
        let line = &page.visible[range.clone()];
        if line.is_ascii() {
            continue;
        }
        let turned = line.chars().any(is_right_to_left);
        let found = line.char_indices().find_map(|(at, character)| {
            let (_, name) = INVISIBLE.iter().find(|(known, _)| *known == character)?;
            let needed = is_needed(line, at, character, turned);
            (!needed).then_some((at, character, name))
        });
        let Some((at, character, name)) = found else {
            continue;
        };
        report.add(
            Id::InvisibleCharacters,
            range.start + at,
            format!(
                "nobody sees the character that is here: U+{:04X}, {name}",
                u32::from(character)
            ),
            format!(
                "delete it, or write &#x{:X}; if the page needs it",
                u32::from(character)
            ),
        );
    }
}

/// Return whether nobody sees `character`.
pub(super) fn is_invisible(character: char) -> bool {
    INVISIBLE.iter().any(|(known, _)| *known == character)
}

/// Return whether the page needs `character`, an invisible one at `at` in `line`: `turned` when the
/// line holds a text read from right to left.
fn is_needed(line: &str, at: usize, character: char, turned: bool) -> bool {
    let is_seen = |character: &char| !is_invisible(*character);
    let before = line[..at].chars().rev().take(BESIDE).find(is_seen);
    let after = line[at..].chars().take(BESIDE).find(is_seen);
    let beside = || before.into_iter().chain(after);
    let joins = beside().any(is_joining);
    match character {
        '\u{200c}' | '\u{200d}' if joins => true,
        // An emoji is a picture, a color of skin or a sign made one by U+FE0F.
        '\u{200d}' => before.is_some_and(is_picture) && after.is_some_and(is_picture),
        // It shows where a line may end in a language without spaces, and parts the marks of a bold
        // text from the next word. `@name` calls nobody with one.
        '\u{200b}' | '\u{200c}' | '\u{2060}' => {
            joins || beside().any(is_spaceless) || matches!(before, Some('@' | '#'))
        }
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
            turned
        }
        _ => false,
    }
}

/// Return whether `character` is of a script whose letters change when they join, or which writes
/// no space between its words.
fn is_joining(character: char) -> bool {
    is_right_to_left(character)
        || matches!(character, '\u{900}'..='\u{109f}' | '\u{1780}'..='\u{18af}'
            | '\u{1950}'..='\u{1cff}' | '\u{a840}'..='\u{abff}' | '\u{11000}'..='\u{11fff}')
}

/// Return whether `character` is of a script read from right to left.
fn is_right_to_left(character: char) -> bool {
    matches!(character, '\u{590}'..='\u{60b}' | '\u{60d}'..='\u{61b}' | '\u{61d}'..='\u{8ff}'
        | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' | '\u{10800}'..='\u{10fff}'
        | '\u{1e800}'..='\u{1efff}')
}

/// Return whether `character` is an emoji, or what follows one.
fn is_picture(character: char) -> bool {
    matches!(character, '\u{fe0f}' | '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}

/// Check that the page has not too much bold.
fn bold(page: &Page, report: &mut Report) {
    if !report.checks.runs(Id::BoldAmount, page.flavor) {
        return;
    }
    let (mut letters, mut bold) = (0_usize, 0_usize);
    // Where the texts in bold read so far end: one may be in another.
    let mut bolds = page.bolds.iter().peekable();
    let mut end = 0;
    for paragraph in &page.paragraphs {
        for (at, character) in page.words[paragraph.span.clone()].char_indices() {
            if !character.is_alphanumeric() {
                continue;
            }
            let at = paragraph.span.start + at;
            while let Some(next) = bolds.next_if(|next| next.start <= at) {
                end = end.max(next.end);
            }
            letters += 1;
            bold += usize::from(at < end);
        }
    }
    // The share is shown in whole numbers: it must be over the limit when shown.
    if letters < BOLD_FROM || bold * 100 / letters <= BOLD_SHARE {
        return;
    }
    let first = page.bolds.first().expect("a letter of the page is in bold");
    report.add(
        Id::BoldAmount,
        first.start,
        format!(
            "{} % of the text of the page is in bold",
            bold * 100 / letters
        ),
        "keep the bold for the few words that a reader must not miss",
    );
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
