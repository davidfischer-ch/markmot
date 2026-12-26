//! A page formatted, but for the blocks that would render otherwise: each is kept as written, with
//! the blocks beside it.
//!
//! The page is written, then checked as a whole. While it renders otherwise, it is written again
//! with the blocks found to differ held, each with its two neighbours, `MAX_TRIES` times at most. A
//! block read otherwise may have the ones under it read otherwise too: of a run of blocks that
//! differ, the first one is held, then more of them at each try. A difference in a block already
//! held widens what is held around it.
//!
//! The work of a call has one bound, `MAX_WORK`: a page that needs more is refused.

use std::ops::{Range, RangeInclusive};

use crate::blocks::{self, Memo, Written};
use crate::flavor::Flavor;
use crate::refusal::Refusal;
use crate::settings::Settings;
use crate::verify::{Page, Spot};
use crate::{Formatted, outgrows};

/// The times a page is written again at most, more of its blocks held each time.
const MAX_TRIES: u32 = 4;
/// The times more blocks of a run are held than at the try before.
const TRY_GROWTH: usize = 64;
/// The times more blocks are held around those of a try that failed.
const HELD_GROWTH: usize = 8;
/// The passes a page takes at most to come out as a formatted page does.
const MAX_PASSES: usize = 4;
/// The times a page holding some blocks is formatted at most, each time from the text before.
const MAX_ROUNDS: usize = 3;
/// The times its own length of text a page has read, by the formatter or the check, before it is
/// written again no more.
const MAX_WORK: usize = 32;
/// The length a page counts for at least: a small one is worth every try.
const LEAST_LENGTH: usize = 256 << 10;

/// Return `text`, whose lines all end on a line feed alone, formatted as `settings` set, read in
/// `flavor`. The text returned stays as it is when it is formatted in turn.
pub(crate) fn format(
    text: &str,
    settings: &Settings,
    flavor: &Flavor,
) -> Result<Formatted, Refusal> {
    let most = text.len().max(LEAST_LENGTH).saturating_mul(MAX_WORK);
    format_within(&mut Run::new(settings, flavor, most), text)
}

/// Return `text` formatted by `run`, within the work it may do.
fn format_within(run: &mut Run<'_>, text: &str) -> Result<Formatted, Refusal> {
    let mut round = run.round(text, None)?;
    let kept = std::mem::take(&mut round.kept);
    if kept.is_empty() {
        return Ok(Formatted {
            text: round.text,
            kept,
        });
    }
    // Which blocks are held is found anew in a formatted page, which has to come out the same.
    for _ in 1..MAX_ROUNDS {
        let again = run
            .round(&round.text, round.page)
            .map_err(|cause| Refusal::Unsettled {
                cause: Some(Box::new(cause)),
            })?;
        if again.text == round.text {
            return Ok(Formatted {
                text: again.text,
                kept,
            });
        }
        round = again;
    }
    Err(Refusal::Unsettled { cause: None })
}

/// A page formatted once.
struct Round {
    /// Its text.
    text: String,
    /// That text as the check read it, `None` when nothing changed.
    page: Option<Page>,
    /// The lines, counted from 1, of each block found to render otherwise, before formatting.
    kept: Vec<RangeInclusive<usize>>,
}

/// A page the passes of `settle` no longer change.
struct Settled {
    /// Its text.
    text: String,
    /// The lines of each block of the text it was written from.
    before: Vec<Range<usize>>,
    /// The lines of each of its own blocks.
    after: Vec<Range<usize>>,
}

/// What a call formats pages with.
struct Run<'a> {
    /// What the user set.
    settings: &'a Settings,
    /// How the page is read.
    flavor: &'a Flavor,
    /// The blocks written so far.
    memo: Memo,
    /// The bytes read so far, by the formatter or the check.
    work: usize,
    /// The bytes past which no page is written again.
    most: usize,
}

impl<'a> Run<'a> {
    /// Return what formats a page as `settings` set, read in `flavor`, and writes it again no more
    /// past `most` bytes read.
    fn new(settings: &'a Settings, flavor: &'a Flavor, most: usize) -> Self {
        Self {
            settings,
            flavor,
            memo: Memo::default(),
            work: 0,
            most,
        }
    }

    /// Return `text`, which the check read as `page` if it did, formatted once, the blocks that
    /// would render otherwise held; the first difference found when it is written as often as it
    /// may be and still renders otherwise.
    fn round(&mut self, text: &str, page: Option<Page>) -> Result<Round, Refusal> {
        let mut settled = self.settle(text, &[])?;
        if settled.text == text {
            return Ok(Round {
                text: settled.text,
                page: None,
                kept: Vec::new(),
            });
        }
        let before = page.unwrap_or_else(|| self.read(text));
        let mut held = Held::new(settled.before.clone(), text.lines().count());
        for attempt in 0..=MAX_TRIES {
            let after = self.read(&settled.text);
            let Some(spot) = before.locate(&after)? else {
                return Ok(Round {
                    text: settled.text,
                    page: Some(after),
                    kept: held.found(),
                });
            };
            let lines = differing(&before, &after, &settled, &spot, attempt);
            if attempt == MAX_TRIES
                || self.work > self.most
                || !held.widen(&lines, HELD_GROWTH.pow(attempt.saturating_sub(1)))
            {
                break;
            }
            settled = self.settle(text, &held.ranges())?;
        }
        // The first difference is the one to name: any later one is that of a page partly held.
        let unheld = self.settle(text, &[])?;
        before.compare(&self.read(&unheld.text))?;
        unreachable!("a page that renders the same is returned at the first check")
    }

    /// Return `text` as the check reads it.
    fn read(&mut self, text: &str) -> Page {
        self.work += text.len();
        let flavor = self.flavor;
        Page::of(text.to_owned(), flavor.jinja.as_ref(), flavor.containers)
    }

    /// Return `text` written until nothing changes, the lines `held` as written.
    fn settle(&mut self, text: &str, held: &[Range<usize>]) -> Result<Settled, Refusal> {
        settle(text, held, |text, held| {
            self.work += text.len();
            let (settings, flavor) = (self.settings, self.flavor);
            Ok(blocks::format_page(
                text,
                settings,
                flavor,
                held,
                &mut self.memo,
            )?)
        })
    }
}

/// Return the index of a line of each block to hold, once `settled` is found to render otherwise at
/// `spot`: that line, and the blocks the same renderer reads otherwise in `before` and in
/// `after`, the first ones of each run of them, more at each `attempt`.
fn differing(
    before: &Page,
    after: &Page,
    settled: &Settled,
    spot: &Spot,
    attempt: u32,
) -> Vec<usize> {
    let mut lines = vec![spot.line - 1];
    // Block for block, or the blocks of the two texts are not the same ones.
    if let Some(renderer) = spot.renderer
        && settled.before.len() == settled.after.len()
    {
        let starts =
            |blocks: &[Range<usize>]| blocks.iter().map(|block| block.start).collect::<Vec<_>>();
        let starts_before = starts(&settled.before);
        let blocks = before.differing(after, renderer, &starts_before, &starts(&settled.after));
        let most = TRY_GROWTH.saturating_pow(attempt);
        let mut run = 0;
        for (index, &block) in blocks.iter().enumerate() {
            let goes_on = index > 0 && blocks[index - 1] + 1 == block;
            run = if goes_on { run + 1 } else { 1 };
            if run <= most {
                lines.push(starts_before[block]);
            }
        }
    }
    lines
}

/// Return `text` once a pass of `write`, given the lines held, changes nothing, or a refusal after
/// `MAX_PASSES` of them: a line a pass moved may read as another block, which the next one writes
/// in turn.
fn settle(
    text: &str,
    held: &[Range<usize>],
    mut write: impl FnMut(&str, &[Range<usize>]) -> Result<Written, Refusal>,
) -> Result<Settled, Refusal> {
    let first = write(text, held)?;
    let before = first.blocks.clone();
    let mut unchanged = first.text == text;
    let mut last = first;
    for _ in 1..MAX_PASSES {
        if outgrows(last.text.len(), text.len()) {
            return Err(Refusal::Length);
        }
        if unchanged {
            break;
        }
        let written = write(&last.text, &last.held)?;
        unchanged = written.text == last.text;
        last = written;
    }
    if !unchanged {
        return Err(Refusal::Unsettled { cause: None });
    }
    Ok(Settled {
        text: last.text,
        before,
        after: last.blocks,
    })
}

/// How a block of a page is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// Formatted.
    Written,
    /// Held for the sake of one beside it.
    Beside,
    /// Held, for it was found to render otherwise.
    Found,
}

/// The blocks of a page kept as written.
struct Held {
    /// The lines of each block of the page, in order.
    spans: Vec<Range<usize>>,
    /// How each of them is written.
    fates: Vec<Fate>,
    /// The count of lines of the page.
    lines: usize,
    /// Whether the blank lines the page ends on are held too.
    to_end: bool,
}

impl Held {
    /// Return none of the blocks of `spans`, those of a page of `lines` lines.
    fn new(spans: Vec<Range<usize>>, lines: usize) -> Self {
        Self {
            fates: vec![Fate::Written; spans.len()],
            spans,
            lines,
            to_end: false,
        }
    }

    /// Return whether the block at `index` is held.
    fn holds(&self, index: usize) -> bool {
        self.fates[index] != Fate::Written
    }

    /// Hold the block of each line of `lines`, by its index, and the ones beside it or, when it is
    /// held, `reach` ones on both sides of the run it is in; return whether that holds more.
    fn widen(&mut self, lines: &[usize], reach: usize) -> bool {
        let Some(last_block) = self.spans.len().checked_sub(1) else {
            return false;
        };
        let block_of = |&line: &usize| {
            self.spans
                .partition_point(|span| span.start <= line)
                .saturating_sub(1)
        };
        let mut blocks: Vec<usize> = lines.iter().map(block_of).collect();
        blocks.sort_unstable();
        blocks.dedup();
        let (known, new): (Vec<usize>, Vec<usize>) =
            blocks.into_iter().partition(|&block| self.holds(block));
        let mut more = !new.is_empty();
        // A run several of the lines are in widens once, however many they are.
        let mut runs: Vec<RangeInclusive<usize>> = Vec::new();
        for block in known {
            if runs.last().is_none_or(|run| *run.end() < block) {
                runs.push(self.run_around(block));
            }
        }
        for run in runs {
            let (first, last) = (run.start().saturating_sub(reach), run.end() + reach);
            for index in first..=last.min(last_block) {
                more |= self.hold_beside(index);
            }
            // An element never closed holds the blank lines the page ends on.
            if last >= last_block && !self.to_end {
                self.to_end = true;
                more = true;
            }
        }
        for block in new {
            self.hold_beside(block.saturating_sub(1));
            self.hold_beside(last_block.min(block + 1));
            self.fates[block] = Fate::Found;
        }
        more
    }

    /// Return the run of held blocks the one at `index` is in.
    fn run_around(&self, index: usize) -> RangeInclusive<usize> {
        let mut first = index;
        while first > 0 && self.holds(first - 1) {
            first -= 1;
        }
        let mut last = index;
        while self
            .fates
            .get(last + 1)
            .is_some_and(|&fate| fate != Fate::Written)
        {
            last += 1;
        }
        first..=last
    }

    /// Hold the block at `index`, and return whether it was not.
    fn hold_beside(&mut self, index: usize) -> bool {
        let written = !self.holds(index);
        if written {
            self.fates[index] = Fate::Beside;
        }
        written
    }

    /// Return the lines of each run of blocks held, what parts them included.
    fn ranges(&self) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for (index, span) in self.spans.iter().enumerate() {
            if !self.holds(index) {
                continue;
            }
            match ranges.last_mut() {
                Some(last) if self.holds(index - 1) => last.end = span.end,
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

    /// Return the lines, counted from 1, of each block found to render otherwise.
    fn found(&self) -> Vec<RangeInclusive<usize>> {
        self.spans
            .iter()
            .zip(&self.fates)
            .filter(|&(_, &fate)| fate == Fate::Found)
            .map(|(span, _)| span.start + 1..=span.end)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return `text` formatted with the defaults.
    fn formatted(text: &str) -> Formatted {
        format(text, &Settings::default(), &Flavor::default()).unwrap()
    }

    #[test]
    fn a_block_that_would_render_otherwise_is_kept_with_the_ones_beside_it() {
        // The thematic break is a block of its own, beside the list.
        let kept = "One   word.\n\n * b\n  ***\n";
        let page = format!("# T\n\na   b\n\n{kept}\nc   d\n");
        let expected = format!("# T\n\na b\n\n{kept}\nc d\n");
        let once = formatted(&page);
        assert_eq!(once.text, expected);
        assert!(once.kept.iter().eq([&(7..=7)]));
        assert_eq!(formatted(&expected), once);
    }

    #[test]
    fn an_element_closed_far_below_or_never_is_kept_whole() {
        let paragraphs = "p   q\n\n".repeat(23);
        for end in ["$$\n", "\n\n"] {
            let page = format!("a   b\n\n * b\n  $$\n\n{paragraphs}{end}");
            let once = formatted(&page);
            assert_eq!(once.kept.len(), 1, "{end:?}");
            assert_eq!(formatted(&once.text).text, once.text);
        }
    }

    #[test]
    fn a_page_of_many_such_blocks_keeps_each_at_one_try() {
        let part = " * b\n  ***\n\n e   f\n\nc   d\n\n";
        let page = part.repeat(200) + " * b\n  ***\n";
        let once = formatted(&page);
        assert_eq!(once.kept.len(), 201);
        assert_eq!(once.text, page.replace(" e   f", "e f"));
    }

    #[test]
    fn a_page_that_takes_more_work_than_its_bound_is_refused_for_its_render() {
        let page = "a   b\n\n * b\n  ***\n\nc   d\n";
        let (settings, flavor) = (Settings::default(), Flavor::default());
        let run = |most: usize| Run::new(&settings, &flavor, most);
        let refusal = format_within(&mut run(0), page).unwrap_err();
        assert!(matches!(refusal, Refusal::Render(_)), "{refusal}");

        // The work of the first round alone: the second one has none left, and its refusal is the
        // cause of the page's.
        let mut first = run(usize::MAX);
        first.round(page, None).unwrap();
        let refusal = format_within(&mut run(first.work), page).unwrap_err();
        let Refusal::Unsettled { cause: Some(cause) } = refusal else {
            panic!("{refusal}");
        };
        assert!(matches!(*cause, Refusal::Render(_)), "{cause}");
        assert!(format_within(&mut run(usize::MAX), page).is_ok());
    }

    #[test]
    fn a_text_every_pass_changes_is_refused() {
        let write = |changes: usize| {
            settle("", &[], |text, _| {
                let more = if text.len() < changes { "a" } else { "" };
                Ok(Written {
                    text: text.to_owned() + more,
                    held: Vec::new(),
                    blocks: Vec::new(),
                })
            })
        };
        assert_eq!(write(MAX_PASSES - 1).unwrap().text, "aaa");
        assert!(matches!(
            write(MAX_PASSES),
            Err(Refusal::Unsettled { cause: None })
        ));
    }

    #[test]
    fn what_is_held_grows_around_a_line_held_already() {
        let mut held = Held::new(vec![0..1, 2..3, 4..6, 7..8, 9..10], 12);
        assert!(held.widen(&[4], 1));
        assert!(held.ranges().iter().eq([&(2..8)]));
        assert!(held.widen(&[5], 1));
        assert!(held.ranges().iter().eq([&(0..12)]));
        assert!(!held.widen(&[5], 1));
        assert!(held.found().iter().eq([&(5..=6)]));
        assert!(!Held::new(Vec::new(), 0).widen(&[0], 1));
    }

    #[test]
    fn a_run_several_lines_are_in_grows_once() {
        let mut held = Held::new((0..20).map(|line| line..line + 1).collect(), 20);
        assert!(held.widen(&[8, 9, 10], 1));
        assert!(held.ranges().iter().eq([&(7..12)]));
        assert!(held.widen(&[8, 9, 10], 1));
        assert!(held.ranges().iter().eq([&(6..13)]));
    }
}
