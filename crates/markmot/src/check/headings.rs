//! The checks of the headings, and of what stands for one.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::catalog::Id;
use super::page::{Heading, Page};
use super::source::HIDDEN;

/// A line that opens on `#` without the space of a heading: its `#`, and what follows them. A
/// no-break space is none to Markdown.
static NO_SPACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ >]{0,3}(#{1,6})([\p{L}\p{N}*_`\x{A0}\x{202F}].*)$").expect("a valid pattern")
});
/// The number of a version, or what comes before one: a heading holding it is a release of a
/// changelog.
static VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[0-9]\.[0-9]|unreleased").expect("a valid pattern"));
/// What ends a sentence, or a label: a line in bold ending on it is no heading.
const ENDINGS: [char; 10] = ['.', ',', ';', ':', '!', '?', '…', '。', '！', '？'];

/// Check the headings of `page`.
pub(super) fn check(page: &Page, report: &mut Report) {
    levels(page, report);
    titles(page, report);
    spaces(page, report);
    repeated(page, report);
    if let Some(first) = &page.first
        && !first.title
        && !page.source.titled
    {
        report.add(
            Id::FirstTitle,
            first.offset,
            "the page does not start with a heading of level 1",
            "write the title of the page above this line: # and its text",
        );
    }
    for paragraph in &page.paragraphs {
        let text = &page.source.text[paragraph.span.clone()];
        let words = text.trim_matches(['*', '_']);
        if paragraph.top && paragraph.emphasis && !text.contains('\n') && !words.ends_with(ENDINGS)
        {
            report.add(
                Id::BoldTitle,
                paragraph.span.start,
                "this line in bold or italics is used as a heading",
                format!("write it as a heading, such as ## {words}"),
            );
        }
    }
}

/// Check that no heading skips a level. One in a list, a quote, an admonition or raw HTML is not
/// reported, but its level counts for the next one.
fn levels(page: &Page, report: &mut Report) {
    let mut above: Option<&Heading> = None;
    for heading in &page.headings {
        let Some(last) = above else {
            if heading.top {
                above = Some(heading);
            }
            continue;
        };
        if heading.top
            && heading.level > last.level + 1
            && !page.source.injects(last.offset..heading.offset)
        {
            report.add(
                Id::HeadingLevel,
                heading.offset,
                format!(
                    "a heading of level {} follows a heading of level {}",
                    heading.level, last.level
                ),
                format!(
                    "start it with {}, or add the missing heading above it",
                    "#".repeat(last.level + 1)
                ),
            );
        }
        if heading.top || heading.level > last.level {
            above = Some(heading);
        }
    }
}

/// Check that the page has one heading of level 1, the releases of a changelog left out. What may
/// bring in another one, or a choice between two, ends the search.
fn titles(page: &Page, report: &mut Report) {
    let mut titles = page
        .headings
        .iter()
        .filter(|heading| heading.top && heading.level == 1);
    let Some(first) = titles.next() else {
        return;
    };
    let line = page.source.line_of(first.offset) + 1;
    for title in titles {
        if page.source.injects(first.offset..title.offset) {
            return;
        }
        if VERSION.is_match(&title.text) {
            continue;
        }
        report.add(
            Id::OneTitle,
            title.offset,
            format!("the page has another heading of level 1, on line {line}"),
            "start it with ##, and add a # to each heading of its section",
        );
    }
}

/// Check that each `#` opening a heading has a space after it.
fn spaces(page: &Page, report: &mut Report) {
    for paragraph in &page.paragraphs {
        let text = &page.prose[paragraph.span.clone()];
        let mut start = paragraph.span.start;
        for line in text.split('\n') {
            let offset = start;
            start += line.len() + 1;
            let Some(captures) = NO_SPACE.captures(line) else {
                continue;
            };
            let (marks, rest) = (&captures[1], &captures[2]);
            let words = rest.trim_start_matches(['\u{a0}', '\u{202f}']);
            let spaced = words.len() < rest.len();
            // `#travel`, `#12` and `#Travel #Boat` are no headings.
            let alone = paragraph.top && !text.contains('\n');
            let titled = words.starts_with(char::is_uppercase) && !words.contains(" #");
            if words.is_empty() || (marks.len() == 1 && !(alone && titled)) {
                continue;
            }
            let message = if spaced {
                "a no-break space follows the #, and the line is shown as text"
            } else {
                "no space follows the #, and GitHub shows the line as text"
            };
            let indent = captures.get(1).map_or(0, |marks| marks.start());
            report.add(
                Id::HeadingSpace,
                offset + indent,
                message,
                format!("write one ordinary space after {marks}"),
            );
        }
    }
}

/// Check that no two headings of a section have the same text.
fn repeated(page: &Page, report: &mut Report) {
    // The texts read in the section open at each level.
    let mut sections: Vec<HashSet<&str>> = Vec::new();
    for heading in page.headings.iter().filter(|heading| heading.top) {
        sections.resize_with(heading.level, HashSet::new);
        let texts = sections
            .last_mut()
            .expect("a heading has a level of 1 at least");
        let text = heading.text.trim();
        let told = !text.is_empty() && !text.contains(char::from(HIDDEN));
        if !texts.insert(text) && told {
            report.add(
                Id::SameHeading,
                heading.offset,
                format!("this section already has a heading \"{text}\""),
                "change its text to what this part is about",
            );
        }
    }
}
