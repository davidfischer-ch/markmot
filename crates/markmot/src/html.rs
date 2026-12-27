//! The lines of a raw HTML block, as Python-Markdown's `md_in_html` reads one.
//!
//! An element opening the block on a line of its own and carrying `markdown`, `markdown="1"` or
//! `markdown="block"` holds Markdown, formatted as such between its tag lines. Any other raw HTML
//! keeps its line structure: a line holding a tag stays as written, and a line of text past the
//! width is broken at its spaces, never joined, never inside a tag, `<pre>`, `<code>`, `<script>`,
//! `<style>`, `<textarea>` or a comment.

use std::sync::LazyLock;

use regex::Regex;

use crate::blocks::{BLOCK_TAGS, html_block_end, indentation, is_blank, leading_spaces};
use crate::settings::LineWidth;
use crate::spaces::Place;
use crate::wrap;

/// A tag, an end tag or a comment opening somewhere in a line.
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[A-Za-z/!]").expect("a valid pattern"));

/// A line holding one opening tag and nothing else: its name and its attributes.
static OPENING_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^<([A-Za-z][A-Za-z0-9-]*)((?:\s[^<>]*)?)>$").expect("a valid pattern")
});
/// An opening tag, anywhere: its attributes.
static ANY_OPENING_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[A-Za-z][A-Za-z0-9-]*(\s[^<>]*)>").expect("a valid pattern"));
/// The `markdown` attribute and its value, if it has one.
static MARKDOWN_ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|\s)markdown(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?(?:\s|$)"#)
        .expect("a valid pattern")
});
/// The block-level tags `md_in_html` gives only span-level parsing.
const SPAN_TAGS: &[&str] = &[
    "address", "dd", "dt", "h1", "h2", "h3", "h4", "h5", "h6", "legend", "li", "p", "summary",
    "td", "th",
];
/// The block-level tags `md_in_html` never parses the content of.
const RAW_TAGS: &[&str] = &[
    "canvas", "math", "option", "pre", "script", "style", "textarea",
];

/// Return the name, lowercased, of the element whose opening tag `line` holds and nothing else, and
/// whether `md_in_html` reads the Markdown in it: its attribute `markdown` is not `0`.
pub(crate) fn opening_tag(line: &str) -> Option<(String, bool)> {
    let captures = OPENING_TAG.captures(line.trim())?;
    let reads = markdown_value(&captures[2]).is_some_and(|value| value != "0");
    Some((captures[1].to_ascii_lowercase(), reads))
}

/// Return whether an opening tag of `html` has the attribute `markdown`, whatever its value: with
/// `0`, its author wants the text as typed.
pub(crate) fn names_markdown(html: &str) -> bool {
    ANY_OPENING_TAG
        .captures_iter(html)
        .any(|tag| markdown_value(&tag[1]).is_some())
}

/// Return the value of the attribute `markdown` among `attributes`, `1` when it has none, `None`
/// without the attribute.
fn markdown_value(attributes: &str) -> Option<&str> {
    let attribute = MARKDOWN_ATTRIBUTE.captures(attributes)?;
    let value = (1..=3).find_map(|group| attribute.get(group));
    Some(value.map_or("1", |value| value.as_str()))
}

/// Return the lines of the raw HTML block `lines` formatted, prose filled to `width`, the Markdown
/// of an element `md_in_html` reads formatted by `markdown` when `md_in_html`.
pub(crate) fn format(
    lines: &[&str],
    width: LineWidth,
    md_in_html: bool,
    markdown: &dyn Fn(&[&str], LineWidth) -> Vec<String>,
) -> Vec<String> {
    let mut output = Vec::new();
    let mut rest = lines;
    if md_in_html && let Some(close) = markdown_element_end(lines) {
        output.push(lines[0].to_owned());
        let content = &lines[1..close];
        // Content indented, or holding HTML of its own, reads differently once moved: it is kept
        // as written.
        let movable = content.iter().all(|line| {
            is_blank(line) || !(line.starts_with(' ') || line.trim_start().starts_with('<'))
        });
        if !movable {
            output.extend(content.iter().map(|line| (*line).to_owned()));
            output.extend(keep_lines(&lines[close..], width));
            return output;
        }
        if content.first().is_some_and(|line| is_blank(line)) {
            output.push(String::new());
        }
        if content.iter().any(|line| !is_blank(line)) {
            output.extend(markdown(content, width));
        }
        if content.len() > 1 && content.last().is_some_and(|line| is_blank(line)) {
            output.push(String::new());
        }
        rest = &lines[close..];
    }
    // CommonMark ends a raw HTML block at a blank line and reads Markdown past it: a block spanning
    // one, with a line past it whose breaks matter there (a table row, a heading, a list item, a
    // quote, a fence, a link definition, indented code, a hard line break), is kept as written from
    // that blank line on.
    let past_blank = rest.iter().skip_while(|line| !is_blank(line)).any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with(['|', '#', '>', '*', '-', '+', '`', '~', '['])
            || trimmed.starts_with(|character: char| character.is_ascii_digit())
            || (!is_blank(line) && (indentation(line) >= 4 || line.ends_with("  ")))
    });
    if past_blank {
        let blank = rest
            .iter()
            .position(|line| is_blank(line))
            .unwrap_or(rest.len());
        output.extend(keep_lines(&rest[..blank], width));
        output.extend(rest[blank..].iter().map(|line| (*line).to_owned()));
        return output;
    }
    output.extend(keep_lines(rest, width));
    output
}

/// Return the index of the line closing the element that opens `lines` when `md_in_html` reads
/// Markdown in it: its opening tag alone on the first line, carrying `markdown` with a value that
/// makes its content blocks of Markdown, and its end tag alone on a line below.
fn markdown_element_end(lines: &[&str]) -> Option<usize> {
    let captures = OPENING_TAG.captures(lines[0].trim())?;
    let name = captures[1].to_ascii_lowercase();
    let value = markdown_value(&captures[2])?;
    let span = SPAN_TAGS.contains(&name.as_str());
    let block = BLOCK_TAGS.contains(&name.as_str()) && !RAW_TAGS.contains(&name.as_str());
    let reads_blocks = match value {
        "1" | "markdown" => block && !span,
        "block" => block,
        _ => false,
    };
    if !reads_blocks {
        return None;
    }
    let (end, _) = html_block_end(lines, 0, lines.len())?;
    let close = end.checked_sub(1).filter(|&close| close > 0)?;
    lines[close]
        .trim()
        .eq_ignore_ascii_case(&format!("</{name}>"))
        .then_some(close)
}

/// Return `lines` of raw HTML with their line structure kept: each line as written, but a line of
/// text past `width`, where `Place::holds_lines` lets a line break in, broken at its spaces behind
/// its own indentation when that leaves room (`LineWidth::filled`). `attr_list` reads no attribute
/// list on two lines: a line that has one stays whole.
fn keep_lines(lines: &[&str], width: LineWidth) -> Vec<String> {
    let mut output = Vec::new();
    let mut place = Place::default();
    for &line in lines {
        let held = place.holds_lines();
        place.read(line);
        let indent = leading_spaces(line);
        let Some(width) = width
            .filled(indent)
            .filter(|&width| line.trim_end().chars().count() > width)
            .filter(|_| !held && !TAG.is_match(line) && !wrap::holds_attribute_list(line))
        else {
            output.push(line.to_owned());
            continue;
        };
        let indent = " ".repeat(indent);
        let words = line
            .split(wrap::is_break_space)
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect();
        output.extend(wrap::fill_words(words, &indent, &indent, width));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &[&str], _: LineWidth) -> Vec<String> {
        vec!["MARKDOWN".to_owned()]
    }

    #[test]
    fn markdown_in_a_block_element_is_formatted_and_span_elements_are_kept() {
        let lines = ["<div markdown>", "text", "</div>"];
        assert_eq!(
            format(&lines, LineWidth::default(), true, &none),
            ["<div markdown>", "MARKDOWN", "</div>"]
        );
        assert_eq!(format(&lines, LineWidth::default(), false, &none), lines);
        let span = ["<p markdown=\"1\">", "text", "</p>"];
        assert_eq!(format(&span, LineWidth::default(), true, &none), span);
        let block = ["<details markdown=\"block\">", "text", "</details>"];
        assert_eq!(
            format(&block, LineWidth::default(), true, &none)[1],
            "MARKDOWN"
        );
    }

    #[test]
    fn a_long_line_of_a_tag_across_lines_stays() {
        let long = "word ".repeat(30);
        let lines = ["<div title=\"a", &long, "b\"", &long, ">", "</div>"];
        assert_eq!(format(&lines, LineWidth::default(), true, &none), lines);
    }

    #[test]
    fn a_long_line_of_text_breaks_at_spaces_outside_pre_and_comments() {
        let long = format!("  {}", "word ".repeat(30).trim_end());
        let lines = [
            "<div>",
            long.as_str(),
            "<pre>",
            long.as_str(),
            "</pre>",
            "</div>",
        ];
        let formatted = format(&lines, LineWidth::default(), true, &none);
        assert_eq!(formatted.len(), 7);
        assert!(formatted[1].starts_with("  word") && formatted[2].starts_with("  word"));
        assert_eq!(formatted[4], long);
    }
}
