//! The checks of the blocks of a page: code, comments, raw HTML, tables, footnotes.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::catalog::Id;
use super::page::{Code, Page, markup};
use super::source::{HIDDEN, into_text, overwrite};
use super::{Report, Spot};
use crate::blocks::{html_block_end, html_block_tag, indentation, is_blank, is_table_separator};
use crate::table::Pipes;
use crate::{blocks, html, table};

/// The languages whose code may show a fence: Markdown, and text of any kind.
const SHOWING_FENCES: [&str; 11] = [
    "",
    "console",
    "diff",
    "html",
    "markdown",
    "md",
    "mdx",
    "plain",
    "plaintext",
    "text",
    "txt",
];
/// Markdown in a line of raw HTML: bold, a link or an image, inline code, a heading, a fence.
static MARKDOWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\*\*[^\s*](?:[^*]*[^\s*])?\*\*|!?\[[^\[\]]*\]\([^()\s]*[./:#][^()\s]*\)|`[^`]+`|^\s*#{1,6} +\S|^\s*```",
    )
    .expect("a valid pattern")
});
/// A footnote definition with nothing after it.
static EMPTY_FOOTNOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ >]*(\[\^[^\[\]\s]+\]):\s*$").expect("a valid pattern"));

/// Check the blocks of `page`.
pub(super) fn check(page: &Page, report: &mut Report) {
    comments(page, report);
    raw_html(page, report);
    tables(page, report);
    table_headers(page, report);
    footnotes(page, report);
    elements(page, report);
    for code in &page.codes {
        if code.node.fenced && code.node.info.trim().is_empty() {
            let fence = fence_of(code);
            report.add(
                Id::CodeLanguage,
                code.offset,
                "the code block does not name its language",
                format!("write it after the {fence}, such as {fence}sh, or {fence}text for none"),
            );
        }
    }
}

/// Return the first code block that is not the one its author meant, `None` without one: every
/// fence below it opens a block where one should close, and the text between them reads as code.
pub(super) fn misread(page: &Page) -> Option<Spot> {
    let mut fenced = page.codes.iter().filter(|code| code.node.fenced).peekable();
    while let Some(code) = fenced.next() {
        let fence = fence_of(code);
        let spot = |id, message: String, fix: String| Spot {
            offset: code.offset,
            id,
            message,
            fix,
        };
        if let Some(line) = inner_fence(code) {
            let line = page.source.line_of(code.offset) + 2 + line;
            let info = code.node.info.trim().trim_start_matches(['{', '.', ' ']);
            let language = info
                .split([' ', ',', '}'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let longer = format!("{fence}{}", &fence[..1]);
            if !SHOWING_FENCES.contains(&language.as_str()) {
                return Some(spot(
                    Id::FenceUnclosed,
                    format!("the code block is not closed before another one opens on line {line}"),
                    format!(
                        "write {fence} alone on a line where the code ends, or open and close the \
                         block with {longer} if line {line} is part of the code"
                    ),
                ));
            }
            let next = fenced.peek();
            if next.is_some_and(|next| next.node.info.trim().is_empty()) {
                return Some(spot(
                    Id::FenceNested,
                    format!("the code block that opens on line {line} closes this one"),
                    format!("open and close this block with {longer}"),
                ));
            }
        }
        if !code.node.closed {
            return Some(spot(
                Id::FenceUnclosed,
                "the code block is never closed".to_owned(),
                format!(
                    "write {fence} alone on a line where the code ends, indented as the opening one"
                ),
            ));
        }
    }
    None
}

/// Return the fence `code` opens with.
fn fence_of(code: &Code) -> String {
    char::from(code.node.fence_char)
        .to_string()
        .repeat(code.node.fence_length)
}

/// Return the index, in the lines of `code`, of the first one that opens a code block too: a fence
/// as long as its own at least, with a language after it and code under it. Without code, it may be
/// all the block shows.
fn inner_fence(code: &Code) -> Option<usize> {
    let mut lines = code.node.literal.lines();
    let index = lines.position(|line| {
        blocks::opening_fence(line).is_some_and(|marker| {
            let info = line.trim_start()[marker.len()..].trim_start();
            marker.starts_with(char::from(code.node.fence_char))
                && marker.len() >= code.node.fence_length
                && indentation(line) <= 3
                && info.starts_with(|first: char| first.is_ascii_alphanumeric() || first == '{')
        })
    })?;
    lines.any(|line| !is_blank(line)).then_some(index)
}

/// Return `count` with the word for that many cells.
fn cells(count: usize) -> String {
    match count {
        1 => "1 cell".to_owned(),
        _ => format!("{count} cells"),
    }
}

/// Return the pipes that split a row of `page` into cells.
fn pipes_of(page: &Page) -> Pipes {
    if page.flavor.site.is_none() {
        Pipes::All
    } else {
        Pipes::OutsideCode
    }
}

/// Check that each comment is closed. The first one that is not hides the rest of the page.
fn comments(page: &Page, report: &mut Report) {
    let text = &page.source.text;
    let last = text.rfind("-->").unwrap_or(0);
    let blocks = page.html.iter().filter_map(|block| {
        let html = &text[block.clone()];
        (html.starts_with("<!--") && !html.contains("-->")).then_some(block.start)
    });
    // In a paragraph, the opening of such a comment is text.
    let inline = page
        .lines_of(&page.prose)
        .filter_map(|(offset, line)| Some(offset + line.find("<!--")?));
    let open = blocks.chain(inline).filter(|&offset| offset >= last).min();
    if let Some(offset) = open {
        report.add(
            Id::CommentUnclosed,
            offset,
            "the comment is never closed",
            "write --> where the comment ends",
        );
    }
}

/// Check that no raw HTML holds Markdown: the first one of each block is reported.
fn raw_html(page: &Page, report: &mut Report) {
    let flavor = page.flavor;
    for block in &page.html {
        let html = &page.source.text[block.clone()];
        if html.starts_with("<!--") || (flavor.md_in_html && html::names_markdown(html)) {
            continue;
        }
        let mut read = html.len();
        if flavor.site.is_some() {
            // Python-Markdown reads Markdown past the end tag of the element, and around an element
            // that is no block.
            let lines: Vec<&str> = html.split('\n').collect();
            if html_block_tag(lines[0]).is_none() {
                continue;
            }
            let end = html_block_end(&lines, 0, 0).map_or(lines.len(), |(end, _)| end);
            read = lines[..end].iter().map(|line| line.len() + 1).sum();
        }
        let mut bytes = html.as_bytes().to_vec();
        for range in markup(html) {
            overwrite(&mut bytes, range, HIDDEN);
        }
        let shown = into_text(bytes);
        let mut start = 0;
        for line in shown.split('\n') {
            if start >= read {
                break;
            }
            if let Some(found) = MARKDOWN.find(line) {
                let indent = found.as_str().len() - found.as_str().trim_start().len();
                let fix = match (flavor.site.is_some(), flavor.md_in_html) {
                    (true, true) => "add the attribute markdown to the tag, such as <div markdown>",
                    (true, false) => {
                        "write it in HTML, or enable md_in_html in mkdocs.yml and add the \
                         attribute markdown to the tag, such as <div markdown>"
                    }
                    (false, _) => {
                        "put a blank line above it and one below it, or write it in HTML, such as \
                         <strong> for **"
                    }
                };
                report.add(
                    Id::HtmlMarkdown,
                    block.start + start + found.start() + indent,
                    "this Markdown is inside an HTML block and is shown as typed",
                    fix,
                );
                break;
            }
            start += line.len() + 1;
        }
    }
}

/// Check that each row of a table has the cells of its header, and that no row is apart from it. A
/// Jinja tag may write cells, or none.
fn tables(page: &Page, report: &mut Report) {
    let pipes = pipes_of(page);
    for table in &page.tables {
        let told = |row: &&Range<usize>| !page.holds_jinja((*row).clone());
        let header = table.rows.first().filter(told);
        let rows = table.rows.iter().filter(|_| header.is_some()).filter(told);
        for row in rows {
            let text = &page.source.text[row.clone()];
            let count = table::cell_count(text, pipes);
            // A row without a first pipe, such as `a | b |`, may end on an empty cell.
            let typed = text.trim();
            let open = !typed.starts_with('|') && typed.ends_with('|');
            if count == table.columns
                || (count == 1 && table.columns > 1)
                || (open && count + 1 == table.columns)
            {
                continue;
            }
            let columns = table.columns;
            let message = format!("the row has {} and the header has {columns}", cells(count));
            let fix = if count < columns {
                format!("add cells at the end of the row, even empty: the header has {columns}")
            } else if table::cell_count(text, Pipes::OutsideCode) == columns {
                "write \\| for each | inside code: it starts a new cell on GitHub".to_owned()
            } else {
                format!(
                    "keep only {}, or add a column to the header and to the line under it; write \
                     \\| for a | that is text",
                    cells(columns)
                )
            };
            report.add(Id::TableCells, row.start, message, fix);
        }
        if let Some(offset) = table.apart {
            report.add(
                Id::TableRowApart,
                offset,
                "a blank line separates this row from its table",
                "delete the blank line above it",
            );
        }
    }
}

/// Check that a line under the header of a table has as many cells: with another count, the table
/// is a paragraph.
fn table_headers(page: &Page, report: &mut Report) {
    let pipes = pipes_of(page);
    for paragraph in &page.paragraphs {
        if page.holds_jinja(paragraph.span.clone()) {
            continue;
        }
        let mut above: Option<&str> = None;
        let mut start = paragraph.span.start;
        for line in page.source.text[paragraph.span.clone()].split('\n') {
            let row = line.trim_matches([' ', '\t', '>']);
            let split = table::split_cells(row);
            let header = above
                .filter(|above| above.contains('|') && !is_table_separator(above))
                .filter(|_| is_table_separator(row))
                .filter(|_| split.iter().all(|cell| table::is_separator_cell(cell)))
                .map(|above| table::cell_count(above, pipes))
                .filter(|&count| count != split.len());
            if let Some(count) = header {
                report.add(
                    Id::TableCells,
                    start + line.len() - line.trim_start_matches([' ', '\t', '>']).len(),
                    format!(
                        "this line has {} and the header above it has {count}: the table is shown \
                         as text",
                        cells(split.len())
                    ),
                    format!(
                        "write {} of dashes: |{}",
                        cells(count),
                        "---|".repeat(count)
                    ),
                );
            }
            above = Some(row);
            start += line.len() + 1;
        }
    }
}

/// Check that each footnote has a text: after its label, or indented under it.
fn footnotes(page: &Page, report: &mut Report) {
    let lines: Vec<&str> = page
        .source
        .lines
        .iter()
        .map(|line| &page.visible[line.clone()])
        .collect();
    for (index, line) in lines.iter().enumerate() {
        let Some(captures) = EMPTY_FOOTNOTE.captures(line) else {
            continue;
        };
        let below = &lines[index + 1..];
        let next = below.iter().position(|line| !is_blank(line));
        // MkDocs reads a line right under the label as the text.
        let text = next.is_some_and(|next| {
            let line = below[next];
            let definition = line.trim_start().starts_with("[^");
            indentation(line) >= 2 || (next == 0 && !definition)
        });
        if !text {
            let label = captures.get(1).expect("the pattern has a group");
            report.add(
                Id::FootnoteEmpty,
                page.source.lines[index].start + label.start(),
                format!("the footnote {} has no text", label.as_str()),
                "write its text after the colon, or delete the footnote and what refers to it",
            );
        }
    }
}

/// Check that raw HTML has no element but those the settings allow.
fn elements(page: &Page, report: &mut Report) {
    let checks = report.checks;
    let Some(allowed) = &checks.settings.elements else {
        return;
    };
    for element in &page.elements {
        let name = &element.name;
        if !allowed.contains(&name.to_ascii_lowercase()) {
            report.add(
                Id::HtmlElement,
                element.offset,
                format!("the HTML element <{name}> is not allowed in the settings"),
                "write it in Markdown, or between backticks if the reader should see the tag",
            );
        }
    }
}
