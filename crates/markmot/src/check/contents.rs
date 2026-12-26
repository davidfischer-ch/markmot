//! The table of contents of a page: when it gives two headings of the same text one anchor, and
//! when it misses a heading.
//!
//! A link to `#tickets` is right as long as one heading has this anchor: only a table of contents
//! that follows the headings one by one shows that the second heading was meant.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::anchors::{Repeated, decoded, letters, without_attributes};
use super::catalog::Id;
use super::headings::source_of;
use super::page::{Heading, Link, LinkKind, Page};
use super::source::label;
use super::text::is_invisible;

/// The entries a table of contents has at least.
const ENTRIES: usize = 3;
/// What stands before a link that opens an item of a list.
static ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t>]*(?:[*+-]|[0-9]{1,9}[.)])[ \t]+$").expect("a valid pattern")
});

/// The lines between two items of one list, at most.
const BESIDE: usize = 3;
/// The tables of contents a page has at most for this check.
const TABLES: usize = 20;
/// What leaves a heading out of a table of contents, on its line or above it: the words that the
/// tools and the sites read, such as `<!-- omit in toc -->` and `{: .no_toc }`. The end of the
/// table itself, `<!-- /toc -->`, is not one.
static LEFT_OUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[{<].*(?:[^\w/]toc|\b(?:unlisted|notoc|no_toc|toc-skip|toc_skip))\b")
        .expect("a valid pattern")
});

/// Check the tables of contents of `page`: none leads twice to the first of two headings, nor
/// misses a heading.
pub(super) fn check(page: &Page, report: &mut Report) {
    let runs = |id: Id| report.checks.runs(id, page.flavor);
    if !(runs(Id::AnchorShared) || runs(Id::ContentsOutdated)) {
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
    if runs(Id::ContentsOutdated) {
        outdated(page, &lists, report);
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
    link.address.len() > 1
        && link.address.starts_with('#')
        && !page.holds_jinja(link.span.clone())
        && opens_an_item(page, link)
}

/// Return whether `link` opens an item of a list of `page`.
fn opens_an_item(page: &Page, link: &Link) -> bool {
    let own = &page.source.lines[page.source.line_of(link.span.start)];
    link.kind == LinkKind::Text && ITEM.is_match(&page.source.text[own.start..link.span.start])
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

/// The headings of a page, as its tables of contents name them.
struct Outline<'p> {
    /// The page.
    page: &'p Page<'p>,
    /// Those out of the quotes and of the lists, in order.
    headings: Vec<&'p Heading>,
    /// The anchor of each, empty when it cannot be told.
    own: Vec<String>,
    /// The first one of each anchor, by its letters.
    places: HashMap<String, usize>,
    /// Those of each text.
    texts: HashMap<String, Vec<usize>>,
    /// The one each is under.
    above: Vec<Option<usize>>,
    /// The lines of the items of a list that lead to another page.
    elsewhere: Vec<usize>,
}

impl<'p> Outline<'p> {
    /// Return the one of `page`.
    fn of(page: &'p Page<'p>) -> Self {
        let headings: Vec<&Heading> = page.headings.iter().filter(|heading| heading.top).collect();
        let anchors = page.anchors();
        let own = headings.iter().map(|heading| anchors.own(heading));
        let own: Vec<String> = own.map(Option::unwrap_or_default).collect();
        let mut places = HashMap::new();
        for (index, anchor) in own.iter().enumerate() {
            if !anchor.is_empty() {
                places.entry(letters(anchor)).or_insert(index);
            }
        }
        let mut texts: HashMap<String, Vec<usize>> = HashMap::new();
        let mut above = Vec::with_capacity(headings.len());
        let mut open: Vec<usize> = Vec::new();
        for (index, heading) in headings.iter().enumerate() {
            texts.entry(seen(&heading.text)).or_default().push(index);
            while open
                .pop_if(|last| headings[*last].level >= heading.level)
                .is_some()
            {}
            above.push(open.last().copied());
            open.push(index);
        }
        let elsewhere = page
            .links
            .iter()
            .filter(|link| !link.address.starts_with('#') && opens_an_item(page, link));
        let elsewhere = elsewhere.map(|link| page.source.line_of(link.span.start));
        Self {
            elsewhere: elsewhere.collect(),
            page,
            headings,
            own,
            places,
            texts,
            above,
        }
    }

    /// Return the heading that `link` names: the one its anchor leads to, or the only one with its
    /// text when an element of HTML sets the anchor.
    fn named(&self, link: &Link) -> Option<usize> {
        let anchor = decoded(link.address.trim_start_matches('#'));
        let same = self.texts.get(&seen(&link.text));
        let alone = same.filter(|same| same.len() == 1).map(|same| same[0]);
        self.places.get(&letters(&anchor)).copied().or(alone)
    }

    /// Return the headings that `list` names, `None` when it may be no table of contents.
    fn table(&self, list: &[&Link]) -> Option<Vec<usize>> {
        let named: Vec<Option<usize>> = list.iter().map(|link| self.named(link)).collect();
        // Some links in a list of steps lead to a section each, with a text of their own.
        let same = list.iter().zip(&named).filter(|(link, named)| {
            named.is_some_and(|index| seen(&self.headings[index].text) == seen(&link.text))
        });
        let own_text = same.count() * 4 < named.len() * 3;
        let known: Vec<usize> = named.iter().flatten().copied().collect();
        // A list of several pages names the headings of its choice in each one.
        let (start, end) = (list.first()?.span.start, list.last()?.span.end);
        let line_of = |offset| self.page.source.line_of(offset);
        let lines = line_of(start).saturating_sub(BESIDE)..=line_of(end) + BESIDE;
        let next = self.elsewhere.partition_point(|line| line < lines.start());
        let shared = self.elsewhere.get(next);
        let shared = shared.is_some_and(|line| lines.contains(line));
        // Some links to three headings are no table of contents: this one follows the page, and an
        // entry in four at most leads to a heading that is gone.
        let follows = known.len() >= ENTRIES
            && (named.len() - known.len()) * 4 <= named.len()
            && known.is_sorted_by(|one, next| one < next)
            && self.headings[known[0]].offset >= end;
        (follows && !own_text && !shared).then_some(known)
    }

    /// Return the headings that the section of `list` leads to: those of its links in bold, behind
    /// an icon or a checkbox, or written in HTML, which open no item.
    fn linked(&self, list: &[&Link]) -> HashSet<usize> {
        let (Some(top), Some(bottom)) = (list.first(), list.last()) else {
            return HashSet::new();
        };
        let below = |offset| {
            self.headings
                .partition_point(|heading| heading.offset < offset)
        };
        let start = below(top.span.start).checked_sub(1);
        let start = start.map_or(0, |above| self.headings[above].offset);
        let end = self.headings.get(below(bottom.span.end));
        let end = end.map_or(self.page.source.text.len(), |next| next.offset);
        let links = &self.page.links;
        let links = &links[links.partition_point(|link| link.span.start < start)..];
        links
            .iter()
            .take_while(|link| link.span.start < end)
            .filter(|link| link.address.starts_with('#'))
            .filter_map(|link| self.named(link))
            .collect()
    }

    /// Return the headings under `list` that are beside one of `known` and that nothing in its
    /// section leads to, those left out of any table of contents excepted.
    fn missing(&self, known: &[usize], list: &[&Link]) -> Vec<usize> {
        let end = list.last().map_or(0, |link| link.span.end);
        let linked = self.linked(list);
        let group = |index: usize| (self.above[index], self.headings[index].level);
        let groups: HashSet<_> = known.iter().map(|&index| group(index)).collect();
        let first = self
            .headings
            .partition_point(|heading| heading.offset < end);
        let missing = (first..self.headings.len())
            .filter(|index| groups.contains(&group(*index)) && !linked.contains(index));
        missing
            .filter(|&index| !self.own[index].is_empty() && !self.shown(index).is_empty())
            .filter(|&index| !is_left_out(self.page, self.headings[index]))
            .collect()
    }

    /// Return the text of the heading `index` without its attribute list.
    fn shown(&self, index: usize) -> &str {
        without_attributes(&self.headings[index].text).trim()
    }

    /// Return the entry to add for the heading `index`: its link when the source of the heading can
    /// stand in one, else where it leads.
    fn entry(&self, index: usize) -> String {
        let (heading, own) = (self.headings[index], &self.own[index]);
        let entry = format!("[{}](#{own})", source_of(self.page, heading));
        let typed = format!("# {entry}");
        let read = Page::of(&typed, self.page.flavor);
        let right = matches!(
            (&read.headings[..], &read.links[..]),
            ([title], [link]) if title.text == self.shown(index)
                && link.kind == LinkKind::Text
                && link.span == (2..typed.len())
                && link.address[1..] == **own
                && read.elements.is_empty()
        );
        if right {
            entry
        } else {
            format!("that links to #{own}")
        }
    }
}

/// Check that each of `lists` that is a table of contents of `page` names all its headings.
fn outdated(page: &Page, lists: &[&[&Link]], report: &mut Report) {
    let outline = Outline::of(page);
    let tables = lists
        .iter()
        .filter_map(|list| Some((list, outline.table(list)?)));
    // Each one is compared with all the headings.
    for (list, known) in tables.take(TABLES) {
        let missing = outline.missing(&known, list);
        // When it misses many of them, the list is a choice.
        let Some(&index) = missing.first().filter(|_| missing.len() * 2 <= known.len()) else {
            continue;
        };
        let (text, entry) = (outline.shown(index), outline.entry(index));
        let line = page.source.line_of(outline.headings[index].offset) + 1;
        let (others, fix) = match missing.len() - 1 {
            0 => (String::new(), format!("add an entry {entry}")),
            1 => (
                " and another one".to_owned(),
                format!("add an entry for each, such as {entry}"),
            ),
            count => (
                format!(" and {count} others"),
                format!("add an entry for each, such as {entry}"),
            ),
        };
        report.add(
            Id::ContentsOutdated,
            list[0].span.start,
            format!(
                "this table of contents does not have the heading \"{text}\" of line {line}{others}"
            ),
            fix,
        );
    }
}

/// Return what a reader sees of `text`, to compare it with another one.
fn seen(text: &str) -> String {
    label(&text.replace(is_invisible, ""))
}

/// Return whether the line of `heading`, or the last one above it that is not blank, leaves it out
/// of a table of contents.
fn is_left_out(page: &Page, heading: &Heading) -> bool {
    let line = page.source.line_of(heading.offset);
    let typed = |line: usize| &page.source.typed[page.source.lines[line].clone()];
    let above = (0..line).rev().map(typed);
    let above = above.take(BESIDE).find(|line| !line.trim().is_empty());
    LEFT_OUT.is_match(typed(line)) || above.is_some_and(|above| LEFT_OUT.is_match(above))
}
