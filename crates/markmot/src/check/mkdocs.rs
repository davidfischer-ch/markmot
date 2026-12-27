//! The checks of what GitHub and GitLab read, and a MkDocs site shows as text.
//!
//! Python-Markdown reads such a mark with an extension, or not at all. Nothing is reported when an
//! extension, a plugin or a hook that markmot does not know may read it.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::blocks::MARKDOWN;
use super::catalog::Id;
use super::page::{Between, Code, Joined, Mark, Numbered, Page, markup};
use super::source::{HIDDEN, into_text, is_within, overwrite};
use crate::blocks::{
    BLOCK_TAGS, CALLOUT, fence_end, html_block_end, html_block_tag, html_closes, indentation,
    is_blank, is_container_line, is_heading, opening_fence, opens_admonition,
};
use crate::flavor::{Fences, Marks};
use crate::joined::introduces_list;
use crate::{html, wrap};

/// An option that `pymdownx.superfences` reads after the language, and `tab`, which its first
/// versions read.
static FENCE_OPTION: LazyLock<Regex> = LazyLock::new(|| {
    let lines = r"\d+(?:-\d+)?(?:[ \t]+\d+(?:-\d+)?)*";
    Regex::new(&format!(
        r#"^(?:(?:tab|title|title_mode)(?:=.*)?|linenums=["']\d.*|hl_lines=["']{lines}["'])$"#
    ))
    .expect("a valid pattern")
});
/// What `fenced_code` reads after a fence, but for what is between braces.
static PLAIN_FENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\.?[\w#.+-]*\s*(?:hl_lines=(?:"[^"]*"|'[^']*'))?$"#).expect("a valid pattern")
});
/// The language after a fence, at the start of what follows it.
static LANGUAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\.?([\w#.+-]+)").expect("a valid pattern"));
/// The options after the language, as `pymdownx.superfences` reads them.
static OPTIONS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(?:\s*[A-Za-z][A-Za-z0-9_]*(?:="[^"]*"|='[^']*')?(?:\s|$))+$"#)
        .expect("a valid pattern")
});
/// One of these options.
static OPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[A-Za-z][A-Za-z0-9_]*(?:="[^"]*"|='[^']*')?"#).expect("a valid pattern")
});

/// The name of a tag, after the `/` of an end tag.
static TAG_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^<(/?)([A-Za-z][A-Za-z0-9-]*)").expect("a valid pattern"));

/// Where to add an extension.
const EXTENSIONS: &str = "to markdown_extensions in mkdocs.yml";

/// An element of raw HTML, with what MkDocs shows as typed in it: up to its end tag, past the blank
/// lines where CommonMark reads Markdown again.
struct Raw {
    /// Its bytes.
    span: Range<usize>,
    /// Whether an end tag closes it.
    closed: bool,
}

/// Check `page`, one of a MkDocs site.
pub(super) fn check(page: &Page, report: &mut Report) {
    let Some(site) = &page.flavor.site else {
        return;
    };
    let raw = raw_elements(page);
    let tables = page.tables.iter();
    let tables = tables.filter_map(|table| Some(table.rows.first()?.start));
    let mut blocks: Vec<usize> = page.lists.iter().copied().chain(tables).collect();
    blocks.sort_unstable();
    for element in raw.iter().filter(|element| element.closed) {
        markdown_in(element, &blocks, page, report);
    }
    let Some(marks) = site.marks() else {
        return;
    };
    if page.is_template() {
        return;
    }
    let raw: Vec<Range<usize>> = raw.into_iter().map(|element| element.span).collect();
    let is_read = |offset: usize| !is_within(&raw, offset);
    let runs = runs_of_lines(page);
    // Whether the block at `offset` is the first one of its run: under an item with no blank line
    // between them, Python-Markdown reads it in the item.
    let opens_run = |offset: usize| {
        let line = page.source.line_of(offset);
        runs[line] == line
    };
    for block in page.joined.iter().filter(|block| is_read(block.offset)) {
        if opens_run(block.above.start) && is_apart(block.above.start, page) {
            blank_line(block, marks, page, report);
        }
    }
    // The lists whose numbers are right on MkDocs, once the advice is followed.
    let mut right = HashSet::new();
    for list in page.numbered.iter().filter(|list| is_read(list.offset)) {
        let above = list.above.as_ref();
        if opens_run(list.offset)
            && above.is_none_or(|above| opens_run(above.start))
            && number(list, &right, marks, page, report)
        {
            right.insert(list.offset);
        }
    }
    for code in page.codes.iter().filter(|code| is_read(code.offset)) {
        fence(code, marks, page, report);
    }
    let mut labels = HashSet::new();
    for (mark, span) in &page.marks {
        let text = &page.source.text[span.clone()];
        if is_read(span.start) && (*mark != Mark::Footnote || labels.insert(text)) {
            shown(*mark, span.start, text, marks, report);
        }
    }
}

/// Return, for each line of `page`, the index of the first line of the run it is in: lines with no
/// blank one between them, those of a code block aside. Python-Markdown reads a run as one block,
/// but for a heading and the title of an admonition, which end one.
fn runs_of_lines(page: &Page) -> Vec<usize> {
    let source = &page.source;
    let mut starts: Vec<usize> = (0..source.lines.len()).collect();
    let mut codes = page.codes.iter().map(|code| {
        let first = source.line_of(code.offset);
        first..first + code.node.literal.matches('\n').count() + 1
    });
    let mut code = codes.next();
    for index in 1..starts.len() {
        while code.as_ref().is_some_and(|code| code.end < index) {
            code = codes.next();
        }
        let in_code = code
            .as_ref()
            .is_some_and(|code| code.contains(&(index - 1)));
        let above = without_prefix(&source.text[source.lines[index - 1].clone()]);
        let ends = above.is_empty()
            || above.starts_with('#')
            || opens_admonition(above)
            || above.bytes().all(|byte| matches!(byte, b'-' | b'=' | b' '));
        if in_code || !ends {
            starts[index] = starts[index - 1];
        }
    }
    starts
}

/// Return `line` without its indentation and the `>` of its quotes.
fn without_prefix(line: &str) -> &str {
    line.trim_start_matches([' ', '\t', '>'])
}

/// Return the elements of `page` that MkDocs shows as they are typed, in order and apart. Raw HTML
/// indented by four spaces, or in a quote, is read as a part of a paragraph.
fn raw_elements(page: &Page) -> Vec<Raw> {
    let source = &page.source;
    let mut found: Vec<Raw> = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    for block in &page.html {
        if found.last().is_some_and(|last| block.start < last.span.end) {
            continue;
        }
        let index = source.line_of(block.start);
        let start = source.lines[index].start;
        let indent = &source.text[start..block.start];
        let opens = indent.len() < 4
            && indent.bytes().all(|byte| byte == b' ')
            && html_block_tag(&source.text[start..source.lines[index].end])
                .is_some_and(|tag| tag != "!--");
        if !opens {
            continue;
        }
        if lines.is_empty() {
            let text = source.lines.iter();
            lines = text.map(|line| &source.text[line.clone()]).collect();
        }
        let Some((end, _)) = html_block_end(&lines, index, 0) else {
            continue;
        };
        let span = start..source.lines[end - 1].end;
        if page.flavor.md_in_html && html::names_markdown(&source.text[span.clone()]) {
            continue;
        }
        found.push(Raw {
            span,
            closed: html_closes(&lines, index, end),
        });
    }
    found
}

/// Check that `element` holds no Markdown: the first mark is reported, or the first of `blocks`,
/// the lists and the tables of the page in order. A code block at the start of a line is read
/// before the HTML around it.
fn markdown_in(element: &Raw, blocks: &[usize], page: &Page, report: &mut Report) {
    let span = &element.span;
    let html = &page.source.text[span.clone()];
    let mut bytes = html.as_bytes().to_vec();
    for range in markup(html) {
        overwrite(&mut bytes, range, HIDDEN);
    }
    let masked = into_text(bytes);
    let lines: Vec<&str> = masked.split('\n').collect();
    let (mut index, mut start) = (0, span.start);
    let mut first = None;
    while index < lines.len() && first.is_none() {
        let line = lines[index];
        let fence = opening_fence(line).filter(|_| indentation(line) == 0);
        let next = fence.map_or(index + 1, |marker| fence_end(&lines, index, marker));
        if fence.is_none() {
            first = MARKDOWN.find(line).map(|found| {
                let text = found.as_str();
                start + found.start() + text.len() - text.trim_start().len()
            });
        }
        start += lines[index..next]
            .iter()
            .map(|line| line.len() + 1)
            .sum::<usize>();
        index = next;
    }
    let block = blocks[blocks.partition_point(|&block| block < span.start)..].first();
    let block = block.copied().filter(|block| *block < span.end);
    let Some(offset) = block.into_iter().chain(first).min() else {
        return;
    };
    let tags = tags_around(&page.source.text[span.start..offset]);
    // Such an element shows its text as it is typed.
    if tags
        .iter()
        .any(|tag| matches!(tag.as_str(), "pre" | "script" | "style" | "textarea"))
    {
        return;
    }
    let tags: Vec<String> = tags.iter().map(|tag| format!("<{tag}>")).collect();
    let inner = tags
        .last()
        .map_or("div", |tag| tag.trim_matches(['<', '>']));
    let attribute = format!(
        "add the attribute markdown to {}, as in <{inner} markdown>",
        tags.join(" and ")
    );
    let fix = if page.flavor.md_in_html {
        attribute
    } else {
        format!("write it in HTML, or enable md_in_html in mkdocs.yml and {attribute}")
    };
    report.add(
        Id::HtmlMarkdown,
        offset,
        "this Markdown is inside an HTML block and is shown as typed",
        fix,
    );
}

/// Return the block-level elements that `html`, raw HTML up to a place in it, leaves open there,
/// the outer one first: `md_in_html` reads the Markdown of each one by its own attribute.
fn tags_around(html: &str) -> Vec<String> {
    let mut open: Vec<String> = Vec::new();
    for range in markup(html) {
        let Some(tag) = TAG_NAME.captures(&html[range]) else {
            continue;
        };
        let name = tag[2].to_ascii_lowercase();
        if !BLOCK_TAGS.contains(&name.as_str()) || name == "hr" {
            continue;
        }
        if tag[1].is_empty() {
            open.push(name);
        } else if let Some(last) = open.iter().rposition(|other| *other == name) {
            open.truncate(last);
        }
    }
    open
}

/// Return whether the block at `offset` has a blank line above it, or a heading of its container:
/// it is no part of the block above it.
fn is_apart(offset: usize, page: &Page) -> bool {
    let source = &page.source;
    let line = source.line_of(offset);
    let Some(above) = line.checked_sub(1) else {
        return true;
    };
    let parted = |index: usize| {
        let line = &source.text[source.lines[index].clone()];
        let text = line.trim_start_matches([' ', '>']);
        (line.len() - text.len(), text)
    };
    let (column, text) = parted(above);
    is_blank(text) || is_heading(text) && column == parted(line).0
}

/// Return whether `text`, a paragraph over a list, is a callout of the extension `callouts` that a
/// blank line would not repair: outside a quote, the callout ends at the blank line. In a quote,
/// what follows its title may open a list of its own.
fn is_callout_past_repair(text: &str, quoted: bool) -> bool {
    let text = text.trim_start_matches(['!', '?', ' ']);
    let content = CALLOUT
        .find(text)
        .map(|title| text[title.end()..].trim_start());
    content.is_some_and(|content| !quoted || !content.starts_with(char::is_alphabetic))
}

/// Check that a blank line parts `block` from the one above it, where the site needs it.
fn blank_line(block: &Joined, marks: Marks, page: &Page, report: &mut Report) {
    let read = (block.items.is_some() && marks.joined_lists)
        // `pymdownx.superfences` leaves the code and the line under it in one block.
        || (block.under_code && marks.fences == Fences::Plain)
        || (block.nested && !page.flavor.lists.nest_at_four);
    let above = &page.source.text[block.above.clone()];
    let line = &page.source.lines[page.source.line_of(block.offset)];
    let quoted = page.source.text[line.clone()].trim_start().starts_with('>');
    let titled = page.flavor.callouts && is_callout_past_repair(above, quoted);
    if read || titled || (!block.under_code && !is_plain(above)) {
        return;
    }
    let name = if block.items.is_some() {
        "list"
    } else {
        "table"
    };
    let touched = if block.under_code {
        "code block"
    } else {
        "paragraph"
    };
    let introduced = block.under_code || introduces_list(above);
    let fix = if block.items == Some(1) && !introduced {
        "put a blank line above it, or join it to the line above if it is no list"
    } else {
        "put a blank line above it"
    };
    report.add(
        Id::BlankLineMissing,
        block.offset,
        format!("MkDocs shows this {name} as text, because it touches the {touched} above it"),
        fix,
    );
}

/// Return whether no line of `paragraph` is one that a tag of Jinja or a plugin may write.
fn is_plain(paragraph: &str) -> bool {
    !paragraph.contains(char::from(HIDDEN))
        && !paragraph
            .split('\n')
            .map(without_prefix)
            .any(|line| is_container_line(line) || opens_admonition(line))
}

/// Check that MkDocs numbers `list` as it is written, and return whether it does, or will once
/// what is above it is indented. `right` are the lists above it of which this is true.
fn number(
    list: &Numbered,
    right: &HashSet<usize>,
    marks: Marks,
    page: &Page,
    report: &mut Report,
) -> bool {
    let text = &page.source.text;
    let above = list
        .above
        .clone()
        .map_or("", |above| &text[above.start..list.offset]);
    // What a tag or an inclusion writes may be nothing: the list then goes on.
    let unknown = above.contains(char::from(HIDDEN))
        || above.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("{!")
                || wrap::SNIPPET_LINE.is_match(line)
                || wrap::ABBREVIATION.is_match(line)
        });
    if marks.numbers || list.start < 2 || unknown {
        return list.start == 1 && !unknown;
    }
    let start = list.start;
    // Without `pymdownx.superfences`, a code block that is indented is shown as text.
    let indents = page.flavor.lists.nest_at_four
        && list.follows.is_some_and(|(above, between)| {
            let reads = match between {
                Between::Text => true,
                Between::Code => marks.fences != Fences::Plain,
                Between::Any => false,
            };
            reads && right.contains(&above)
        });
    let fix = if indents {
        format!(
            "indent by four spaces what is between it and item {}, or add sane_lists {EXTENSIONS}",
            start - 1
        )
    } else if list.items == 1 && list.follows.is_none() {
        format!("add sane_lists {EXTENSIONS}, or write {start}\\. if it is no list")
    } else {
        format!("add sane_lists {EXTENSIONS}")
    };
    report.add(
        Id::ListNumber,
        list.offset,
        format!("this list starts at {start}, and MkDocs numbers it from 1"),
        fix,
    );
    indents
}

/// Check that MkDocs reads the first line of `code`.
fn fence(code: &Code, marks: Marks, page: &Page, report: &mut Report) {
    let line = &page.source.lines[page.source.line_of(code.offset)];
    let before = &page.source.text[line.start..code.offset];
    let after = &page.source.text[code.offset..line.end];
    let Some(marker) = opening_fence(after) else {
        return;
    };
    let info = after.trim_start()[marker.len()..].trim();
    // Without code, the text after the fence is meant as the code. A fence on the line of a marker
    // is read by none of them.
    let unsure = !code.node.fenced
        || !code.node.closed
        || code.node.literal.trim().is_empty()
        || info.contains(char::from(HIDDEN))
        || before
            .bytes()
            .any(|byte| !matches!(byte, b' ' | b'\t' | b'>'));
    if unsure {
        return;
    }
    let superfences = format!("add pymdownx.superfences {EXTENSIONS}");
    let language = LANGUAGE.captures(info).map_or("text", |language| {
        language.get(1).expect("the pattern has a group").as_str()
    });
    let language = format!("write only the language after the fence: {marker}{language}");
    let apart = marks.fences == Fences::Plain && !before.is_empty();
    // The versions of today no longer read `tab`.
    let superfences_read = reads(info, Fences::Super { custom: false })
        && !OPTION
            .find_iter(info)
            .any(|option| option.as_str().split('=').next() == Some("tab"));
    if !apart && reads(info, marks.fences) {
        return;
    }
    let because = if apart {
        "its fence is not at the start of the line".to_owned()
    } else {
        format!("it does not read {marker}{info}")
    };
    let fix = match (apart, superfences_read) {
        (_, true) => superfences,
        (true, false) => format!("{superfences}, and {language}"),
        (false, false) => language,
    };
    let message = format!("MkDocs shows this code block as text, because {because}");
    report.add(Id::MarksShown, code.offset, message, fix);
}

/// Return whether `fences` read `info`, what follows a fence, or whether this cannot be told.
fn reads(info: &str, fences: Fences) -> bool {
    let custom = match fences {
        Fences::Any => return true,
        Fences::Plain => return info.starts_with('{') || PLAIN_FENCE.is_match(info),
        Fences::Super { custom } => custom,
    };
    let language = LANGUAGE.find(info).map_or(0, |language| language.end());
    let named = info[language..].starts_with([' ', '\t']) || language == info.len();
    let options = if named { info[language..].trim() } else { info };
    options.is_empty()
        || options.starts_with('{')
        || (OPTIONS.is_match(options)
            && OPTION
                .find_iter(options)
                .all(|option| custom || FENCE_OPTION.is_match(option.as_str())))
}

/// Check that MkDocs reads `mark`, written `text` at `offset`.
fn shown(mark: Mark, offset: usize, text: &str, marks: Marks, report: &mut Report) {
    let extension = |name: &str| format!("add {name} {EXTENSIONS}");
    let (read, written, fix) = match mark {
        Mark::Alert => (
            marks.alerts,
            text,
            extension("pymdownx.quotes, with callouts: true,"),
        ),
        Mark::Strike => (
            marks.strikes,
            "~~",
            extension("pymdownx.tilde") + ", or write <del> and </del>",
        ),
        Mark::Task => (marks.tasks, text, extension("pymdownx.tasklist")),
        Mark::Footnote => (marks.footnotes, text, extension("footnotes")),
        Mark::Break if marks.lines => (
            marks.breaks,
            "the \\ at the end of the line",
            "delete it, because nl2br already breaks the line".to_owned(),
        ),
        Mark::Break => (
            marks.breaks,
            "the \\ at the end of the line",
            "write two spaces in its place".to_owned(),
        ),
        Mark::Parenthesis => (
            marks.parentheses,
            text,
            "write a full stop in place of the ) after each number, or ".to_owned()
                + &extension("pymdownx.fancylists"),
        ),
    };
    if !read {
        // One whose definition is an address is shown as a link.
        let message = if mark == Mark::Footnote {
            format!("MkDocs does not read the footnote {written}")
        } else {
            format!("MkDocs shows {written} as text")
        };
        report.add(Id::MarksShown, offset, message, fix);
    }
}
