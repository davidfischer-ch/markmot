//! The edits that turn a text into another.

use std::time::{Duration, Instant};

use serde::Serialize;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

use super::text::{Encoding, Position, Span, lines};

/// How long the smallest edits are looked for. Past it, the edits are larger, and still right.
const PATIENCE: Duration = Duration::from_millis(500);

/// A part of a page to replace.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Edit {
    /// Its place in the page before any edit.
    pub(super) range: Span,
    /// The text to put there.
    pub(super) new_text: String,
}

/// Return the edits that turn `before` into `after`, in order, their places counted in `encoding`.
/// Each replaces a few words or spaces: a cursor beside it stays on its word.
pub(super) fn edits(before: &str, after: &str, encoding: Encoding) -> Vec<Edit> {
    let deadline = Some(Instant::now() + PATIENCE);
    let compare = |old: &[&str], new: &[&str]| {
        capture_diff_slices_deadline(Algorithm::Myers, old, new, deadline)
    };
    let (old, new) = (lines(before), lines(after));
    let mut position = Position::default();
    let mut edits = Vec::new();
    for change in compare(&old, &new) {
        let (old, new) = (&old[change.old_range()], &new[change.new_range()]);
        let old: Vec<&str> = old.iter().flat_map(|line| tokens(line)).collect();
        if matches!(change, DiffOp::Equal { .. }) {
            position = past(position, &old, encoding);
            continue;
        }
        let new: Vec<&str> = new.iter().flat_map(|line| tokens(line)).collect();
        for change in compare(&old, &new) {
            let start = position;
            position = past(position, &old[change.old_range()], encoding);
            if !matches!(change, DiffOp::Equal { .. }) {
                edits.push(Edit {
                    range: Span {
                        start,
                        end: position,
                    },
                    new_text: new[change.new_range()].concat(),
                });
            }
        }
    }
    edits
}

/// Return the words, the runs of spaces and the ending of `line`. No edit cuts one of them: no
/// position stands inside the two characters of an ending.
fn tokens(line: &str) -> Vec<&str> {
    let kind = |byte: u8| match byte {
        b'\n' | b'\r' => 0,
        b' ' | b'\t' => 1,
        _ => 2,
    };
    let mut rest = line;
    let mut tokens = Vec::new();
    while let Some(&first) = rest.as_bytes().first() {
        let end = rest.bytes().position(|byte| kind(byte) != kind(first));
        let (token, others) = rest.split_at(end.unwrap_or(rest.len()));
        tokens.push(token);
        rest = others;
    }
    tokens
}

/// Return the position past `tokens`, which start at `position`.
fn past(mut position: Position, tokens: &[&str], encoding: Encoding) -> Position {
    for token in tokens {
        if token.starts_with(['\n', '\r']) {
            position.line += 1;
            position.character = 0;
        } else {
            position.character += encoding.length(token);
        }
    }
    position
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line and a character.
    type Place = (usize, usize);

    /// Return the start, the end and the text of each edit that turns `before` into `after`.
    fn found(before: &str, after: &str) -> Vec<(Place, Place, String)> {
        edits(before, after, Encoding::Utf16)
            .into_iter()
            .map(|Edit { range, new_text }| {
                let place = |position: Position| (position.line, position.character);
                (place(range.start), place(range.end), new_text)
            })
            .collect()
    }

    #[test]
    fn an_edit_replaces_what_changes_alone() {
        assert_eq!(found("a\nb\n", "a\nb\n"), []);
        assert_eq!(
            found("same\n🎉 a   b\r\nc d\r\n", "same\n🎉 a b\r\nc\r\nd\r\n"),
            [
                ((1, 4), (1, 7), " ".to_owned()),
                ((2, 1), (2, 2), "\r\n".to_owned()),
            ]
        );
        assert_eq!(found("a", "a\n"), [((0, 1), (0, 1), "\n".to_owned())]);
        assert_eq!(found("", "a\n"), [((0, 0), (0, 0), "a\n".to_owned())]);
        assert_eq!(found("a\n\n", "a\n"), [((1, 0), (2, 0), String::new())]);
    }

    /// Return `text` once `edits` are applied, the last one first, as an editor applies them.
    fn applied(text: &str, edits: &[Edit], encoding: Encoding) -> String {
        let lines = lines(text);
        let offset = |position: Position| {
            let line = lines.get(position.line).copied().unwrap_or_default();
            let mut units = 0;
            let inside = line.char_indices().find(|&(_, character)| {
                let is_there = units == position.character;
                units += encoding.length(character.encode_utf8(&mut [0; 4]));
                is_there
            });
            let inside = inside.map_or(line.len(), |(offset, _)| offset);
            let above = lines.iter().take(position.line);
            above.map(|line| line.len()).sum::<usize>() + inside
        };
        let mut text = text.to_owned();
        for edit in edits.iter().rev() {
            let place = offset(edit.range.start)..offset(edit.range.end);
            text.replace_range(place, &edit.new_text);
        }
        text
    }

    #[test]
    fn the_edits_turn_any_text_into_any_other() {
        let words = [
            "a",
            "é",
            "🎉b",
            " ",
            "   ",
            "\t",
            "\n",
            "\r\n",
            "\r\n",
            "👩‍👧",
        ];
        let mut seed = 7_u64;
        let mut text = |length: u64| {
            let mut next = |bound: u64| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (seed >> 33) % bound
            };
            let words = (0..next(length)).map(|_| words[usize::try_from(next(10)).unwrap()]);
            words.collect::<String>()
        };
        for _ in 0..2_000 {
            let (before, after) = (text(30), text(30));
            for encoding in [Encoding::Utf8, Encoding::Utf16] {
                let edits = edits(&before, &after, encoding);
                assert_eq!(
                    applied(&before, &edits, encoding),
                    after,
                    "{before:?}, {encoding:?}"
                );
            }
        }
    }

    #[test]
    fn the_ending_of_a_line_is_replaced_whole() {
        assert_eq!(
            found("a\r\nb\n", "a\r\nb\r\n"),
            [((1, 1), (2, 0), "\r\n".to_owned())]
        );
    }
}
