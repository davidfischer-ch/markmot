//! What a page holds, for the checks to read: its headings, its links, its code, its tables.
//!
//! `comrak` reads the page as GitHub does, with the math of GitLab. An admonition, a
//! `pymdownx.details` body or a content tab is read as a text of its own, as `verify` does.
//! Each thing found keeps its byte offset in the `Source`, and is in the order of the page.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use comrak::arena_tree::NodeEdge;
use comrak::nodes::{
    AstNode, LineColumn, ListDelimType, ListType, NodeCodeBlock, NodeList, NodeValue,
};
use comrak::options::BrokenLinkReference;
use comrak::{Arena, Options, ResolvedReference, parse_document};
use regex::Regex;

use super::anchors::Anchors;
use super::ignore::{self, Ignored};
use super::source::{HIDDEN, Source, each_text, into_text, is_within, label, options, overwrite};
use crate::blocks::{SETEXT_UNDERLINE, is_blank, is_table_separator};
use crate::flavor::Flavor;
use crate::joined::{Below, is_table_apart, items_apart, takes_block_below};
use crate::verify::{Lifted, Text};
use crate::{html, jinja, wrap};

/// The elements whose text is code or no text: nothing in them is Markdown.
const CODE_TAGS: [&str; 9] = [
    "code", "kbd", "math", "pre", "samp", "script", "style", "svg", "textarea",
];
/// What raw HTML holds beside its text: a comment, an instruction such as `<?php ?>`, a `CDATA`, an
/// element of `CODE_TAGS`, one never closed running to the end, or a tag.
static MARKUP: LazyLock<Regex> = LazyLock::new(|| {
    let closed = CODE_TAGS.map(|name| format!(r"<{name}\b.*?</{name}\s*>"));
    let names = CODE_TAGS.join("|");
    Regex::new(&format!(
        r"(?is)<!--.*?(?:-->|\z)|<\?.*?(?:\?>|\z)|<!\[CDATA\[.*?(?:\]\]>|\z)|{}|{}|{}",
        closed.join("|"),
        format_args!(r"<(?:{names})\b.*\z"),
        r#"</?[a-z](?:[^<>"']|"[^"]*"|'[^']*')*>"#,
    ))
    .expect("a valid pattern")
});
/// The end tag of each element of `CODE_TAGS`, then the end of a comment.
static CODE_ENDS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    CODE_TAGS
        .iter()
        .map(|name| format!(r"(?i)</{name}\s*>"))
        .chain(["-->".to_owned()])
        .map(|end| Regex::new(&end).expect("a valid pattern"))
        .collect()
});
/// An attribute of a tag: its name, and its value between double quotes, single ones or none.
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\s([A-Za-z][\w:.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'<>]+))"#)
        .expect("a valid pattern")
});
/// A comment, or a tag.
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<!--.*?-->|</?[a-z](?:[^<>"']|"[^"]*"|'[^']*')*>"#).expect("a valid pattern")
});
/// A character written by its name or by its number.
static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(?:#[0-9]{1,7}|#[xX][0-9A-Fa-f]{1,6}|[A-Za-z][A-Za-z0-9]{1,31});")
        .expect("a valid pattern")
});
/// What raw HTML holds and does not show: a comment, a script or a style, one never closed running
/// to the end.
static UNSHOWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<!--.*?(?:-->|\z)|<script\b.*?(?:</script\s*>|\z)|<style\b.*?(?:</style\s*>|\z)",
    )
    .expect("a valid pattern")
});
/// The title of an alert.
static ALERT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[![A-Za-z]+\]").expect("a valid pattern"));
/// The box of a task.
static TASK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[ xX]\]").expect("a valid pattern"));
/// The label of a footnote.
static FOOTNOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\^[^\[\]\n]+\]").expect("a valid pattern"));
/// The start of the tag that opens a heading: its level.
static HEADING_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<h([1-6])[\s>]").expect("a valid pattern"));
/// A heading written in HTML: its level, and its text.
static HTML_HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<h([1-6])(?:\s(?:[^<>"']|"[^"]*"|'[^']*')*)?>(.*?)</h[1-6]\s*>"#)
        .expect("a valid pattern")
});

/// An attribute list alone.
static ATTRIBUTES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*\{(?::|\s*[#.]|[^{}]*=)[^{}]*\}\s*$").expect("a valid pattern")
});

/// A heading.
pub(super) struct Heading {
    /// Where it starts.
    pub(super) offset: usize,
    /// Where it ends.
    pub(super) end: usize,
    /// Its level, from 1.
    pub(super) level: usize,
    /// Its text, its marks left out: `HIDDEN` where a tag gives a part of it, a comment all, or
    /// where it ends out of the HTML that opens it.
    pub(super) text: String,
    /// The same with the descriptions of its images.
    pub(super) described: String,
    /// Whether it is a heading of the page itself, in no list, quote, admonition nor raw HTML.
    pub(super) top: bool,
    /// Whether it is written in HTML.
    pub(super) raw: bool,
    /// The bytes of the text in bold that is all it holds, `None` without one.
    pub(super) covered: Option<Range<usize>>,
}

/// A link or an image.
pub(super) struct Link {
    /// Its bytes, from its first bracket on.
    pub(super) span: Range<usize>,
    /// The address it leads to.
    pub(super) address: String,
    /// What it is.
    pub(super) kind: LinkKind,
    /// Whether nothing shows between its brackets.
    pub(super) empty: bool,
    /// What a `LinkKind::Text` shows, `HIDDEN` for its code and its images; empty for the others.
    pub(super) text: String,
}

/// An element that a tag of raw HTML opens.
pub(super) struct Element {
    /// Where its tag starts.
    pub(super) offset: usize,
    /// Its name, as the page writes it.
    pub(super) name: String,
}

/// What a `Link` is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkKind {
    /// `![description](address)`.
    Image,
    /// `[text](address)`, or a link through a label.
    Text,
    /// An address in angle brackets, or in the text of an `<a>`.
    Address,
    /// An address typed alone, which GitHub makes a link of.
    Bare,
    /// The address of a tag: `<a href="address">` or `<img src="address">`.
    Tag,
}

/// A code block.
pub(super) struct Code {
    /// Where it starts.
    pub(super) offset: usize,
    /// What `comrak` reads of it.
    pub(super) node: NodeCodeBlock,
}

/// A table.
pub(super) struct Table {
    /// The count of its columns.
    pub(super) columns: usize,
    /// The bytes of each row, its header first, the line under it left out.
    pub(super) rows: Vec<Range<usize>>,
    /// The start of the rows a blank line parts from it.
    pub(super) apart: Option<usize>,
}

/// A list or a table right under a paragraph or a code block, which a blank line above it would
/// show on MkDocs too.
pub(super) struct Joined {
    /// Where it starts.
    pub(super) offset: usize,
    /// The bytes of the paragraph or of the code block right above it.
    pub(super) above: Range<usize>,
    /// Whether that block is code.
    pub(super) under_code: bool,
    /// The count of its items, `None` for a table.
    pub(super) items: Option<usize>,
    /// Whether it is in an item of another list.
    pub(super) nested: bool,
}

/// A numbered list.
pub(super) struct Numbered {
    /// Where it starts.
    pub(super) offset: usize,
    /// The number it starts at.
    pub(super) start: usize,
    /// The count of its items.
    pub(super) items: usize,
    /// The bytes of the block above it, `None` when it is the first one.
    pub(super) above: Option<Range<usize>>,
    /// The start of the list whose numbers it carries on, when there is one, and what is between
    /// the two.
    pub(super) follows: Option<(usize, Between)>,
}

/// The blocks between two numbered lists that carry on the same numbers, none of them a heading.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Between {
    /// Paragraphs alone.
    Text,
    /// Paragraphs and code blocks written with a fence.
    Code,
    /// Others too.
    Any,
}

/// A mark that GitHub reads, and that a MkDocs site reads with an extension at the best.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    /// `[!NOTE]`.
    Alert,
    /// `~~a~~`.
    Strike,
    /// The first `[ ]` or `[x]` of a list.
    Task,
    /// `[^1]`.
    Footnote,
    /// The `\` at the end of a line.
    Break,
    /// The first `1)` of a list of two items or more.
    Parenthesis,
}

/// A paragraph.
pub(super) struct Paragraph {
    /// Its bytes.
    pub(super) span: Range<usize>,
    /// Whether it is a paragraph of the page itself, in no list, quote nor admonition.
    pub(super) top: bool,
    /// Whether it holds nothing but one text in bold or in italics, a block below it.
    pub(super) emphasis: bool,
}

/// What a page opens on, comments left out.
pub(super) struct First {
    /// Where it starts.
    pub(super) offset: usize,
    /// Whether it is a heading of level 1.
    pub(super) title: bool,
}

/// A page read.
pub(super) struct Page<'a> {
    /// How its site reads it.
    pub(super) flavor: &'a Flavor,
    /// Its text and its lines.
    pub(super) source: Source,
    /// Its text with its code and its tags `HIDDEN`.
    pub(super) visible: String,
    /// The same with its links, the marks of its emphasis and its escaped characters `HIDDEN` too:
    /// what is left of Markdown in it was not read as Markdown.
    pub(super) prose: String,
    /// The same as `visible` with the addresses of its links `HIDDEN`, the marks of its emphasis
    /// written `*`, and spaces in place of the labels of its footnotes: the words a reader sees.
    pub(super) words: String,
    /// The bytes of each paragraph, heading and table cell.
    pub(super) leaves: Vec<Range<usize>>,
    /// Its headings.
    pub(super) headings: Vec<Heading>,
    /// Its links and its images.
    pub(super) links: Vec<Link>,
    /// Its code blocks.
    pub(super) codes: Vec<Code>,
    /// The bytes of its code blocks and of its code in a line, in no order.
    code: Vec<Range<usize>>,
    /// The bytes of each block of raw HTML, a comment included.
    pub(super) html: Vec<Range<usize>>,
    /// The elements of its raw HTML, in no order: none in a code element.
    pub(super) elements: Vec<Element>,
    /// Its tables.
    pub(super) tables: Vec<Table>,
    /// Its paragraphs.
    pub(super) paragraphs: Vec<Paragraph>,
    /// Its lists and its tables with no blank line above them, in no order.
    pub(super) joined: Vec<Joined>,
    /// Its numbered lists, each past the one whose numbers it carries on.
    pub(super) numbered: Vec<Numbered>,
    /// Its marks, each with its bytes, in no order.
    pub(super) marks: Vec<(Mark, Range<usize>)>,
    /// Where each list starts, in no order.
    pub(super) lists: Vec<usize>,
    /// The bytes of each text in bold.
    pub(super) bolds: Vec<Range<usize>>,
    /// The bytes of each definition of a footnote.
    pub(super) notes: Vec<Range<usize>>,
    /// What it opens on, `None` when it is empty or when that may come from elsewhere.
    pub(super) first: Option<First>,
    /// The checks its comments leave out.
    pub(super) ignored: Ignored,
    /// Its anchors, once `anchors` has read them.
    anchors: OnceCell<Anchors>,
    /// Whether it holds a tag, once `holds_tag` has looked for one.
    tagged: OnceCell<bool>,
}

impl<'a> Page<'a> {
    /// Return the anchors of the page.
    pub(super) fn anchors(&self) -> &Anchors {
        self.anchors.get_or_init(|| Anchors::of(self))
    }

    /// Return whether the page holds a tag of Jinja outside its code.
    fn holds_tag(&self) -> bool {
        *self.tagged.get_or_init(|| {
            let typed = &self.source.typed;
            if !jinja::holds_tag(typed) {
                return false;
            }
            // Its code is read with its tags in place: one may open in some code and end in other.
            let mut flavor = self.flavor.clone();
            flavor.jinja = None;
            let mut bytes = typed.clone().into_bytes();
            for code in Page::of(typed, &flavor).code {
                overwrite(&mut bytes, code, b' ');
            }
            jinja::holds_tag(&into_text(bytes))
        })
    }

    /// Return whether the page is a template: a tool makes the page to read of it, in another place
    /// maybe. A site with mkdocs-macros renders its own pages in place.
    pub(super) fn is_template(&self) -> bool {
        (self.flavor.site.is_none() || self.flavor.jinja.is_none()) && self.holds_tag()
    }

    /// Return whether the page may bring in text written elsewhere: its headings and its labels are
    /// then not all known.
    pub(super) fn is_open(&self) -> bool {
        self.source.injects(0..self.source.text.len()) || self.holds_tag()
    }

    /// Return whether one renderer at least numbers the anchor of `heading` with those of the
    /// others: on a site, a heading written in HTML has no anchor but its own `id`.
    pub(super) fn numbers(&self, heading: &Heading) -> bool {
        !heading.raw || self.flavor.site.is_none()
    }

    /// Return the page `text` read in `flavor`.
    pub(super) fn of(text: &str, flavor: &'a Flavor) -> Self {
        let source = Source::of(text, flavor);
        let mut reader = Reader::new(&source);
        each_text(&source.text, flavor.containers, |text, lifted, depth| {
            reader.read(text, lifted, depth == 0);
        });
        let Reader {
            visible,
            prose,
            words,
            mut leaves,
            mut headings,
            mut links,
            mut codes,
            code,
            mut html,
            mut elements,
            mut tables,
            mut paragraphs,
            joined,
            numbered,
            marks,
            lists,
            mut bolds,
            mut notes,
            first,
            ignored,
            ..
        } = reader;
        leaves.sort_by_key(|leaf| leaf.start);
        headings.sort_by_key(|heading| heading.offset);
        links.sort_by_key(|link| link.span.start);
        codes.sort_by_key(|code| code.offset);
        html.sort_by_key(|block| block.start);
        tables.sort_by_key(|table| table.rows.first().map(|row| row.start));
        paragraphs.sort_by_key(|paragraph| paragraph.span.start);
        bolds.sort_by_key(|bold| bold.start);
        notes.sort_by_key(|note| note.start);
        elements.extend(markdown_elements(&source));
        let mut page = Self {
            flavor,
            visible: into_text(visible),
            prose: into_text(prose),
            words: into_text(words),
            source,
            leaves,
            headings,
            links,
            codes,
            code,
            html,
            elements,
            tables,
            paragraphs,
            joined,
            numbered,
            marks,
            lists,
            bolds,
            notes,
            first,
            ignored,
            anchors: OnceCell::new(),
            tagged: OnceCell::new(),
        };
        page.hide_code_elements();
        page.hide_escapes();
        page.ignored.sort();
        page
    }

    /// Leave out what is in a code element or a comment that a block of raw HTML opens and does not
    /// close: a blank line ends the block, not the element.
    fn hide_code_elements(&mut self) {
        let mut covered: Vec<Range<usize>> = Vec::new();
        // The elements no end tag closes past the place it was last looked for.
        let mut endless = [false; CODE_TAGS.len() + 1];
        for block in &self.html {
            if covered.last().is_some_and(|last| block.start < last.end) {
                continue;
            }
            let text = &self.source.text[block.clone()];
            let Some(last) = MARKUP.find_iter(text).last() else {
                continue;
            };
            let markup = last.as_str();
            let (tag, closed) = if markup.starts_with("<!--") {
                (CODE_TAGS.len(), markup.ends_with("-->"))
            } else {
                let name = tag_name(markup);
                let Some(tag) = CODE_TAGS.iter().position(|known| *known == name) else {
                    continue;
                };
                (tag, ends_with_tag(markup, &name))
            };
            if last.end() < text.len() || closed || endless[tag] {
                continue;
            }
            match CODE_ENDS[tag].find_at(&self.source.text, block.end) {
                Some(end) => covered.push(block.end..end.end()),
                None => endless[tag] = true,
            }
        }
        if covered.is_empty() {
            return;
        }
        let mut masks = [&mut self.visible, &mut self.prose, &mut self.words].map(std::mem::take);
        for mask in &mut masks {
            let mut bytes = std::mem::take(mask).into_bytes();
            for range in &covered {
                overwrite(&mut bytes, range.clone(), HIDDEN);
            }
            *mask = into_text(bytes);
        }
        [self.visible, self.prose, self.words] = masks;
        let is_text = |offset: usize| !is_within(&covered, offset);
        self.leaves.retain(|leaf| is_text(leaf.start));
        self.headings.retain(|heading| is_text(heading.offset));
        self.links.retain(|link| is_text(link.span.start));
        self.codes.retain(|code| is_text(code.offset));
        self.html.retain(|block| is_text(block.start));
        self.elements.retain(|element| is_text(element.offset));
        self.joined.retain(|block| is_text(block.offset));
        self.numbered.retain(|list| is_text(list.offset));
        self.marks.retain(|(_, mark)| is_text(mark.start));
        self.lists.retain(|&list| is_text(list));
        self.bolds.retain(|bold| is_text(bold.start));
        self.notes.retain(|note| is_text(note.start));
        self.tables
            .retain(|table| table.rows.first().is_some_and(|row| is_text(row.start)));
        self.paragraphs
            .retain(|paragraph| is_text(paragraph.span.start));
    }

    /// Hide the escaped characters of the text, the labels of its footnotes, and the lines of a
    /// paragraph that are no prose: a definition of an abbreviation, an object mkdocstrings
    /// documents and its options.
    fn hide_escapes(&mut self) {
        let mut bytes = std::mem::take(&mut self.prose).into_bytes();
        let mut words = std::mem::take(&mut self.words).into_bytes();
        for leaf in &self.leaves {
            let mut at = leaf.start;
            while at < leaf.end {
                if bytes[at] == b'\\' && bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) {
                    bytes[at..at + 2].fill(HIDDEN);
                    at += 1;
                }
                at += 1;
            }
        }
        for paragraph in &self.paragraphs {
            let text = &self.source.text[paragraph.span.clone()];
            if text.starts_with(":::") {
                overwrite(&mut bytes, paragraph.span.clone(), HIDDEN);
                overwrite(&mut words, paragraph.span.clone(), HIDDEN);
                continue;
            }
            let mut start = paragraph.span.start;
            for line in text.split('\n') {
                if wrap::ABBREVIATION.is_match(line.trim_start()) {
                    overwrite(&mut bytes, start..start + line.len(), HIDDEN);
                    overwrite(&mut words, start..start + line.len(), HIDDEN);
                }
                start += line.len() + 1;
            }
        }
        for label in FOOTNOTE.find_iter(&self.source.text) {
            overwrite(&mut words, label.range(), b' ');
        }
        self.prose = into_text(bytes);
        self.words = into_text(words);
    }

    /// Return the parts of each line of `text`, a mask of the page, that a paragraph, a heading or
    /// a table cell holds, each with its offset.
    pub(super) fn lines_of<'t>(&self, text: &'t str) -> impl Iterator<Item = (usize, &'t str)> {
        self.leaves.iter().flat_map(|leaf| {
            let mut start = leaf.start;
            text[leaf.clone()].split('\n').map(move |line| {
                let offset = start;
                start += line.len() + 1;
                (offset, line)
            })
        })
    }

    /// Return whether the bytes of `range` hold a part of a Jinja tag.
    pub(super) fn holds_jinja(&self, range: Range<usize>) -> bool {
        self.source.text.as_bytes()[range].contains(&HIDDEN)
    }
}

/// Return the bytes of the comments, the tags and the code elements of `html`.
pub(super) fn markup(html: &str) -> impl Iterator<Item = Range<usize>> {
    MARKUP.find_iter(html).map(|found| found.range())
}

/// The reading of a page, one text of it after the other.
struct Reader<'a> {
    /// The page.
    source: &'a Source,
    /// The bytes of `Page::visible`.
    visible: Vec<u8>,
    /// The bytes of `Page::prose`.
    prose: Vec<u8>,
    /// The bytes of `Page::words`.
    words: Vec<u8>,
    /// As `Page` holds them, in no order.
    leaves: Vec<Range<usize>>,
    /// As `Page` holds them, in no order.
    headings: Vec<Heading>,
    /// As `Page` holds them, in no order.
    links: Vec<Link>,
    /// As `Page` holds them, in no order.
    codes: Vec<Code>,
    /// As `Page` holds them.
    code: Vec<Range<usize>>,
    /// As `Page` holds them, in no order.
    html: Vec<Range<usize>>,
    /// As `Page` holds them.
    elements: Vec<Element>,
    /// As `Page` holds them, in no order.
    tables: Vec<Table>,
    /// As `Page` holds them, in no order.
    paragraphs: Vec<Paragraph>,
    /// As `Page` holds them.
    joined: Vec<Joined>,
    /// As `Page` holds them.
    numbered: Vec<Numbered>,
    /// As `Page` holds them.
    marks: Vec<(Mark, Range<usize>)>,
    /// As `Page` holds them.
    lists: Vec<usize>,
    /// As `Page` holds them, in no order.
    bolds: Vec<Range<usize>>,
    /// As `Page` holds them, in no order.
    notes: Vec<Range<usize>>,
    /// As `Page` holds it.
    first: Option<First>,
    /// As `Page` holds it.
    ignored: Ignored,
}

/// The inline nodes of a leaf read so far.
#[derive(Default)]
struct Inline {
    /// Where the last link read ends: what it holds is hidden with it.
    linked: usize,
    /// The count of `<a>` elements open.
    anchors: usize,
    /// Where the code element open starts, and the count of links read before it.
    code: Option<(usize, usize)>,
    /// The texts of the heading that a tag opens, as `Heading` holds them.
    heading: Option<(String, String)>,
}

impl<'a> Reader<'a> {
    /// Return the reading of `source` before its first text.
    fn new(source: &'a Source) -> Self {
        Self {
            source,
            visible: source.text.clone().into_bytes(),
            prose: source.text.clone().into_bytes(),
            words: source.text.clone().into_bytes(),
            leaves: Vec::new(),
            headings: Vec::new(),
            links: Vec::new(),
            codes: Vec::new(),
            code: Vec::new(),
            html: Vec::new(),
            elements: Vec::new(),
            tables: Vec::new(),
            paragraphs: Vec::new(),
            joined: Vec::new(),
            numbered: Vec::new(),
            marks: Vec::new(),
            lists: Vec::new(),
            bolds: Vec::new(),
            notes: Vec::new(),
            first: None,
            ignored: Ignored::default(),
        }
    }

    /// Read `text`, lifted from the page, the containers `lifted` out of it in turn. It is the page
    /// itself when `whole`.
    fn read(&mut self, text: &Text, lifted: &[Lifted], whole: bool) {
        for container in lifted {
            let title = self.source.lines[container.number - 1].clone();
            overwrite(&mut self.prose, title.clone(), HIDDEN);
            overwrite(&mut self.words, title, HIDDEN);
        }
        let mut joined = text.lines.join("\n");
        joined.push('\n');
        let source = self.source;
        let resolve = |link: BrokenLinkReference| {
            let address = source.definitions.get(&label(link.original))?.as_ref()?;
            Some(ResolvedReference::new(address.as_str(), ""))
        };
        let mut options = options();
        options.parse.broken_link_callback = Some(Arc::new(resolve));
        let arena = Arena::new();
        let root = parse_document(&arena, &joined, &options);
        if whole {
            self.first = self.first_block(root, text);
        }
        let mut inline = Inline::default();
        let mut ignoring = ignore::Pending::default();
        for node in root.descendants().skip(1) {
            if node.data().value.block() {
                let span = self.span(node, text);
                let lines = self.source.line_of(span.start)..=last_line(node, text, lifted);
                let comment = matches!(node.data().value, NodeValue::HtmlBlock(_))
                    .then(|| &self.source.text[span.clone()]);
                ignoring.read(self.source, comment, span.start, lines, &mut self.ignored);
                inline = Inline::default();
                self.read_block(node, span, text, whole);
            } else {
                self.read_inline(node, text, &mut inline);
            }
        }
        ignoring.give_to_definitions(self.source, self.source.lines.len(), &mut self.ignored);
    }

    /// Return what the page opens on, `root` being its tree and `text` its text.
    fn first_block<'t>(&self, root: &'t AstNode<'t>, text: &Text) -> Option<First> {
        let first = root.children().find(|node| {
            !matches!(&node.data().value, NodeValue::HtmlBlock(html) if html.block_type == 2)
        })?;
        let span = self.span(first, text);
        let line = &self.source.lines[self.source.line_of(span.start)];
        if self.source.injects(0..line.end + 1) {
            return None;
        }
        let value = &first.data().value;
        let title = if let NodeValue::HtmlBlock(html) = value {
            html.literal.to_ascii_lowercase().contains("<h1")
        } else {
            matches!(value, NodeValue::Heading(heading) if heading.level == 1)
        };
        Some(First {
            offset: span.start,
            title,
        })
    }

    /// Return the offset in the page of `position` in `text`.
    fn offset(&self, position: LineColumn, text: &Text) -> usize {
        let index = position.line.saturating_sub(1);
        let (Some(line), Some(&number)) = (text.lines.get(index), text.numbers.get(index)) else {
            return self.source.text.len();
        };
        let range = &self.source.lines[number - 1];
        // A line lifted from the page is the end of the line typed.
        let lifted = range.len().saturating_sub(line.len());
        let offset = range.start + lifted + position.column.saturating_sub(1);
        self.source.text.floor_char_boundary(offset.min(range.end))
    }

    /// Return the bytes of `node`, read in `text`.
    fn span<'t>(&self, node: &'t AstNode<'t>, text: &Text) -> Range<usize> {
        let position = node.data().sourcepos;
        let start = self.offset(position.start, text);
        // The position of the end is that of the last byte.
        let end = self.offset(position.end.column_add(1), text);
        let end = self.source.text.ceil_char_boundary(end);
        start..end.max(start)
    }

    /// Read the block `node` of `text`, its bytes being `span`, in the page itself when `whole`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "comrak's `NodeValue`, read for the blocks a check is about"
    )]
    fn read_block<'t>(
        &mut self,
        node: &'t AstNode<'t>,
        span: Range<usize>,
        text: &Text,
        whole: bool,
    ) {
        let parent = node.parent();
        let top = whole
            && parent.is_some_and(|parent| matches!(parent.data().value, NodeValue::Document));
        match &node.data().value {
            NodeValue::Heading(heading) => {
                let covered = bold_covering(node).map(|child| self.span(child, text));
                let (text, described) = texts_of(node);
                self.headings.push(Heading {
                    offset: span.start,
                    end: span.end,
                    level: usize::from(heading.level),
                    text,
                    described,
                    top,
                    raw: false,
                    covered,
                });
                self.leaves.push(span);
            }
            NodeValue::Paragraph => {
                let mut children = node.children();
                let emphasis = children.next().is_some_and(|child| is_emphasis(child))
                    && children.next().is_none()
                    && node.next_sibling().is_some();
                self.paragraphs.push(Paragraph {
                    span: span.clone(),
                    top,
                    emphasis,
                });
                self.leaves.push(span);
            }
            NodeValue::TableCell => self.leaves.push(span),
            NodeValue::FootnoteDefinition(_) => self.notes.push(span),
            NodeValue::List(list) => self.read_list(node, span, list, text),
            NodeValue::Alert(_) => {
                let line = &self.source.text[span.clone()];
                if let Some(mark) = ALERT.find(line) {
                    let start = span.start + mark.start();
                    self.marks.push((Mark::Alert, start..start + mark.len()));
                }
            }
            NodeValue::Table(table) => {
                self.read_joined(node, &span, None, text);
                let rows = node.children().map(|row| self.span(row, text)).collect();
                self.tables.push(Table {
                    columns: table.num_columns,
                    rows,
                    apart: self.rows_apart(node, text),
                });
            }
            NodeValue::CodeBlock(code) => {
                self.hide(span.clone());
                self.code.push(span.clone());
                self.codes.push(Code {
                    offset: span.start,
                    node: (**code).clone(),
                });
            }
            NodeValue::MathBlock(_) => self.hide(span),
            NodeValue::HtmlBlock(_) => {
                let html = &self.source.text[span.clone()];
                let shown = UNSHOWN.replace_all(html, |unshown: &regex::Captures| {
                    " ".repeat(unshown[0].len())
                });
                for heading in HTML_HEADING.captures_iter(&shown) {
                    let whole = heading.get(0).expect("group 0 is the whole match");
                    let text = heading.get(2).expect("group 2 is in each match");
                    let text = TAG.replace_all(&html[text.range()], "");
                    let text = without_entities(&text).into_owned();
                    let bytes = span.start + whole.start()..span.start + whole.end();
                    self.push_html_heading(bytes, &heading[1], text);
                }
                let open = HTML_HEADING.replace_all(&shown, "");
                if let Some(tag) = HEADING_TAG.captures(&open) {
                    let text = char::from(HIDDEN).to_string();
                    self.push_html_heading(span.clone(), &tag[1], text);
                }
                for range in markup(html) {
                    let tag = &html[range.clone()];
                    let range = span.start + range.start..span.start + range.end;
                    self.links.extend(tag_link(tag, &range));
                    self.elements.extend(element(tag, range.start));
                    overwrite(&mut self.visible, range, HIDDEN);
                }
                overwrite(&mut self.prose, span.clone(), HIDDEN);
                overwrite(&mut self.words, span.clone(), HIDDEN);
                self.html.push(span);
            }
            _ => {}
        }
    }

    /// Read `list`, the block `node` of `text`, its bytes being `span`.
    fn read_list<'t>(
        &mut self,
        node: &'t AstNode<'t>,
        span: Range<usize>,
        list: &NodeList,
        text: &Text,
    ) {
        let items = node.children().count();
        let parentheses = list.delimiter == ListDelimType::Paren;
        self.lists.push(span.start);
        self.read_joined(node, &span, Some(items), text);
        let task = node
            .children()
            .find(|item| matches!(item.data().value, NodeValue::TaskItem(_)));
        if let Some(task) = task {
            let item = self.span(task, text);
            if let Some(mark) = TASK.find(&self.source.text[item.clone()]) {
                let start = item.start + mark.start();
                self.marks.push((Mark::Task, start..start + mark.len()));
            }
        }
        if list.list_type != ListType::Ordered {
            return;
        }
        if parentheses && items > 1 {
            let mark = &self.source.text[span.clone()];
            let length = mark.find(')').map_or(0, |end| end + 1);
            self.marks
                .push((Mark::Parenthesis, span.start..span.start + length));
        }
        let previous = node.previous_sibling();
        // Python-Markdown reads two lists with nothing between them as one, and no list in a
        // heading or in the header of a table.
        let is_list = |node: &AstNode| matches!(node.data().value, NodeValue::List(_));
        let under = self.lines_of(node, 0, text).nth(1).flatten();
        if parentheses
            || previous.is_some_and(is_list)
            || node.parent().is_some_and(is_item)
            || under.is_some_and(|line| SETEXT_UNDERLINE.is_match(line) || is_table_separator(line))
        {
            return;
        }
        self.numbered.push(Numbered {
            offset: span.start,
            start: list.start,
            items,
            above: previous.map(|block| self.span(block, text)),
            follows: carried_on(node, list.start)
                .map(|(list, between)| (self.span(list, text).start, between)),
        });
    }

    /// Read the list of `items`, or the table without them, that is the block `node` of `text`,
    /// when it touches a paragraph or a code block above it and a blank line there is certain to
    /// show it on MkDocs. The first paragraph of an item and the list under it are read by each
    /// renderer as an item and its own list.
    fn read_joined<'t>(
        &mut self,
        node: &'t AstNode<'t>,
        span: &Range<usize>,
        items: Option<usize>,
        text: &Text,
    ) {
        let Some(previous) = node.previous_sibling() else {
            return;
        };
        let under_code =
            matches!(&previous.data().value, NodeValue::CodeBlock(code) if code.fenced);
        if !under_code && !matches!(previous.data().value, NodeValue::Paragraph) {
            return;
        }
        let nested = node.parent().is_some_and(is_item);
        let opens_item = previous.previous_sibling().is_none() && nested;
        let touches = previous.data().sourcepos.end.line + 1 == node.data().sourcepos.start.line;
        // Python-Markdown nests a block four spaces past the marker of its item.
        let column = if nested { 4 } else { 0 };
        let outer = previous
            .ancestors()
            .skip(1)
            .take_while(|node| !is_quote(node));
        let placed = previous.data().sourcepos.start.column > column
            && outer.filter(|node| is_item(node)).count() <= 1;
        if !touches || opens_item && items.is_some() || !placed {
            return;
        }
        let above = self.span(previous, text);
        let lines = previous.data().sourcepos.end.line - previous.data().sourcepos.start.line + 1;
        let own: Option<Vec<&str>> = self.lines_of(previous, column, text).take(lines).collect();
        let below = self.lines_of(previous, column, text).skip(lines);
        let apart = if items.is_some() {
            items_apart(below, Below::Nested).is_some()
        } else {
            is_table_apart(below)
        };
        let parts = apart && (under_code || own.is_some_and(|own| takes_block_below(&own)));
        if parts {
            self.joined.push(Joined {
                offset: span.start,
                above,
                under_code,
                items,
                nested,
            });
        }
    }

    /// Return the lines of the page from the first one of the block `node` of `text` on, without
    /// what its containers write before them: the `>` of its quotes, the indentation of `text` and
    /// `column` spaces more. A line out of these containers is `None`.
    fn lines_of<'t>(
        &self,
        node: &'t AstNode<'t>,
        column: usize,
        text: &Text,
    ) -> impl Iterator<Item = Option<&'a str>> + use<'a, 't> {
        let start = self.span(node, text).start;
        let first = self.source.line_of(start);
        let source = self.source;
        let line = move |range: &Range<usize>| &source.text[range.clone()];
        let index = node.data().sourcepos.start.line.saturating_sub(1);
        let own = text.lines.get(index).map_or(0, String::len);
        let opening = line(&source.lines[first]);
        let lifted = opening.len().saturating_sub(own);
        let quotes = opening[..start - source.lines[first].start].rfind('>');
        let quotes = quotes.map_or(0, |last| {
            last + 1 + usize::from(opening[last + 1..].starts_with(' '))
        });
        let container = opening
            .get(..lifted.max(quotes) + column)
            .unwrap_or(opening);
        source.lines[first..].iter().map(move |range| {
            let line = line(range);
            if is_blank(line) || line.trim_end() == container.trim_end() {
                return Some("");
            }
            line.strip_prefix(container)
        })
    }

    /// Add the heading of text `text` that a tag opens at the start of `span`, `level` being its
    /// digit.
    fn push_html_heading(&mut self, span: Range<usize>, level: &str, text: String) {
        self.headings.push(Heading {
            offset: span.start,
            end: span.end,
            level: level.parse().expect("the pattern takes a digit"),
            described: text.clone(),
            text,
            top: false,
            raw: true,
            covered: None,
        });
    }

    /// Return the start of the rows a blank line parts from the table `node` of `text`: the
    /// paragraph under it, each line of which stands between two pipes, none under a header.
    fn rows_apart<'t>(&self, node: &'t AstNode<'t>, text: &Text) -> Option<usize> {
        let next = node.next_sibling()?;
        if !matches!(next.data().value, NodeValue::Paragraph) {
            return None;
        }
        let span = self.span(next, text);
        self.source.text[span.clone()]
            .split('\n')
            .all(|line| {
                let line = line.trim_matches([' ', '\t', '>']);
                line.len() > 1
                    && line.starts_with('|')
                    && line.ends_with('|')
                    && !is_table_separator(line)
            })
            .then_some(span.start)
    }

    /// Read the inline `node` of `text`, `inline` holding what was read of its leaf.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "comrak's `NodeValue`, read for the inline nodes a check is about"
    )]
    fn read_inline<'t>(&mut self, node: &'t AstNode<'t>, text: &Text, inline: &mut Inline) {
        let span = self.span(node, text);
        let value = &node.data().value;
        if let Some((text, described)) = &mut inline.heading
            && let Some(written) = text_of(value)
        {
            described.push_str(written);
            if !node
                .parent()
                .is_some_and(|parent| matches!(parent.data().value, NodeValue::Image(_)))
            {
                text.push_str(written);
            }
        }
        match value {
            NodeValue::Code(_) => {
                self.code.push(span.clone());
                self.hide(span);
            }
            NodeValue::Math(_) => self.hide(span),
            NodeValue::HtmlInline(tag) => {
                self.hide(span.clone());
                self.read_tag(tag, &span, inline);
            }
            NodeValue::Image(link) => {
                self.read_link(node, text, &link.url, LinkKind::Image, inline);
            }
            NodeValue::Link(link) => {
                let kind = match self.source.text.as_bytes().get(span.start) {
                    Some(b'[') => LinkKind::Text,
                    Some(b'<') => LinkKind::Address,
                    _ if inline.anchors > 0 => LinkKind::Address,
                    _ => LinkKind::Bare,
                };
                self.read_link(node, text, &link.url, kind, inline);
            }
            NodeValue::Strikethrough(_) => {
                if self.source.text[span.clone()].starts_with("~~") {
                    self.marks.push((Mark::Strike, span));
                }
            }
            NodeValue::FootnoteReference(_) => self.marks.push((Mark::Footnote, span)),
            NodeValue::LineBreak => {
                if self.source.text.as_bytes().get(span.start) == Some(&b'\\') {
                    self.marks.push((Mark::Break, span.start..span.start + 1));
                }
            }
            NodeValue::Emph(_) => self.hide_ends(&span, 1),
            NodeValue::Strong(_) => {
                self.hide_ends(&span, 2);
                self.bolds.push(span);
            }
            _ => {}
        }
    }

    /// Read the inline `tag`, its bytes being `span`: what a code element holds is hidden with it.
    fn read_tag(&mut self, tag: &str, span: &Range<usize>, inline: &mut Inline) {
        let closing = tag.starts_with("</");
        let name = tag_name(tag);
        self.links.extend(tag_link(tag, span));
        if inline.code.is_none() {
            self.elements.extend(element(tag, span.start));
        }
        let is_heading = matches!(name.as_bytes(), [b'h', b'1'..=b'6']);
        if is_heading && !closing {
            let text = char::from(HIDDEN).to_string();
            self.push_html_heading(span.clone(), &name[1..], text);
            inline.heading = Some(Default::default());
        } else if is_heading
            && let Some(texts) = inline.heading.take()
            && let Some(heading) = self.headings.last_mut()
        {
            (heading.text, heading.described) = texts;
        }
        if name == "a" {
            inline.anchors = if closing {
                inline.anchors.saturating_sub(1)
            } else {
                inline.anchors + 1
            };
        } else if CODE_TAGS.contains(&name.as_str()) {
            if !closing {
                inline.code.get_or_insert((span.end, self.links.len()));
            } else if let Some((start, links)) = inline.code.take() {
                self.code.push(start..span.start);
                self.hide(start..span.start);
                self.links.truncate(links);
            }
        }
    }

    /// Read the link or the image `node` of `text` to `address`.
    fn read_link<'t>(
        &mut self,
        node: &'t AstNode<'t>,
        text: &Text,
        address: &str,
        kind: LinkKind,
        inline: &mut Inline,
    ) {
        let span = self.span(node, text);
        let empty = node.children().all(|child| {
            let value = &child.data().value;
            matches!(value, NodeValue::Text(text) if text.trim().is_empty())
                || matches!(value, NodeValue::SoftBreak | NodeValue::LineBreak)
        });
        let shown = if kind == LinkKind::Text {
            shown_by(node)
        } else {
            String::new()
        };
        self.links.push(Link {
            span: span.clone(),
            address: address.to_owned(),
            kind,
            empty,
            text: shown,
        });
        // The words of a link end with the last node it holds; its bracket follows, then its
        // address or its label.
        let words = match (kind, node.last_child()) {
            (LinkKind::Image | LinkKind::Text, Some(last)) => {
                let end = self.span(last, text).end.min(span.end);
                let bracket = self.source.text[end..span.end].find(']');
                bracket.map_or(end, |bracket| end + bracket + 1)
            }
            _ => span.start,
        };
        overwrite(&mut self.words, words..span.end, HIDDEN);
        if span.end > inline.linked {
            inline.linked = span.end;
            overwrite(&mut self.prose, span, HIDDEN);
        }
    }

    /// Hide the bytes of `span` from every check of the text.
    fn hide(&mut self, span: Range<usize>) {
        overwrite(&mut self.visible, span.clone(), HIDDEN);
        overwrite(&mut self.words, span.clone(), HIDDEN);
        overwrite(&mut self.prose, span, HIDDEN);
    }

    /// Hide the marks of an emphasis, `count` characters at each end of `span`.
    fn hide_ends(&mut self, span: &Range<usize>, count: usize) {
        if span.len() > 2 * count {
            for ends in [span.start..span.start + count, span.end - count..span.end] {
                overwrite(&mut self.prose, ends.clone(), HIDDEN);
                overwrite(&mut self.words, ends, b'*');
            }
        }
    }
}

/// Return whether `node` is an item of a list.
fn is_item<'t>(node: &'t AstNode<'t>) -> bool {
    matches!(
        node.data().value,
        NodeValue::Item(_) | NodeValue::TaskItem(_)
    )
}

/// Return whether `node` is a quote.
fn is_quote<'t>(node: &'t AstNode<'t>) -> bool {
    matches!(
        node.data().value,
        NodeValue::BlockQuote | NodeValue::Alert(_)
    )
}

/// Return the list above `node`, a list numbered from `start`, whose numbers it carries on, and
/// what is between the two, `None` when there is no such list.
fn carried_on<'t>(node: &'t AstNode<'t>, start: usize) -> Option<(&'t AstNode<'t>, Between)> {
    let mut found = Between::Text;
    let mut above = node.previous_sibling();
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "comrak's `NodeValue`, read for the blocks that keep their render once indented"
    )]
    while let Some(block) = above {
        match &block.data().value {
            NodeValue::List(list) => {
                let next = list.start + block.children().count();
                let carried = list.list_type == ListType::Ordered && next == start;
                return carried.then_some((block, found));
            }
            NodeValue::Heading(_) => return None,
            NodeValue::Paragraph => {}
            NodeValue::CodeBlock(code) if code.fenced && found != Between::Any => {
                found = Between::Code;
            }
            _ => found = Between::Any,
        }
        above = block.previous_sibling();
    }
    None
}

/// Return the index of the last line of the block `node`, read in `text`: the last one of the
/// container of `lifted` standing on its last line, if one does.
fn last_line<'t>(node: &'t AstNode<'t>, text: &Text, lifted: &[Lifted]) -> usize {
    let last = node.data().sourcepos.end.line;
    let index = last
        .saturating_sub(1)
        .min(text.numbers.len().saturating_sub(1));
    let number = text.numbers.get(index).copied().unwrap_or(1);
    let container = lifted.binary_search_by_key(&number, |container| container.number);
    let body = container
        .ok()
        .and_then(|found| lifted[found].body.numbers.last());
    body.copied().unwrap_or(number) - 1
}

/// Return the name of the element `tag` opens or closes, in lower case, empty for a comment.
fn tag_name(tag: &str) -> String {
    tag.trim_start_matches(['<', '/'])
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// Return the link of `tag`, its bytes being `span`: the `href` of an `<a>`, or the `src` of an
/// image, a sound or a film; `None` for any other markup.
fn tag_link(tag: &str, span: &Range<usize>) -> Option<Link> {
    let attribute = match tag_name(tag).as_str() {
        _ if tag.starts_with("</") => return None,
        "a" => "href",
        "audio" | "img" | "source" | "video" => "src",
        _ => return None,
    };
    let captures = ATTRIBUTE
        .captures_iter(tag)
        .find(|captures| captures[1].eq_ignore_ascii_case(attribute))?;
    let address = (2..=4).find_map(|group| captures.get(group))?.as_str();
    Some(Link {
        span: span.clone(),
        address: without_entities(address.trim()).into_owned(),
        kind: LinkKind::Tag,
        empty: false,
        text: String::new(),
    })
}

/// Return the element that `tag`, at `offset`, opens, `None` for any other markup.
fn element(tag: &str, offset: usize) -> Option<Element> {
    let name = html_name(tag);
    let opens = !tag.starts_with("</") && !name.is_empty();
    opens.then_some(Element { offset, name })
}

/// Return the name of the element `tag` opens or closes, as the page writes it, with the `-` of an
/// element a site makes; empty for any other markup.
fn html_name(tag: &str) -> String {
    let name = tag.trim_start_matches(['<', '/']);
    let end = name.find(|character: char| !character.is_ascii_alphanumeric() && character != '-');
    let name = &name[..end.unwrap_or(name.len())];
    if name.starts_with(|first: char| first.is_ascii_alphabetic()) {
        name.to_owned()
    } else {
        String::new()
    }
}

/// Return the elements whose tags `Source` leaves out of its text, `md_in_html` reading Markdown in
/// them.
fn markdown_elements(source: &Source) -> impl Iterator<Item = Element> {
    source.lines.iter().filter_map(|range| {
        let typed = &source.typed[range.clone()];
        let left_out = range.start >= source.front
            && typed.contains('<')
            && source.text[range.clone()].trim().is_empty();
        let (name, _) = left_out.then(|| html::opening_tag(typed)).flatten()?;
        let indent = typed.len() - typed.trim_start().len();
        Some(Element {
            offset: range.start + indent,
            name,
        })
    })
}

/// Return `text` with each character that an entity names, `&amp;` or `&#38;`, in its place.
pub(super) fn without_entities(text: &str) -> Cow<'_, str> {
    ENTITY.replace_all(text, |entity: &regex::Captures| {
        let arena = Arena::new();
        let root = parse_document(&arena, &entity[0], &Options::default());
        let text = root.descendants().find_map(|node| {
            let node = node.data();
            text_of(&node.value).map(str::to_owned)
        });
        text.unwrap_or_else(|| entity[0].to_owned())
    })
}

/// Return the text of the inline node `value`, `None` for one that only holds others.
fn text_of(value: &NodeValue) -> Option<&str> {
    if let NodeValue::Text(text) = value {
        Some(text.as_ref())
    } else if let NodeValue::Code(code) = value {
        Some(&code.literal)
    } else if let NodeValue::Math(math) = value {
        Some(&math.literal)
    } else {
        matches!(value, NodeValue::SoftBreak | NodeValue::LineBreak).then_some(" ")
    }
}

/// Return whether `markup` ends with the end tag of the element `name`.
fn ends_with_tag(markup: &str, name: &str) -> bool {
    markup.rfind("</").is_some_and(|start| {
        let tag = markup[start + 2..].trim_end_matches('>').trim_end();
        tag.eq_ignore_ascii_case(name)
    })
}

/// Return whether `node` is a text in bold or in italics.
fn is_emphasis<'t>(node: &'t AstNode<'t>) -> bool {
    matches!(node.data().value, NodeValue::Emph(_) | NodeValue::Strong(_))
}

/// Return the text in bold or in italics that is all the heading `node` holds beside an attribute
/// list and tags, `None` without one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "comrak's `NodeValue`, read for what a heading or a link shows"
)]
fn covering<'t>(node: &'t AstNode<'t>) -> Option<&'t AstNode<'t>> {
    let mut shown = node.children().filter(|child| match &child.data().value {
        NodeValue::HtmlInline(_) => false,
        NodeValue::Text(text) => !(text.trim().is_empty() || ATTRIBUTES.is_match(text)),
        _ => true,
    });
    let first = shown.next().filter(|first| is_emphasis(first))?;
    shown.next().is_none().then_some(first)
}

/// Return the text in bold that is all the heading `node` holds, one in italics around it or not;
/// `None` without one.
fn bold_covering<'t>(node: &'t AstNode<'t>) -> Option<&'t AstNode<'t>> {
    let mut covering = covering(node)?;
    while !matches!(covering.data().value, NodeValue::Strong(_)) {
        covering = self::covering(covering)?;
    }
    Some(covering)
}

/// Return the text the link `node` shows, `HIDDEN` for its code, its images and its tags.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "comrak's `NodeValue`, read for what a heading or a link shows"
)]
fn shown_by<'t>(node: &'t AstNode<'t>) -> String {
    let mut shown = String::new();
    for node in node.descendants().skip(1) {
        match &node.data().value {
            NodeValue::Text(text) => shown.push_str(text),
            NodeValue::SoftBreak | NodeValue::LineBreak => shown.push(' '),
            NodeValue::Emph(_) | NodeValue::Strong(_) => {}
            _ => shown.push(char::from(HIDDEN)),
        }
    }
    shown
}

/// Return the text of the heading `node`, its marks and its images left out, then the same with the
/// descriptions of its images. Both are `HIDDEN` when it is a comment alone: a site may put a text
/// in its place.
fn texts_of<'t>(node: &'t AstNode<'t>) -> (String, String) {
    let (mut text, mut described) = (String::new(), String::new());
    let mut comment = false;
    // The count of images open.
    let mut images = 0_usize;
    for edge in node.traverse() {
        let node = match edge {
            NodeEdge::Start(node) => node,
            NodeEdge::End(node) => {
                if matches!(node.data().value, NodeValue::Image(_)) {
                    images -= 1;
                }
                continue;
            }
        };
        let value = &node.data().value;
        let Some(written) = text_of(value) else {
            if matches!(value, NodeValue::Image(_)) {
                images += 1;
            } else if let NodeValue::HtmlInline(tag) = value {
                comment |= tag.starts_with("<!--");
            }
            continue;
        };
        described.push_str(written);
        if images == 0 {
            text.push_str(written);
        }
    }
    if comment && described.trim().is_empty() {
        text.push(char::from(HIDDEN));
        described.push(char::from(HIDDEN));
    }
    (text, described)
}
