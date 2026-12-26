//! The checks of the links, the images and the references to a footnote.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::catalog::Id;
use super::page::{Link, LinkKind, Page};
use super::source::{is_within, label};
use crate::wrap;

/// `(text)[address]`, on a line: the text and the address in a group each.
static REVERSED: LazyLock<Regex> = LazyLock::new(|| {
    let relative = r"\.{1,2}/[^\s\[\]]+";
    let file = r"[\w./-]+\.(?:md|markdown|html?|pdf|png|jpe?g|gif|svg)(?:#[^\s\[\]]*)?";
    let address =
        format!(r"(?:https?://|www\.|mailto:)[^\s\[\]]+|{relative}|#[\w-]*[A-Za-z][\w-]*|{file}");
    Regex::new(&format!(r"\(([^()]*)\)\[({address})\]")).expect("a valid pattern")
});
/// `[text][label]`, the label empty when it is the text.
static REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\[\]]+)\]\[([^\[\]]*)\]").expect("a valid pattern"));
/// `[^label]`.
static FOOTNOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\^([\w.-]+)\]").expect("a valid pattern"));
/// A label that reads as a range of a regular expression, as in `[^a-z0-9]` and `[a-z][0-9]`.
static CHARACTER_RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\w-\w|_)+$").expect("a valid pattern"));
/// An attribute list giving a description.
static DESCRIBED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\{[^{}\n]*\balt\s*=").expect("a valid pattern"));

/// An attribute list, on one line.
static ATTRIBUTES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{[^{}\n]*\}").expect("a valid pattern"));
/// The line that opens or closes a block of files `pymdownx.snippets` includes.
static SNIPPET_MARK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t>]*-+8<-+[ \t]*$").expect("a valid pattern"));

/// The texts that show nothing of where a link leads, in English and in French.
const VAGUE: [&str; 17] = [
    "ce lien",
    "cliquer ici",
    "cliquez ici",
    "click",
    "click here",
    "click this link",
    "en savoir plus",
    "find out more",
    "here",
    "ici",
    "learn more",
    "lien",
    "link",
    "lire la suite",
    "read more",
    "see here",
    "this link",
];

/// The places of a page an extension reads as settings, not as text.
pub(super) struct Lists {
    /// The bytes of each attribute list.
    attributes: Vec<Range<usize>>,
    /// The lines of each block of files `pymdownx.snippets` includes, by their indexes: from a
    /// `--8<--` alone to the next one, or to the end of the page.
    snippets: Vec<Range<usize>>,
}

impl Lists {
    /// Return those of `page`.
    pub(super) fn of(page: &Page) -> Self {
        let text = &page.source.text;
        let lines = page.source.lines.iter().enumerate();
        let mut marks = lines
            .filter(|(_, line)| SNIPPET_MARK.is_match(&text[(*line).clone()]))
            .map(|(index, _)| index);
        let mut snippets = Vec::new();
        while let Some(start) = marks.next() {
            let end = marks.next().map_or(page.source.lines.len(), |end| end + 1);
            snippets.push(start..end);
        }
        Self {
            attributes: ATTRIBUTES
                .find_iter(text)
                .map(|list| list.range())
                .collect(),
            snippets,
        }
    }

    /// Return whether they hold the byte at `offset` of `page`: in an attribute list, in the
    /// definition of an abbreviation, or in the name of a file to include.
    pub(super) fn hold(&self, page: &Page, offset: usize) -> bool {
        let index = page.source.line_of(offset);
        let line = &page.source.text[page.source.lines[index].clone()];
        let content = line.trim_start_matches([' ', '\t', '>']);
        is_within(&self.attributes, offset)
            || is_within(&self.snippets, index)
            || wrap::SNIPPET_LINE.is_match(content)
            || wrap::ABBREVIATION.is_match(content)
    }
}

/// Check the links of `page`.
pub(super) fn check(page: &Page, report: &mut Report) {
    links(page, report);
    reversed(page, report);
    if !report.reads_whole_page() || page.is_open() {
        // What the page defines is not known.
        return;
    }
    anchors(page, report);
    if page
        .flavor
        .site
        .as_ref()
        .is_none_or(|site| !site.defines_elsewhere)
    {
        references(page, report);
        footnotes(page, report);
    }
}

/// Check each link and each image alone.
fn links(page: &Page, report: &mut Report) {
    let lists = Lists::of(page);
    for link in &page.links {
        if page.holds_jinja(link.span.clone()) {
            continue;
        }
        vague(link, report);
        let start = link.span.start;
        let after = &page.source.text[link.span.end..];
        match link.kind {
            LinkKind::Image if link.empty && !DESCRIBED.is_match(after) => report.add(
                Id::ImageDescription,
                start,
                "the image has no description",
                "write between the brackets what it shows",
            ),
            // `[](){ #name }` sets an anchor, and an attribute list may set the address.
            LinkKind::Text if link.address.is_empty() && !link.empty && !after.starts_with('{') => {
                report.add(
                    Id::LinkEmpty,
                    start,
                    "the link has no address",
                    "write the address between the parentheses, or keep the text alone",
                );
            }
            LinkKind::Bare
                if page.source.text[link.span.clone()].starts_with("http")
                    && !lists.hold(page, start) =>
            {
                report.add(
                    Id::BareAddress,
                    start,
                    "this address is a link on GitHub and GitLab, but not on MkDocs",
                    "write it between < and >, or as [text](address)",
                );
            }
            LinkKind::Image
            | LinkKind::Text
            | LinkKind::Address
            | LinkKind::Bare
            | LinkKind::Tag => {}
        }
    }
}

/// Check that the text of `link` shows where it leads. An address that holds the same word shows
/// that the text is a name.
fn vague(link: &Link, report: &mut Report) {
    let text = label(
        link.text
            .trim_matches(|end: char| !end.is_alphanumeric() && end != '\u{1a}'),
    );
    if !VAGUE.contains(&text.as_str()) {
        return;
    }
    let mut words = link
        .address
        .split(|character: char| !character.is_alphanumeric());
    if !words.any(|word| word.to_lowercase() == text) {
        report.add(
            Id::LinkText,
            link.span.start,
            format!("the text \"{text}\" does not show where the link leads"),
            "write the name of the page it leads to",
        );
    }
}

/// Check that the brackets of no link are the wrong way round.
fn reversed(page: &Page, report: &mut Report) {
    for (offset, line) in page.lines_of(&page.visible) {
        for found in REVERSED.captures_iter(line) {
            let whole = found.get(0).expect("group 0 is the whole match");
            let (text, address) = (&found[1], &found[2]);
            let before = line[..whole.start()].chars().next_back();
            let after = line[whole.end()..].chars().next();
            // `[text](address)[…]`, `call(value)[…]` and `(see)[text](address)` are other things.
            let stands = before.is_none_or(|before| !before.is_alphanumeric() && before != ']')
                && !matches!(after, Some('(' | '['));
            if stands && text.contains(char::is_alphabetic) {
                report.add(
                    Id::LinkReversed,
                    offset + whole.start(),
                    "the brackets of this link are the wrong way round",
                    format!("write [{text}]({address})"),
                );
            }
        }
    }
}

/// Check that each label a link uses is defined.
fn references(page: &Page, report: &mut Report) {
    for (offset, text) in leaves(page) {
        for found in REFERENCE.captures_iter(text) {
            let whole = found.get(0).expect("group 0 is the whole match");
            let typed = |group: usize| {
                let range = found.get(group).map_or(0..0, |group| group.range());
                &page.source.text[offset + range.start..offset + range.end]
            };
            let words = typed(1);
            let name = if found[2].is_empty() { words } else { typed(2) };
            let before = text[..whole.start()].chars().next_back();
            let after = text[whole.end()..].chars().next();
            // `items[i][j]`, `[-a][--all]` and `[^1][^2]` are no links.
            // A path of Rust, `[name][crate::name]`, is a link to rustdoc, and `[linux][arm] Text`
            // a list of tags.
            let tags = whole.start() == 0 && !words.contains(' ') && !name.contains([' ', '.']);
            let link = before.is_none_or(|before| !before.is_alphanumeric() && before != ']')
                && !matches!(after, Some('(' | '['))
                && !CHARACTER_RANGE.is_match(words)
                && !CHARACTER_RANGE.is_match(name)
                && words.contains(char::is_alphabetic)
                && name.contains(char::is_alphanumeric)
                && words.chars().count() + name.chars().count() > 2
                && !words.starts_with(['^', '!'])
                && !name.starts_with(['^', '-'])
                && !name.contains("::")
                && (!tags || found[2].is_empty());
            if !link
                || page.holds_jinja(offset + whole.start()..offset + whole.end())
                || page.source.definitions.contains_key(&label(name))
            {
                continue;
            }
            let name = label_shown(name);
            report.add(
                Id::ReferenceMissing,
                offset + whole.start(),
                format!("no line of the page defines the label [{name}]"),
                format!("add a line [{name}]: with the address, at the end of the page"),
            );
        }
    }
}

/// Check that each footnote referred to is defined.
fn footnotes(page: &Page, report: &mut Report) {
    for (offset, text) in leaves(page) {
        for found in FOOTNOTE.captures_iter(text) {
            let whole = found.get(0).expect("group 0 is the whole match");
            let name = &found[1];
            let after = text[whole.end()..].chars().next();
            let expression = CHARACTER_RANGE.is_match(name)
                || matches!(after, Some('+' | '*' | '{' | '?' | ']' | '('));
            if expression || page.source.footnotes.contains(&label(name)) {
                continue;
            }
            report.add(
                Id::FootnoteMissing,
                offset + whole.start(),
                format!("no line of the page defines the footnote [^{name}]"),
                format!("add a line [^{name}]: with its text, at the end of the page"),
            );
        }
    }
}

/// Check that the page has the anchor each link to itself leads to.
fn anchors(page: &Page, report: &mut Report) {
    for link in &page.links {
        let Some(anchor) = link.address.strip_prefix('#') else {
            continue;
        };
        if !matches!(link.kind, LinkKind::Text | LinkKind::Tag)
            || page.holds_jinja(link.span.clone())
        {
            continue;
        }
        let known = page.anchors();
        if known.holds(anchor, page.flavor.site.is_some()) {
            continue;
        }
        let fix = known.closest(anchor).map_or_else(
            || {
                "write the anchor of a heading of the page: its text in lower case, with - for \
                 each space"
                    .to_owned()
            },
            |closest| format!("write #{closest}"),
        );
        report.add(
            Id::LinkAnchor,
            link.span.start,
            format!("no heading of the page has the anchor #{anchor}"),
            fix,
        );
    }
}

/// Return the prose of each paragraph, heading and table cell of `page`, with its offset.
fn leaves<'a>(page: &'a Page) -> impl Iterator<Item = (usize, &'a str)> {
    let text = |leaf: &Range<usize>| (leaf.start, &page.prose[leaf.clone()]);
    page.leaves.iter().map(text)
}

/// Return `name`, a label that may be written on two lines, on one.
fn label_shown(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ")
}
