//! A page formatted, but for the blocks that would render otherwise: each is kept as written, with
//! the blocks beside it.
//!
//! The page is written, then checked as a whole. At the first block that differs, the page is
//! written again with that block and its two neighbours held, `MAX_TRIES` times at most; a
//! difference in a block already held widens what is held around it.

use std::ops::Range;

use crate::blocks::{self, Written};
use crate::flavor::Flavor;
use crate::refusal::Refusal;
use crate::settings::Settings;
use crate::{outgrows, verify};

/// The times a page is written again at most, more of its blocks held each time.
const MAX_TRIES: usize = 8;
/// The passes a page takes at most to come out as a formatted page does.
const MAX_PASSES: usize = 4;
/// The times a page holding some blocks is formatted at most, each time from the text before.
const MAX_ROUNDS: usize = 3;

/// Return `text`, whose lines all end on a line feed alone, formatted as `settings` set, read in
/// `flavor`. The text returned stays as it is when it is formatted in turn.
pub(crate) fn format(text: &str, settings: &Settings, flavor: &Flavor) -> Result<String, Refusal> {
    let mut formatted = format_but_held(text, settings, flavor)?;
    if !formatted.holds {
        return Ok(formatted.text);
    }
    // Which blocks are held is found anew in a formatted page, which has to come out the same.
    for _ in 1..MAX_ROUNDS {
        let again =
            format_but_held(&formatted.text, settings, flavor).map_err(|_| Refusal::Unsettled)?;
        if again.text == formatted.text {
            return Ok(again.text);
        }
        formatted = again;
    }
    Err(Refusal::Unsettled)
}

/// A page formatted.
struct Formatted {
    /// Its text.
    text: String,
    /// Whether a block of it is held.
    holds: bool,
}

/// Return `text` formatted once, the blocks that would render otherwise held; the first difference
/// found when a page holding them still renders otherwise.
fn format_but_held(text: &str, settings: &Settings, flavor: &Flavor) -> Result<Formatted, Refusal> {
    let write = |held: &[Range<usize>]| -> Result<String, Refusal> {
        let written = settle(text, held, |text, held| {
            let written = blocks::format_page(text, settings, flavor, held)?;
            Ok(written)
        })?;
        if written != text {
            verify::compare(text, &written, flavor.jinja.as_ref(), flavor.containers)?;
        }
        Ok(written)
    };
    let first = match write(&[]) {
        Ok(text) => return Ok(Formatted { text, holds: false }),
        Err(Refusal::Render(difference)) => difference,
        Err(refusal) => return Err(refusal),
    };
    let mut held = Held::new(blocks::spans(text, settings, flavor)?, text.lines().count());
    let mut line = first.line;
    for _ in 0..MAX_TRIES {
        if !held.widen(line - 1) {
            break;
        }
        match write(&held.ranges()) {
            Ok(text) => return Ok(Formatted { text, holds: true }),
            Err(Refusal::Render(difference)) => line = difference.line,
            Err(refusal) => return Err(refusal),
        }
    }
    Err(Refusal::Render(first))
}

/// Return `text` once a pass of `write`, given the lines held, changes nothing, or a refusal after
/// `MAX_PASSES` of them: a line a pass moved may read as another block, which the next one writes
/// in turn.
fn settle(
    text: &str,
    held: &[Range<usize>],
    write: impl Fn(&str, &[Range<usize>]) -> Result<Written, Refusal>,
) -> Result<String, Refusal> {
    let mut last = Written {
        text: text.to_owned(),
        held: held.to_vec(),
    };
    for _ in 0..MAX_PASSES {
        let written = write(&last.text, &last.held)?;
        if outgrows(written.text.len(), text.len()) {
            return Err(Refusal::Length);
        }
        if written.text == last.text {
            return Ok(written.text);
        }
        last = written;
    }
    Err(Refusal::Unsettled)
}

/// The blocks of a page kept as written.
struct Held {
    /// The lines of each block of the page, in order.
    spans: Vec<Range<usize>>,
    /// Whether each of them is kept.
    kept: Vec<bool>,
    /// The count of lines of the page.
    lines: usize,
    /// Whether the blank lines the page ends on are held too.
    to_end: bool,
}

impl Held {
    /// Return none of the blocks of `spans`, those of a page of `lines` lines.
    fn new(spans: Vec<Range<usize>>, lines: usize) -> Self {
        Self {
            kept: vec![false; spans.len()],
            spans,
            lines,
            to_end: false,
        }
    }

    /// Hold the block of the line at index `line` and the ones beside it or, when they are held,
    /// the ones beside the run they are in; return whether that holds more.
    fn widen(&mut self, line: usize) -> bool {
        let Some(last_block) = self.spans.len().checked_sub(1) else {
            return false;
        };
        let block = self
            .spans
            .partition_point(|span| span.start <= line)
            .saturating_sub(1);
        let (mut first, mut last) = (block.saturating_sub(1), last_block.min(block + 1));
        if self.kept[first..=last].iter().all(|&kept| kept) {
            while first > 0 && self.kept[first] {
                first -= 1;
            }
            while last < last_block && self.kept[last] {
                last += 1;
            }
        }
        if self.kept[first..=last].iter().all(|&kept| kept) {
            // An element never closed holds the blank lines the page ends on.
            return last == last_block && !std::mem::replace(&mut self.to_end, true);
        }
        self.kept[first..=last].fill(true);
        true
    }

    /// Return the lines of each run of blocks held, what parts them included.
    fn ranges(&self) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for (index, span) in self.spans.iter().enumerate() {
            if !self.kept[index] {
                continue;
            }
            match ranges.last_mut() {
                Some(last) if self.kept[index - 1] => last.end = span.end,
                _ => ranges.push(span.clone()),
            }
        }
        if self.to_end
            && let Some(last) = ranges.last_mut()
        {
            last.end = self.lines;
        }
        ranges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return `text` formatted with the defaults.
    fn formatted(text: &str) -> String {
        format(text, &Settings::default(), &Flavor::default()).unwrap()
    }

    #[test]
    fn a_block_that_would_render_otherwise_is_kept_with_the_ones_beside_it() {
        // Python-Markdown reads the marker under a line of text as text: `b` is a block of its own.
        let kept = "One   word.\n\nIntro.\n* a\n\n  b\n";
        let page = format!("# T\n\na   b\n\n{kept}\nc   d\n\ne   f\n");
        let expected = format!("# T\n\na b\n\n{kept}\nc d\n\ne f\n");
        assert_eq!(formatted(&page), expected);
        assert_eq!(formatted(&expected), expected);
    }

    #[test]
    fn a_page_of_a_few_such_blocks_keeps_each() {
        let part = "a   b\n\nc\n\nIntro.\n* a\n\n  b\n\nd\n\n";
        let page = part.repeat(3);
        let text = formatted(&page);
        assert_eq!(text.matches("a b\n").count(), 3, "{text}");
        let many = format(
            &part.repeat(MAX_TRIES + 1),
            &Settings::default(),
            &Flavor::default(),
        );
        assert!(matches!(many, Err(Refusal::Render(_))));
    }

    #[test]
    fn a_text_every_pass_changes_is_refused() {
        let write = |changes: usize| {
            settle("", &[], |text, _| {
                let more = if text.len() < changes { "a" } else { "" };
                Ok(Written {
                    text: text.to_owned() + more,
                    held: Vec::new(),
                })
            })
        };
        assert_eq!(write(MAX_PASSES - 1).unwrap(), "aaa");
        assert!(matches!(write(MAX_PASSES), Err(Refusal::Unsettled)));
    }

    #[test]
    fn what_is_held_grows_around_a_line_held_already() {
        let mut held = Held::new(vec![0..1, 2..3, 4..6, 7..8, 9..10], 12);
        assert!(held.widen(4));
        assert!(held.ranges().iter().eq([&(2..8)]));
        assert!(held.widen(5));
        assert!(held.ranges().iter().eq([&(0..10)]));
        assert!(held.widen(5));
        assert!(held.ranges().iter().eq([&(0..12)]));
        assert!(!held.widen(5));
        assert!(!Held::new(Vec::new(), 0).widen(0));
    }
}
