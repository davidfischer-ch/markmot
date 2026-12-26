//! The places in the text of a page, as the editor counts them.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::{BYTE_ORDER_MARK, Finding};

/// The bytes of a line the end of a mistake is looked for in.
const LONGEST: usize = 1 << 10;

/// What the editor counts the characters of a line in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Encoding {
    /// Bytes of UTF-8.
    Utf8,
    /// Units of UTF-16, which every editor supports.
    #[default]
    Utf16,
}

impl Encoding {
    /// Return the encoding to use with an editor that takes those named `offered`.
    pub(super) fn among<'a>(mut offered: impl Iterator<Item = &'a str>) -> Self {
        if offered.any(|name| name == Self::Utf8.name()) {
            Self::Utf8
        } else {
            Self::Utf16
        }
    }

    /// Return its name in the protocol.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Utf16 => "utf-16",
        }
    }

    /// Return the length of `text`.
    pub(super) fn length(self, text: &str) -> usize {
        match self {
            Self::Utf8 => text.len(),
            Self::Utf16 => text.encode_utf16().count(),
        }
    }
}

/// A place in a page.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Position {
    /// The line, counted from 0.
    pub(super) line: usize,
    /// What stands before it on the line, in the encoding of the editor.
    pub(super) character: usize,
}

/// The place of a part of a page.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Span {
    /// Where it starts.
    pub(super) start: Position,
    /// Where it ends.
    pub(super) end: Position,
}

impl Span {
    /// Return whether the two parts have a place in common, their ends included.
    pub(super) fn touches(self, other: Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

/// Return the lines of `text`, each with its ending: a line feed, a carriage return, or both.
pub(super) fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(end) = rest.find(['\n', '\r']) {
        let ending = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1
        };
        let (line, below) = rest.split_at(end + ending);
        lines.push(line);
        rest = below;
    }
    if !rest.is_empty() {
        lines.push(rest);
    }
    lines
}

/// Return `line` without its ending.
pub(super) fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// Return the place of each of `findings`, the mistakes of the page `text`, counted in `encoding`.
///
/// A finding counts its column in characters, and leaves out a byte order mark, which is a
/// character of the page to the editor that sends it.
pub(super) fn spans(text: &str, findings: &[Finding], encoding: Encoding) -> Vec<Span> {
    let lines = lines(text);
    // The last place counted: its line, its column, its offset in the line and its position. A line
    // that holds many is counted once.
    let (mut line, mut column, mut at, mut character) = (usize::MAX, 0, 0, 0);
    let mut spans = Vec::with_capacity(findings.len());
    for finding in findings {
        let own = finding.line - 1;
        let typed = lines.get(own).map_or("", |line| content(line));
        if own != line || finding.column < column {
            let mark = if own == 0 && typed.starts_with(BYTE_ORDER_MARK) {
                BYTE_ORDER_MARK.len_utf8()
            } else {
                0
            };
            (line, column, at) = (own, 1, mark);
            character = encoding.length(&typed[..mark]);
        }
        let passed = typed[at..]
            .char_indices()
            .nth(finding.column - column)
            .map_or(typed.len() - at, |(offset, _)| offset);
        character += encoding.length(&typed[at..at + passed]);
        (column, at) = (finding.column, at + passed);
        let marked = &typed[at..][marked(&typed[at..], finding.check.name)];
        let position = |character| Position { line, character };
        spans.push(Span {
            start: position(character),
            end: position(character + encoding.length(marked)),
        });
    }
    spans
}

/// Return the part to underline of `rest`, what a line holds from the mistake the check `check`
/// found: the link, the image, the code, the comment or the word that starts there, else the rest
/// of the line.
fn marked(rest: &str, check: &str) -> Range<usize> {
    let rest = &rest[..rest.floor_char_boundary(LONGEST)];
    let whole = rest.trim_end().len();
    let up_to = |end: Option<usize>| 0..end.unwrap_or(whole);
    let word = rest.find(char::is_whitespace);
    let first = rest.chars().next().unwrap_or(' ');
    match first {
        _ if check == "broken-characters" => up_to(word),
        '[' | '(' | '!' => up_to(bracketed(rest)),
        '*' | '_' | '`' => {
            let run = rest.len() - rest.trim_start_matches(first).len();
            up_to(rest[run..].find(&rest[..run]).map(|end| run + end + run))
        }
        '<' if rest.starts_with("<!--") => up_to(rest.find("-->").map(|end| end + 3)),
        'h' if rest.starts_with("http://") || rest.starts_with("https://") => {
            let address = &rest[..word.unwrap_or(whole)];
            0..address
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')'])
                .len()
        }
        _ => 0..whole,
    }
}

/// Return the end of the pairs of brackets, each right after the other, that `text` starts with,
/// as a link and an image do, `None` when one is not closed.
fn bracketed(text: &str) -> Option<usize> {
    let mut end = usize::from(text.starts_with('!'));
    loop {
        let (open, close) = match text[end..].chars().next() {
            Some('[') => ('[', ']'),
            Some('(') => ('(', ')'),
            _ => return (end > 1).then_some(end),
        };
        let mut depth = 0_usize;
        let mut is_escaped = false;
        let closed = text[end..].char_indices().find(|&(_, character)| {
            if is_escaped {
                is_escaped = false;
            } else if character == '\\' {
                is_escaped = true;
            } else if character == open {
                depth += 1;
            } else if character == close {
                depth -= 1;
            }
            depth == 0
        });
        end += closed?.0 + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Checks, Flavor, check};

    /// Return the text of the span of each mistake of `text`, and where it starts, in `encoding`.
    fn found(text: &str, encoding: Encoding) -> Vec<(String, usize, usize)> {
        let findings = check(text, &Checks::default(), &Flavor::default());
        let lines = lines(text);
        spans(text, &findings, encoding)
            .iter()
            .map(|span| {
                assert_eq!(span.start.line, span.end.line);
                // The places are counted here one character after the other.
                let line = content(lines[span.start.line]);
                let mut count = 0;
                let mut underlined = String::new();
                for character in line.chars() {
                    if (span.start.character..span.end.character).contains(&count) {
                        underlined.push(character);
                    }
                    count += match encoding {
                        Encoding::Utf8 => character.len_utf8(),
                        Encoding::Utf16 => character.len_utf16(),
                    };
                }
                (underlined, span.start.line, span.start.character)
            })
            .collect()
    }

    #[test]
    fn a_mistake_is_placed_in_the_unit_of_the_editor() {
        for (text, line, utf8, utf16) in [
            ("![](a.png)\n", 0, 0, 0),
            ("é 🎉 ![](a.png) b\n", 0, 8, 5),
            ("a\r\n\r\nb\t🎉 ![](a.png)\r\n", 2, 7, 5),
            ("\u{feff}![](a.png)", 0, 3, 1),
            ("\u{feff}a\n\né ![](a.png)", 2, 3, 2),
            ("a\r\rb 👩‍👧 ![](a.png)\r", 2, 14, 8),
        ] {
            let expected = |character| vec![("![](a.png)".to_owned(), line, character)];
            assert_eq!(found(text, Encoding::Utf8), expected(utf8), "{text:?}");
            assert_eq!(found(text, Encoding::Utf16), expected(utf16), "{text:?}");
        }
    }

    #[test]
    fn several_mistakes_of_a_line_are_placed_apart() {
        let text = "🎉 ![](a.png), é [b]() and ![](c.png)\n";
        let expected = [("![](a.png)", 3), ("[b]()", 17), ("![](c.png)", 27)];
        let expected = expected.map(|(text, character)| (text.to_owned(), 0, character));
        assert_eq!(found(text, Encoding::Utf16), expected);
    }

    #[test]
    fn a_mistake_is_underlined_up_to_its_end() {
        for (rest, check, expected) in [
            ("[a](b) c", "link-anchor", "[a](b)"),
            (
                "[a [b] \\] c](d(e)) f",
                "link-anchor",
                "[a [b] \\] c](d(e))",
            ),
            ("(a)[b], c", "link-reversed", "(a)[b]"),
            ("![ ][a] b", "image-description", "![ ][a]"),
            ("[a *b* c  ", "reference-missing", "[a *b* c"),
            ("[^1]: ", "footnote-empty", "[^1]"),
            ("**a **, b", "emphasis-spaces", "**a **"),
            ("** a b", "emphasis-spaces", "** a b"),
            ("```sh", "fence-unclosed", "```sh"),
            ("<!-- a --> b", "ignore-unknown", "<!-- a -->"),
            ("<!-- a", "comment-unclosed", "<!-- a"),
            (
                "https://example.org/a. B",
                "bare-address",
                "https://example.org/a",
            ),
            ("## A b  ", "heading-level", "## A b"),
            ("Ã© est", "broken-characters", "Ã©"),
            ("! a", "first-title", "! a"),
            ("", "first-title", ""),
        ] {
            assert_eq!(&rest[marked(rest, check)], expected, "{rest}");
        }
    }

    #[test]
    fn a_line_ends_as_the_protocol_ends_it() {
        assert_eq!(lines("a\r\nb\rc\n\nd"), ["a\r\n", "b\r", "c\n", "\n", "d"]);
        assert_eq!(lines("a\n"), ["a\n"]);
        assert_eq!(lines(""), Vec::<&str>::new());
    }
}
