//! The text of a page as the checks read it, and the places in it.
//!
//! Every place is a byte offset into the text. What a check must not read is overwritten, byte for
//! byte: the offsets stay those of the page.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use comrak::nodes::NodeValue;
use comrak::{Arena, Options, parse_document};
use regex::Regex;

use super::page::without_entities;
use crate::BYTE_ORDER_MARK;
use crate::blocks::{self, IDENTIFIER, MAX_NESTING};
use crate::flavor::{Containers, Flavor};
use crate::verify::{Lifted, Renderer, Text, lift};
use crate::{html, jinja, wrap};

/// What stands for each byte of a tag or of code: a character no page holds and no syntax reads.
pub(super) const HIDDEN: u8 = 0x1A;

/// A link or a footnote definition behind the quotes and the list items holding it: its label, and
/// the first word after it.
static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t>]*(?:(?:[*+-]|[0-9]{1,9}[.)])[ \t]+)*\[([^\[\]]+)\]:[ \t]*(\S*)")
        .expect("a valid pattern")
});
/// A tag of the plugin include-markdown, which a site without mkdocs-macros does not hide.
static INCLUDED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\{%-?\s*include\b").expect("a valid pattern"));
/// The title of a front matter, in YAML, TOML or JSON.
static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)^\s*"?title"?\s*[:=]\s*\S"#).expect("a valid pattern"));

/// A page, read before its Markdown is.
pub(super) struct Source {
    /// Its text: line feeds end its lines, its front matter, the tag lines `md_in_html` reads
    /// through and the marks of its merge conflicts are blank, and its Jinja is `HIDDEN`.
    pub(super) text: String,
    /// Its text as typed, but for the ends of its lines: the columns are counted in it.
    pub(super) typed: String,
    /// The byte range of each line, its line feed left out.
    pub(super) lines: Vec<Range<usize>>,
    /// Where its front matter ends, 0 without one.
    pub(super) front: usize,
    /// Whether its front matter gives a title.
    pub(super) titled: bool,
    /// The start of each line that may bring in blocks written elsewhere, in order: Jinja alone on
    /// its line, a file included, an object mkdocstrings documents.
    injected: Vec<usize>,
    /// The lines of each merge conflict left in it, its marks included, by their indexes.
    pub(super) conflicts: Vec<Range<usize>>,
    /// The address of each link definition, by its label as `label` returns it; `None` when more
    /// than a title follows it: the line is then a text, as in `[Ann]: first item`.
    pub(super) definitions: HashMap<String, Option<String>>,
    /// The label of each footnote definition, as `label` returns it.
    pub(super) footnotes: HashSet<String>,
    /// The start of each line that reads as one of these definitions, in order: one in code or in a
    /// paragraph is none.
    pub(super) defined: Vec<Defined>,
}

/// A line that reads as the definition of a link or of a footnote.
pub(super) struct Defined {
    /// Where its label starts, at the bracket.
    pub(super) offset: usize,
    /// Its label, as `label` returns it, with the `^` of a footnote.
    pub(super) label: String,
}

impl Source {
    /// Return the page `text` read in `flavor`.
    pub(super) fn of(text: &str, flavor: &Flavor) -> Self {
        let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
        // A carriage return alone ends a line too, to CommonMark and to an editor.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines = line_ranges(&text);
        let typed: Vec<&str> = lines.iter().map(|line| &text[line.clone()]).collect();
        let front = blocks::front_matter_end(&typed).unwrap_or(0);
        let front = lines[..front].last().map_or(0, |line| line.end);
        let titled = TITLE.is_match(&text[..front]);
        let tags = jinja::ranges(&text, flavor.jinja.as_ref());

        let mut bytes = text.clone().into_bytes();
        overwrite(&mut bytes, 0..front, b' ');
        for tag in tags {
            overwrite(&mut bytes, tag, HIDDEN);
        }
        let read = into_text(bytes);
        let typed: Vec<&str> = lines.iter().map(|line| &read[line.clone()]).collect();
        let on_site = flavor.site.is_some();
        let injected = lines
            .iter()
            .zip(&typed)
            .filter(|(_, line)| injects(line, on_site))
            .map(|(range, _)| range.start)
            .collect();
        let mut bytes = read.clone().into_bytes();
        if flavor.md_in_html {
            for line in markdown_tags(&typed) {
                overwrite(&mut bytes, lines[line].clone(), b' ');
            }
        }
        let read = into_text(bytes);
        let typed: Vec<&str> = lines.iter().map(|line| &read[line.clone()]).collect();
        let fences = fenced_blocks(&read, flavor.containers);
        // The lines of the page outside its fenced blocks, by their indexes.
        let text_lines: Vec<usize> = (0..typed.len())
            .filter(|&line| !is_within(&fences, line))
            .collect();
        let (definitions, footnotes) = definitions(&typed, &text_lines);
        let defined = text_lines.iter().filter_map(|&line| {
            let name = DEFINITION.captures(typed[line])?.get(1)?;
            Some(Defined {
                offset: lines[line].start + name.start() - 1,
                label: label(name.as_str()),
            })
        });
        let defined = defined.collect();
        let conflicts = conflicts(&typed, &text_lines);
        let mut bytes = read.clone().into_bytes();
        for conflict in &conflicts {
            for line in conflict.clone().filter(|&line| is_mark(typed[line])) {
                overwrite(&mut bytes, lines[line].clone(), b' ');
            }
        }
        Self {
            text: into_text(bytes),
            typed: text,
            lines,
            front,
            titled,
            injected,
            conflicts,
            definitions,
            footnotes,
            defined,
        }
    }

    /// Return whether `defined` is the definition of a link that leads somewhere:
    /// `[//]: # (a note)` and `[comment]: <> (a note)` are comments, and a label with a sentence
    /// after it is a text.
    pub(super) fn leads(&self, defined: &Defined) -> bool {
        let address = self.definitions.get(&defined.label);
        let address = address.and_then(Option::as_deref);
        address.is_some_and(|address| !matches!(address, "" | "#"))
    }

    /// Return the index of the line holding the byte at `offset`.
    pub(super) fn line_of(&self, offset: usize) -> usize {
        self.lines
            .partition_point(|line| line.start <= offset)
            .saturating_sub(1)
    }

    /// Return whether a line from the one at `start` up to `end` may bring in blocks written
    /// elsewhere.
    pub(super) fn injects(&self, range: Range<usize>) -> bool {
        let first = self.injected.partition_point(|&line| line < range.start);
        self.injected
            .get(first)
            .is_some_and(|&line| line < range.end)
    }
}

/// Give `treat` each text of the page `text`: the page itself, then the body of each of its
/// `containers`, with the ones lifted out of it and the count of those it is in.
pub(super) fn each_text(
    text: &str,
    containers: Containers,
    mut treat: impl FnMut(&Text, &[Lifted], usize),
) {
    let mut texts = vec![(Text::of(text), 0)];
    while let Some((text, depth)) = texts.pop() {
        let (outer, lifted) = lift(&text, containers);
        treat(&outer, &lifted, depth);
        if depth < MAX_NESTING {
            texts.extend(lifted.into_iter().map(|lifted| (lifted.body, depth + 1)));
        }
    }
}

/// Return the options `comrak` reads a page of the checks with.
pub(super) fn options<'c>() -> Options<'c> {
    let mut options = Renderer::GitHub.options();
    options.extension.math_dollars = true;
    options.extension.math_dollars_block = true;
    options.extension.math_code = true;
    // A footnote nothing refers to is read as well.
    options.parse.leave_footnote_definitions = true;
    options
}

/// Return whether `index` is in one of `ranges`, which are in order and apart.
pub(super) fn is_within(ranges: &[Range<usize>], index: usize) -> bool {
    let above = ranges.partition_point(|range| range.start <= index);
    above > 0 && index < ranges[above - 1].end
}

/// Return `label` as two labels compare: whatever their case and their spaces.
pub(super) fn label(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Write `with` over the bytes of `range`, but for its spaces and the ends of its lines: a line
/// keeps the block its indentation puts it in.
pub(super) fn overwrite(bytes: &mut [u8], range: Range<usize>, with: u8) {
    for byte in &mut bytes[range] {
        if !matches!(byte, b'\n' | b' ' | b'\t') {
            *byte = with;
        }
    }
}

/// Return the text `bytes` hold once `overwrite` has run on them.
pub(super) fn into_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("whole characters are overwritten, by an ASCII one")
}

/// Return the byte range of each line of `text`, its line feed left out, one at least.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        lines.push(start..start + line.len());
        start += line.len() + 1;
    }
    if lines.len() > 1 && text.ends_with('\n') {
        lines.pop();
    }
    lines
}

/// Return whether `line`, of a page a MkDocs site shows when `on_site`, may bring in blocks written
/// elsewhere.
fn injects(line: &str, on_site: bool) -> bool {
    let content = line.trim_matches([' ', '\t', '>']);
    let hidden = char::from(HIDDEN);
    (content.starts_with(hidden) && content.trim_matches([hidden, ' ']).is_empty())
        || wrap::SNIPPET_LINE.is_match(content)
        || content.starts_with("{!")
        || IDENTIFIER.is_match(content)
        || (on_site && (content.starts_with(":::") || INCLUDED.is_match(content)))
}

/// Return the lines of each fenced block of the page `text`, by their indexes, in order.
fn fenced_blocks(text: &str, containers: Containers) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if !text.contains("```") && !text.contains("~~~") {
        return found;
    }
    each_text(text, containers, |text, _, _| {
        let arena = Arena::new();
        let root = parse_document(&arena, &(text.lines.join("\n") + "\n"), &options());
        for node in root.descendants() {
            let node = node.data();
            if matches!(&node.value, NodeValue::CodeBlock(code) if code.fenced) {
                let last = text.numbers.len();
                let number = |line: usize| text.numbers[line.clamp(1, last) - 1];
                let (start, end) = (node.sourcepos.start.line, node.sourcepos.end.line);
                found.push(number(start) - 1..number(end));
            }
        }
    });
    found.sort_by_key(|block| block.start);
    found
}

/// Return the address of each link definition of `lines` and the label of each footnote one, among
/// those of the indexes `text_lines`. One in indented code counts: it may be in an admonition.
fn definitions(
    lines: &[&str],
    text_lines: &[usize],
) -> (HashMap<String, Option<String>>, HashSet<String>) {
    let mut addresses = HashMap::new();
    let mut footnotes = HashSet::new();
    for &index in text_lines {
        let Some(captures) = DEFINITION.captures(lines[index]) else {
            continue;
        };
        if let Some(name) = captures[1].strip_prefix('^') {
            footnotes.insert(label(name));
        } else {
            let start = captures.get(2).map_or(0, |address| address.start());
            let mut written = lines[index][start..].trim();
            if written.is_empty() {
                // The address may be on the next line.
                written = lines.get(index + 1).map_or("", |line| line.trim());
            }
            if written.is_empty() {
                continue;
            }
            let (address, rest) = match written.strip_prefix('<').and_then(|of| of.split_once('>'))
            {
                Some(parts) => parts,
                None => written.split_once([' ', '\t']).unwrap_or((written, "")),
            };
            let rest = rest.trim_start();
            let alone = rest.is_empty() || rest.starts_with(['"', '\'', '(']);
            // The first definition of a label is the one that counts.
            addresses
                .entry(label(&captures[1]))
                .or_insert_with(|| alone.then(|| without_entities(address).into_owned()));
        }
    }
    (addresses, footnotes)
}

/// Return whether `line` is one git writes around the versions of a merge conflict.
fn is_mark(line: &str) -> bool {
    ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
        .iter()
        .filter_map(|mark| line.strip_prefix(mark))
        .any(|label| label.trim_end().is_empty() || label.starts_with(' '))
}

/// Return the lines of each merge conflict of `lines`, by their indexes, its marks being among
/// those of the indexes `text_lines`: from a mark of seven `<` to the next one of seven `>`.
fn conflicts(lines: &[&str], text_lines: &[usize]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = None;
    for &index in text_lines {
        let line = lines[index];
        if !is_mark(line) {
            continue;
        }
        if line.starts_with('<') {
            start = Some(index);
        } else if line.starts_with('>')
            && let Some(start) = start.take()
        {
            found.push(start..index + 1);
        }
    }
    found
}

/// Return the index of each of `lines` that holds nothing but the opening or the end tag of an
/// element `md_in_html` reads Markdown in: CommonMark would read raw HTML from there to the next
/// blank line.
fn markdown_tags(lines: &[&str]) -> Vec<usize> {
    let mut found = Vec::new();
    // For each name, whether each element open on a line of its own holds Markdown.
    let mut open: HashMap<String, Vec<bool>> = HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        if let Some((name, markdown)) = html::opening_tag(line) {
            if markdown {
                found.push(index);
            }
            open.entry(name).or_default().push(markdown);
            continue;
        }
        let ended = line
            .trim()
            .strip_prefix("</")
            .and_then(|tag| tag.strip_suffix('>'))
            .map(|name| name.trim_end().to_ascii_lowercase());
        let ended = ended.and_then(|name| open.get_mut(&name));
        if ended.and_then(Vec::pop) == Some(true) {
            found.push(index);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return the page `text` read in the default flavor.
    fn source(text: &str) -> Source {
        Source::of(text, &Flavor::default())
    }

    #[test]
    fn what_no_check_reads_is_overwritten_in_place() {
        let text =
            "---\ntitle: é\n---\n\né {{ 'é' }} a\n\n<div markdown>\n<div>\n</div>\nb\n</div>\n";
        let source = source(text);
        assert_eq!(source.text.len(), text.len());
        assert!(source.titled);
        let hidden = "\u{1a}\u{1a} \u{1a}\u{1a}\u{1a}\u{1a} \u{1a}\u{1a}";
        let typed: Vec<&str> = source.text.lines().map(str::trim_end).collect();
        let line = format!("é {hidden} a");
        assert_eq!(
            typed,
            ["", "", "", "", &line, "", "", "<div>", "</div>", "b", ""]
        );
    }

    #[test]
    fn a_line_that_may_bring_in_blocks_is_known() {
        for (line, expected) in [
            ("{{ table('a') }}", true),
            ("> {% include 'a.md' %}", true),
            ("--8<-- \"a.md\"", true),
            ("{!a.md!}", true),
            ("::: package.module", true),
            ("a {{ b }} c", false),
            (":::note", false),
        ] {
            let source = source(&format!("a\n\n{line}\n\nb\n"));
            assert_eq!(source.injects(0..source.text.len()), expected, "{line}");
        }
    }

    #[test]
    fn the_definitions_are_those_outside_code() {
        let text = "> - [A  b]: <x y> 't'\n\n```\n[c]: y\n```\n\n    [^D]: note\n[a B]: z\n[e]:\n\n\
                    [f]:\n  g\n\n* [H]: i j\n";
        let source = source(text);
        let expected = [("a b", Some("x y")), ("f", Some("g")), ("h", None)];
        let expected =
            expected.map(|(label, address)| (label.to_owned(), address.map(str::to_owned)));
        assert_eq!(source.definitions, expected.into());
        assert_eq!(source.footnotes, ["d".to_owned()].into());
    }

    #[test]
    fn a_line_is_found_by_an_offset_in_it() {
        let source = source("a\r\nbc\r\rd");
        assert_eq!(source.lines.len(), 4);
        for (offset, line) in [(0, 0), (1, 0), (2, 1), (4, 1), (5, 2), (6, 3)] {
            assert_eq!(source.line_of(offset), line, "{offset}");
        }
    }
}
