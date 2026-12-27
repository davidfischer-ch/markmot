//! The lists right under a paragraph, which CommonMark reads as lists and Python-Markdown as more
//! of the paragraph: which ones a blank line above them turns into the same list for MkDocs, with
//! nothing else changed in the page.
//!
//! In doubt, the answer is no: a line that only looks like an item, a block that touches the list,
//! or one that Python-Markdown would take into it.

use std::iter::Peekable;
use std::sync::LazyLock;

use regex::Regex;

use crate::blocks::{
    CALLOUT, LINK_DEFINITION, LIST_ITEM, SETEXT_UNDERLINE, THEMATIC_BREAK, breaks_after_text,
    html_block_tag, indentation, is_blank, is_description, is_heading, leading_spaces,
    opening_fence, opens_admonition, opens_list, stands_alone,
};
use crate::jinja;
use crate::spaces::leaves_markup_open;
use crate::wrap;

/// A code span on its line or on several.
static CODE_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("`+[^`]*`+").expect("a valid pattern"));
/// The marks of emphasis, and those of the extensions that strike, mark or raise a text.
const EMPHASIS: [char; 5] = ['*', '_', '~', '=', '^'];
/// What starts a line of plain text, beside a letter or a digit.
const OPENS_TEXT: &str = "*_`(\"'«“‘[!&";
/// What also starts the text of an item.
const OPENS_ITEM: &str = "$@/+%~.-:<";

/// What may stand under a list, a blank line between them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Below {
    /// Nothing that a blank line above the list would take into it.
    Apart,
    /// The same, or blocks indented by four spaces: the content of the last item.
    Nested,
}

/// Return whether `line`, right under a line of text, opens on a list marker. CommonMark reads a
/// list there when the marker has text after it. Python-Markdown reads more of the paragraph.
pub(crate) fn is_marker_under_text(line: &str) -> bool {
    opens_list(line) && leading_spaces(line) < 4 && !breaks_after_text(line)
}

/// Return whether a blank line between `text`, the lines of a paragraph, and the list right under
/// it that opens `lines` shows this list on MkDocs and changes nothing else, as `items_apart` reads
/// it.
///
/// One item alone may be a line of the paragraph which starts with a `-` by accident: it is a list
/// only when the paragraph introduces one.
pub(crate) fn is_list_to_part<'a>(
    text: &[&str],
    lines: impl Iterator<Item = Option<&'a str>>,
) -> bool {
    items_apart(lines, Below::Apart)
        .is_some_and(|items| items > 1 || introduces_list(text[text.len() - 1]))
        && takes_block_below(text)
}

/// Return the count of items of the list that opens `lines`, `None` when it is not certain that
/// MkDocs reads this list, and it alone, with a blank line above it. `below` is what may be under
/// it. The lines are those of its container, without the indentation of that container; one that is
/// outside the container is `None`.
pub(crate) fn items_apart<'a>(
    lines: impl Iterator<Item = Option<&'a str>>,
    below: Below,
) -> Option<usize> {
    let mut lines = lines.peekable();
    let own = Marker::of((*lines.peek()?)?)?;
    let nested = |line: &str| below == Below::Nested && indentation(line) >= own.indent + 4;
    let mut items = 0;
    loop {
        items += items_of(&mut lines, &own)?;
        // A heading right under the list ends it.
        if lines
            .peek()
            .is_some_and(|line| line.is_some_and(is_heading))
        {
            return Some(items);
        }
        while lines
            .next_if(|line| line.is_some_and(|line| is_blank(line) || nested(line)))
            .is_some()
        {}
        // A line outside the container, past a blank one, is under the container.
        let Some(Some(next)) = lines.peek() else {
            return Some(items);
        };
        if Marker::of(next).is_none_or(|marker| !marker.is_sibling_of(&own)) {
            let apart = indentation(next) < 2
                && LIST_ITEM.find(next).is_none()
                && !next.contains(jinja::KEPT)
                && !is_definition(next);
            return apart.then_some(items);
        }
    }
}

/// Return whether each line of the table that opens `lines`, down to a blank one, is a row.
pub(crate) fn is_table_apart<'a>(mut lines: impl Iterator<Item = Option<&'a str>>) -> bool {
    let last = lines.find(|line| line.is_none_or(|line| is_blank(line) || !line.contains('|')));
    last.is_none_or(|line| line.is_some_and(is_blank))
}

/// Return the count of the items of the list `own` opens, read from `lines` up to its first blank
/// line or heading, which is left there. `None` when one of its lines is no item and no plain text
/// of one, or when it has two kinds of markers.
fn items_of<'a>(
    lines: &mut Peekable<impl Iterator<Item = Option<&'a str>>>,
    own: &Marker,
) -> Option<usize> {
    let mut items = 0;
    // The lines of the last item, and the indentation of the ones it nests in, its own included.
    let mut item: Vec<&str> = Vec::new();
    let mut levels = vec![own.indent];
    while let Some(line) =
        lines.next_if(|line| line.is_none_or(|line| !is_blank(line) && !is_heading(line)))
    {
        let line = line?;
        let Some(marker) = Marker::of(line) else {
            if !is_text(line, false) {
                return None;
            }
            item.push(line);
            continue;
        };
        while levels.last().is_some_and(|&level| level > marker.indent) {
            levels.pop();
        }
        let level = *levels.last()?;
        if marker.indent > level {
            // A marker deeper than four spaces is text of the item for CommonMark.
            if !(level + 2..=level + 4).contains(&marker.indent) || !opens_list(line) {
                return None;
            }
            levels.push(marker.indent);
        }
        let sibling = marker.indent > own.indent || marker.is_sibling_of(own);
        if !sibling || !is_text(marker.text, true) || leaves_open(&item) {
            return None;
        }
        items += 1;
        item = vec![marker.text];
    }
    (!leaves_open(&item)).then_some(items)
}

/// The marker that opens a line.
struct Marker<'a> {
    /// The spaces before it.
    indent: usize,
    /// The bullet, or `.` for a number.
    kind: char,
    /// The text after it.
    text: &'a str,
}

impl<'a> Marker<'a> {
    /// Return the marker of `line`, `None` when it has none, or one that Python-Markdown does not
    /// read: `1)`.
    fn of(line: &'a str) -> Option<Self> {
        let captures = LIST_ITEM.captures(line)?;
        let kind = captures[2].chars().last().filter(|&last| last != ')')?;
        Some(Self {
            indent: captures[1].len(),
            kind,
            text: &line[captures[0].len()..],
        })
    }

    /// Return whether it opens an item of the list of `other`.
    fn is_sibling_of(&self, other: &Self) -> bool {
        (self.indent, self.kind) == (other.indent, other.kind)
    }
}

/// Return whether `text`, what follows the marker of an item when `opens`, else a line under it, is
/// plain text: no renderer reads a block there.
fn is_text(text: &str, opens: bool) -> bool {
    let text = text.trim_start();
    let plain = |first: char| {
        first.is_alphanumeric()
            || !first.is_ascii()
            || OPENS_TEXT.contains(first)
            || opens && OPENS_ITEM.contains(first)
    };
    text.starts_with(plain)
        && !text.contains(jinja::KEPT)
        && !opens_block(text)
        && !is_definition(text)
        && !CALLOUT.is_match(text)
        && !stands_alone(text)
}

/// Return whether `text` opens a block other than a paragraph, or underlines a heading.
fn opens_block(text: &str) -> bool {
    text.starts_with('>')
        || opening_fence(text).is_some()
        || html_block_tag(text).is_some()
        || opens_admonition(text)
        || THEMATIC_BREAK.is_match(text)
        || SETEXT_UNDERLINE.is_match(text)
        || LIST_ITEM.is_match(text)
}

/// Return whether `line` defines a link, a footnote, an abbreviation or a term, or sets the
/// attributes of the block above it.
fn is_definition(line: &str) -> bool {
    let line = line.trim_start();
    LINK_DEFINITION.is_match(line)
        || wrap::ABBREVIATION.is_match(line)
        || wrap::is_attribute_list(line)
        || is_description(line)
}

/// Return whether `lines` open a span that they do not close: what is under them may be more of it.
fn leaves_open(lines: &[&str]) -> bool {
    let text = lines.join("\n");
    let text = CODE_SPAN.replace_all(&text, "a");
    let count = |character: char| text.matches(character).count();
    leaves_emphasis_open(&text)
        || count('[') > count(']')
        || text.contains("](") && count('(') > count(')')
        || leaves_markup_open(lines)
}

/// Return whether `text` opens more emphasis than it closes. A `*` inside a word counts, as
/// Python-Markdown reads it.
fn leaves_emphasis_open(text: &str) -> bool {
    let mut open = 0_usize;
    let mut characters = text.chars().peekable();
    let mut previous = ' ';
    while let Some(character) = characters.next() {
        if EMPHASIS.contains(&character) {
            while characters.next_if_eq(&character).is_some() {}
            let next = characters.peek().copied().unwrap_or(' ');
            let in_words = character == '*';
            if open > 0 && !previous.is_whitespace() && (in_words || !next.is_alphanumeric()) {
                open -= 1;
            } else if !next.is_whitespace() && (in_words || !previous.is_alphanumeric()) {
                open += 1;
            }
        }
        previous = character;
    }
    open > 0
}

/// Return whether a blank line may stand under `text`, the lines of a paragraph: no renderer reads
/// another block in them, nothing they open goes on under them, and the last one is no other mark,
/// such as a description or an inclusion.
pub(crate) fn takes_block_below(text: &[&str]) -> bool {
    let last = text[text.len() - 1].trim_start();
    !stands_alone(last)
        && !wrap::SNIPPET_LINE.is_match(last)
        && !last.starts_with("{!")
        && !is_definition(last)
        && !text.iter().any(|line| {
            let line = line.trim_start();
            opens_block(line) || is_description(line)
        })
        && !leaves_open(text)
}

/// Return whether a line of text introduces a list written right under it: it ends on `:`, before
/// any closing emphasis (`**Steps:**`).
pub(crate) fn introduces_list(line: &str) -> bool {
    line.trim_end_matches(wrap::is_break_space)
        .trim_end_matches(['*', '_'])
        .ends_with(':')
}
