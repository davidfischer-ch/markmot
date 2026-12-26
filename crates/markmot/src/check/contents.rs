//! The table of contents of a page, when it gives two headings of the same text one anchor.
//!
//! A link to `#tickets` is right as long as one heading has this anchor: only a table of contents
//! that follows the headings one by one shows that the second heading was meant.

use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::anchors::{Repeated, decoded, letters};
use super::catalog::Id;
use super::page::{Heading, Link, LinkKind, Page};

/// The entries a table of contents has at least.
const ENTRIES: usize = 3;
/// What stands before a link that opens an item of a list.
static ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t>]*(?:[*+-]|[0-9]{1,9}[.)])[ \t]+$").expect("a valid pattern")
});

/// Check that no table of contents of `page` leads twice to the first of two headings.
pub(super) fn check(page: &Page, report: &mut Report) {
    if !report.checks.runs(Id::AnchorShared, page.flavor) {
        return;
    }
    let entries: Vec<&Link> = page.links.iter().filter(|link| opens(page, link)).collect();
    let line = |link: &Link| page.source.line_of(link.span.start);
    // The items of one list are on lines that follow each other, a blank line between two at most.
    let lists: Vec<&[&Link]> = entries
        .chunk_by(|above, below| line(below) - line(above) <= 2)
        .filter(|list| list.len() >= ENTRIES)
        .collect();
    if lists.is_empty() || page.is_open() {
        return;
    }
    // The headings of level 1, those of level 1 and 2, and so on, each with its letters.
    let headings = page.headings.iter().filter(|heading| page.numbers(heading));
    let headings: Vec<(&Heading, String)> = headings
        .map(|heading| (heading, letters(&heading.text)))
        .collect();
    let depths: Vec<Vec<&(&Heading, String)>> = (1..=6)
        .map(|deepest| {
            headings
                .iter()
                .filter(move |(heading, _)| heading.level <= deepest)
        })
        .map(Iterator::collect)
        .collect();
    for list in lists {
        compare(page, list, &depths, report);
    }
}

/// Return whether `link` opens an item of a list of `page` and leads to an anchor of it.
fn opens(page: &Page, link: &Link) -> bool {
    let own = &page.source.lines[page.source.line_of(link.span.start)];
    link.kind == LinkKind::Text
        && link.address.len() > 1
        && link.address.starts_with('#')
        && !page.holds_jinja(link.span.clone())
        && ITEM.is_match(&page.source.text[own.start..link.span.start])
}

/// Report the links of `list` that lead to a heading above the one they stand for, when the list
/// names the headings under it in their order, those too deep left out: one of `depths` holds them.
fn compare(page: &Page, list: &[&Link], depths: &[Vec<&(&Heading, String)>], report: &mut Report) {
    let Some(end) = list.last() else {
        return;
    };
    let named: Vec<String> = list
        .iter()
        .map(|link| {
            let typed = &page.source.text[link.span.clone()];
            typed
                .rsplit_once("](")
                .map_or(String::new(), |(text, _)| letters(text))
        })
        .collect();
    let headings = depths.iter().find_map(|headings| {
        let first = headings.partition_point(|(heading, _)| heading.offset < end.span.end);
        let headings = headings.get(first..first + list.len())?;
        let mut pairs = headings.iter().zip(&named);
        pairs
            .all(|((_, text), named)| !text.is_empty() && text == named)
            .then_some(headings)
    });
    let Some(headings) = headings else {
        return;
    };
    let anchors = page.anchors();
    for ((heading, _), link) in headings.iter().zip(list) {
        let Some(repeated) = anchors.repeated(heading) else {
            continue;
        };
        let Repeated { anchor, first, own } = repeated;
        if decoded(&link.address)[1..] != anchor {
            continue;
        }
        report.add(
            Id::AnchorShared,
            link.span.start,
            format!(
                "#{anchor} leads to the heading on line {}, and this entry stands for the one on \
                 line {}",
                page.source.line_of(first) + 1,
                page.source.line_of(heading.offset) + 1
            ),
            format!("write #{own}"),
        );
    }
}
