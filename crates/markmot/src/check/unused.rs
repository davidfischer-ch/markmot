//! The definitions of links and of footnotes: one that nothing uses, and the order of the
//! footnotes.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::catalog::Id;
use super::page::Page;
use super::source::{Defined, is_within, label};

/// A text between brackets.
static BRACKETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\[\]]+)\]").expect("a valid pattern"));

/// A comment.
static COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("a valid pattern"));

/// Check the definitions of `page`, a page read up to its end. A text brought in from elsewhere may
/// use them.
pub(super) fn check(page: &Page, report: &mut Report) {
    let runs = |id: Id| report.checks.runs(id, page.flavor);
    if !(runs(Id::DefinitionUnused) || runs(Id::FootnoteOrder))
        || page.source.defined.is_empty()
        || page.is_open()
    {
        return;
    }
    // What code and HTML hold is hidden, and what a paragraph holds is a text.
    let defined: Vec<&Defined> = page
        .source
        .defined
        .iter()
        .filter(|defined| {
            page.prose.as_bytes()[defined.offset] == b'['
                && !is_within(&page.leaves, defined.offset)
        })
        .collect();
    unused(page, &defined, report);
    order(page, &defined, report);
}

/// Return the label of each text between brackets of `page`, with its offset. That of a definition
/// is not one of them.
fn labels(page: &Page) -> impl Iterator<Item = (usize, String)> {
    let defined = &page.source.defined;
    BRACKETS
        .captures_iter(&page.visible)
        .filter_map(move |found| {
            let start = found.get(0)?.start();
            let name = found.get(1)?.range();
            let own = defined.binary_search_by_key(&start, |defined| defined.offset);
            // A label without an address is a text.
            let used = own.is_err() || is_within(&page.leaves, start);
            used.then(|| (start, label(&page.source.text[name])))
        })
}

/// Check that the page uses each label of `defined`.
fn unused(page: &Page, defined: &[&Defined], report: &mut Report) {
    // A page that holds nothing else is there for others to include.
    if page.paragraphs.is_empty() && page.tables.is_empty() {
        return;
    }
    let mut used: HashSet<String> = labels(page).map(|(_, label)| label).collect();
    // A plugin of a site may write a text in place of a comment, and what one renderer reads as
    // indented code is for another one a part of the list above it.
    let comments = COMMENT
        .find_iter(&page.source.typed)
        .map(|found| found.as_str());
    let indented = page.codes.iter().filter(|code| !code.node.fenced);
    for text in comments.chain(indented.map(|code| code.node.literal.as_str())) {
        let found = BRACKETS.captures_iter(text);
        used.extend(found.map(|found| label(&found[1])));
    }
    for definition in defined {
        let name = &definition.label;
        if name.is_empty() || used.contains(name) {
            continue;
        }
        let typed = &page.source.text[definition.offset + 1..];
        let typed = typed.split(']').next().unwrap_or(name);
        if let Some(footnote) = typed.strip_prefix('^') {
            report.add(
                Id::DefinitionUnused,
                definition.offset,
                format!("nothing in the page uses the footnote [^{footnote}]"),
                format!("write [^{footnote}] in the text it is about, or delete the footnote"),
            );
            continue;
        }
        if page.source.leads(definition) {
            report.add(
                Id::DefinitionUnused,
                definition.offset,
                format!("nothing in the page uses the label [{typed}]"),
                "delete this definition, or write the link that needs it",
            );
        }
    }
}

/// Check that the footnotes of `defined` are in the order in which the text uses them first. Those
/// that only another footnote uses are left out.
fn order(page: &Page, defined: &[&Defined], report: &mut Report) {
    let mut places: HashMap<&str, usize> = HashMap::new();
    for definition in defined.iter().rev() {
        if definition.label.starts_with('^') {
            places.insert(&definition.label, definition.offset);
        }
    }
    let mut seen = HashSet::new();
    let uses = labels(page).filter(|(offset, name)| {
        let escaped = page.source.text[..*offset].ends_with('\\');
        !escaped
            && places.contains_key(name.as_str())
            && is_within(&page.leaves, *offset)
            && !is_within(&page.notes, *offset)
            && seen.insert(name.clone())
    });
    let uses: Vec<usize> = uses.map(|(_, name)| places[name.as_str()]).collect();
    let mut sorted = uses.clone();
    sorted.sort_unstable();
    let Some((first, second)) = uses
        .iter()
        .zip(&sorted)
        .find(|(used, defined)| used != defined)
    else {
        return;
    };
    let shown = |offset: usize| {
        let typed = &page.source.text[offset..];
        typed.split_inclusive(']').next().unwrap_or(typed)
    };
    let (first_used, above) = (shown(*first), shown(*second));
    report.add(
        Id::FootnoteOrder,
        *second,
        format!(
            "the footnote {above} is defined above {first_used}, and the text uses {first_used} \
             first"
        ),
        format!("move the definition of {first_used} above this one"),
    );
}
