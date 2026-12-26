//! The checks of the headings, and of what stands for one.

use std::cell::OnceCell;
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
/// The marks that end no heading, but for the question mark and the exclamation mark.
const POINTS: [char; 9] = ['.', ',', ';', ':', '。', '，', '；', '：', '、'];
/// The short name of an emoji or an entity at the end of a text: `:boat:`, `&nbsp;`.
static NAMED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?::[\w+-]+:|&#?\w+;)$").expect("a valid pattern"));
/// The attribute list a heading ends on, and the `#` that close it.
static ENDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\s*\{(?::|\s*[#.]|[^{}]*=)[^{}]*\})?(?:\s+#+)?\s*$").expect("a valid pattern")
});
/// A word, or a number.
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Alphabetic}\p{N}]+").expect("a valid pattern"));
/// A line across the page.
static RULE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^ {0,3}(?:(?:-[ \t]*){3,}|(?:\*[ \t]*){3,}|(?:_[ \t]*){3,})$")
        .expect("a valid pattern")
});
/// The letters of the longest word that may be short for another one, as in `etc.`.
const SHORT: usize = 4;
/// What ends a sentence, or a label: a line in bold ending on it is no heading.
const ENDINGS: [char; 10] = ['.', ',', ';', ':', '!', '?', '…', '。', '！', '？'];

/// Check the headings of `page`.
pub(super) fn check(page: &Page, report: &mut Report) {
    levels(page, report);
    titles(page, report);
    spaces(page, report);
    repeated(page, report);
    points(page, report);
    empty_sections(page, report);
    covered(page, report);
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

/// Return where the source of `heading`, one of `page`, ends from its start: its attribute list,
/// the `#` that close it and the line that underlines it left out.
fn end_of(page: &Page, heading: &Heading) -> usize {
    let text = &page.source.text[heading.offset..heading.end];
    let text = match text.rsplit_once('\n') {
        Some((text, _)) if !text.starts_with('#') => text,
        _ => text,
    };
    ENDS.find(text).map_or(text.len(), |ends| ends.start())
}

/// Return what `heading`, one of `page`, is written with, between its marks.
pub(super) fn source_of<'p>(page: &'p Page, heading: &Heading) -> &'p str {
    let text = &page.source.text[heading.offset..][..end_of(page, heading)];
    text.trim_start_matches('#').trim()
}

/// Return the letters and the digits `text` ends on, past the marks of an emphasis.
fn last_word(text: &str) -> &str {
    let text = text.trim_end_matches(['*', '_']);
    let other = |character: char| !character.is_alphanumeric();
    text.rsplit(other).next().unwrap_or("")
}

/// Return the words that `page` writes in its text without a point after them, in small letters.
fn words_without_point(page: &Page) -> HashSet<String> {
    let mut found = HashSet::new();
    for leaf in &page.leaves {
        let text = &page.words[leaf.clone()];
        for word in WORD.find_iter(text) {
            if !text[word.end()..].trim_start_matches('*').starts_with('.') {
                found.insert(word.as_str().to_lowercase());
            }
        }
    }
    found
}

/// Check that no heading ends with a punctuation mark. A point may belong to a word cut short: it
/// is one of the text when the page also writes this word without it.
fn points(page: &Page, report: &mut Report) {
    let written = OnceCell::new();
    for heading in page.headings.iter().filter(|heading| heading.top) {
        let start = heading.offset;
        let text = &page.source.text[start..start + end_of(page, heading)];
        let text = text.trim_end_matches(['*', '_']);
        let Some(mark) = text
            .chars()
            .next_back()
            .filter(|last| POINTS.contains(last))
        else {
            continue;
        };
        let words = &text[..text.len() - mark.len_utf8()];
        let last = words.rsplit(char::is_whitespace).next().unwrap_or("");
        let letters = last.chars().filter(|letter| letter.is_alphanumeric());
        let ascii = mark.is_ascii();
        let short = ascii && letters.count() <= if mark == '.' { SHORT } else { 1 };
        let shortens = || {
            let written = written.get_or_init(|| words_without_point(page));
            let word = last_word(words);
            !word.is_empty() && !written.contains(&word.to_lowercase())
        };
        // `e.g.`, `...`, `C::`, `tableView:cell:`, a Greek question and `Version 2.` end so.
        if short
            || last.contains(mark)
            || (mark == '.' && (last.contains(char::is_numeric) || shortens()))
            || (mark == ';' && last.ends_with(is_greek))
            || (matches!(mark, ':' | ';') && NAMED.is_match(text))
        {
            continue;
        }
        report.add(
            Id::HeadingPunctuation,
            heading.offset + words.len(),
            format!("the heading ends with {mark}"),
            format!("delete the {mark}"),
        );
    }
}

/// Return whether `letter` is a Greek one, after which `;` is a question mark.
fn is_greek(letter: char) -> bool {
    matches!(letter, '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}')
}

/// Check that each section holds something before the next heading of its level or of a higher one.
/// The last section of the page may be filled by a site, a heading that opens it is its title, and
/// one with a link leads to the text.
fn empty_sections(page: &Page, report: &mut Report) {
    let title = page.first.as_ref().map(|first| first.offset);
    for pair in page.headings.windows(2) {
        let [heading, next] = pair else { continue };
        if !(heading.top && next.top) || next.level > heading.level {
            continue;
        }
        let source = &page.source;
        let lines = source.line_of(heading.end) + 1..source.line_of(next.offset);
        let empty = source.lines[lines].iter().all(|range| {
            let line = &source.text[range.clone()];
            let defined = &source.defined;
            let own = defined.binary_search_by_key(&range.start, |defined| defined.offset);
            line.trim().is_empty()
                || RULE.is_match(line)
                || own.is_ok_and(|own| {
                    let own = &defined[own];
                    own.label.starts_with('^') || source.leads(own)
                })
        });
        let span = heading.offset..heading.end;
        let link = page
            .links
            .partition_point(|link| link.span.start < span.start);
        // `::: module.name` brings in the documentation of this module.
        let filled = heading.text.contains(char::from(HIDDEN))
            || heading.text.trim_start().starts_with(":::")
            || (heading.level == 1 && title == Some(heading.offset))
            || page
                .links
                .get(link)
                .is_some_and(|link| span.contains(&link.span.start));
        if empty && !filled && !VERSION.is_match(&heading.text) {
            report.add(
                Id::SectionEmpty,
                heading.offset,
                format!(
                    "nothing is written between this heading and the next one, on line {}",
                    page.source.line_of(next.offset) + 1
                ),
                "write the section, or delete its heading",
            );
        }
    }
}

/// Check that no heading is all in bold. One in italics may be the title of a work or the name of a
/// species.
fn covered(page: &Page, report: &mut Report) {
    for heading in page.headings.iter().filter(|heading| heading.top) {
        let Some(range) = &heading.covered else {
            continue;
        };
        let marks = &page.source.text[range.start..range.start + 2];
        let fix = if marks.starts_with('_') {
            format!("delete the {marks} around it, or put it between backticks if it is code")
        } else {
            format!("delete the {marks} around it")
        };
        report.add(
            Id::HeadingBold,
            range.start,
            "the whole heading is in bold",
            fix,
        );
    }
}
