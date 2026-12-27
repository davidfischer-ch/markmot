//! The blocks of a page, and how each one is written.
//!
//! The text is cut into blocks line by line. A block the formatter does not model (front matter,
//! fenced code, a link definition, a footnote, a thematic break, indented code, a paragraph written
//! one entry a line) is kept byte for byte; only the blank lines around it change. An admonition's
//! body is formatted as a text of its own, indented, a quote's content the same way, behind `> `,
//! and raw HTML as `html` describes. Jinja is masked first (`jinja`): a tag on one line is one
//! word, a line a tag spans past or holding only tags is kept.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::flavor::{Containers, Flavor, Lists};
use crate::jinja::{self, Rejected};
use crate::joined::{is_list_to_part, is_marker_under_text};
use crate::settings::{LineWidth, Settings};
use crate::spaces::{Inline, Place};
use crate::verify::Page;
use crate::{html, list, table, wrap};

/// An ATX heading's opening, its `#` marks in the first group.
static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(#{1,6})(?: |$)").expect("a valid pattern"));
/// A list item's opening: its indentation, its marker and the spaces and tabs after it, a group
/// each.
pub(crate) static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^( *)([*+-]|[0-9]{1,9}[.)])([ \t]+|$)").expect("a valid pattern")
});
/// A paragraph line that starts a logical line of its own: a `**Label:**` metadata line.
static HARD_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\*\*[^*]+:\*\*( |$)").expect("a valid pattern"));
/// A link definition's opening: its label, then a colon, the URL right after it or not.
pub(crate) static LINK_DEFINITION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}\[[^\]]+\]:").expect("a valid pattern"));
/// The start of a raw HTML block: a comment, or a tag whose name is in the second group.
static HTML_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^ {0,3}<(?:(!--)|([A-Za-z][A-Za-z0-9-]*)(?:[\s/>]|$))").expect("a valid pattern")
});
/// The tag of a block-level element, its end tag included, which CommonMark reads as raw HTML up to
/// a blank line, under a line of text too.
static HTML_TO_BLANK: LazyLock<Regex> = LazyLock::new(|| {
    let names = "address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|\
                 dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|\
                 frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|\
                 noframes|ol|optgroup|option|p|param|search|section|source|summary|table|tbody|td|\
                 tfoot|th|thead|title|tr|track|ul";
    Regex::new(&format!(r"(?i)^ {{0,3}}</?(?:{names})(?:[\s>]|/>|$)")).expect("a valid pattern")
});
/// A line holding one tag alone, whatever its element, which CommonMark reads as raw HTML up to a
/// blank line when it opens a block.
static LONE_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^ {0,3}</?[A-Za-z][A-Za-z0-9-]*(?:\s(?:[^<>"']|"[^"]*"|'[^']*')*)?/?>\s*$"#)
        .expect("a valid pattern")
});
/// The start tag of an element whose end tag, and no blank line, ends the raw HTML it opens.
static VERBATIM_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^ {0,3}<(?:pre|script|style|textarea)(?:[\s>]|$)").expect("a valid pattern")
});
/// The tags Python-Markdown keeps as a raw block when one opens a line.
#[rustfmt::skip]
pub(crate) const BLOCK_TAGS: &[&str] = &[
    "address", "article", "aside", "blockquote", "body", "canvas", "center", "colgroup", "dd",
    "details", "div", "dl", "dt", "fieldset", "figcaption", "figure", "footer", "form", "group",
    "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "html", "iframe", "legend", "li",
    "main", "map", "math", "menu", "nav", "noscript", "object", "ol", "option", "output", "p",
    "pre", "progress", "script", "section", "style", "summary", "table", "tbody", "td",
    "textarea", "tfoot", "th", "thead", "tr", "ul", "video",
];
/// The block tags whose content is text, never markup: only their end tag closes them.
const RAW_TEXT_TAGS: &[&str] = &["iframe", "script", "style", "textarea"];
/// A setext heading's underline, as Python-Markdown reads one under a paragraph line.
pub(crate) static SETEXT_UNDERLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[=-]+ *$").expect("a valid pattern"));
/// A thematic break, as Python-Markdown reads one: three `-`, `*` or `_` or more, up to two spaces
/// apart.
pub(crate) static THEMATIC_BREAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^ {0,3}(?:(?:- {0,2}){3,}|(?:\* {0,2}){3,}|(?:_ {0,2}){3,}) *$")
        .expect("a valid pattern")
});

/// A name and an address in angle brackets, a mail address or a URL: `Name <a@example.org>`.
static ADDRESS_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^<>`]+ <[^<>\s]*[@:][^<>\s]*>$").expect("a valid pattern"));
/// A `key: value` line, its key one word opening on a letter or a bold label, the colon after it or
/// after the space French writes before it (`Statut : brouillon`); `**Label:**` is no key.
static KEY_VALUE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\p{L}[\w.-]*|\*\*[^*]+\*\*)[ \x{A0}\x{202F}]?: +\S").expect("a valid pattern")
});
/// A line read alone: an alert's marker, a table of contents.
static ALONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\[![A-Za-z]+\]|\[\[_TOC_\]\]|\[TOC\])$").expect("a valid pattern")
});
/// What opens a callout in a quote, as the extension `callouts` reads it: `NOTE:`.
pub(crate) static CALLOUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z]{2,}:(?: |$)").expect("a valid pattern"));
/// The mark that folds such a callout, after the `>` of a quote: `>? NOTE:`.
static FOLDED_CALLOUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^>[!?] ?[A-Z]{2,}:").expect("a valid pattern"));
/// A fence whose options may have a backtick between their quotes, as `pymdownx.superfences` reads
/// one: ```` ```sh title="Run `make`" ````. CommonMark reads a code span there.
static FENCE_WITH_OPTIONS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^ *(`{3,})[^`"]*(?:="[^"]*"[^`"]*)+$"#).expect("a valid pattern")
});
/// What opens and closes a GitLab multi-line quote.
static QUOTE_FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^>{3,}").expect("a valid pattern"));
/// What opens and closes a display math block, alone on its line.
const MATH_FENCE: &str = "$$";
/// What opens and closes front matter: YAML, TOML and JSON.
const FRONT_MATTER: [&str; 3] = ["---", "+++", ";;;"];
/// A line of `:::` opening a container with a name or attributes, or an identifier mkdocstrings
/// documents.
static COLONS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}:{3,} *[\w{]").expect("a valid pattern"));
/// A line of `///` opening a block of `pymdownx.blocks`: its name, then an optional argument.
static SLASHES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}/{3,} *[\w-]+ *(?:\|.*)?$").expect("a valid pattern"));
/// A line of `:::` or `///` alone, which closes one.
static CLOSING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}(?::{3,}|/{3,}) *$").expect("a valid pattern"));
/// An identifier mkdocstrings documents, dotted, or the heading it is written as.
pub(crate) static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^ {0,3}(?:::: ?\w+(?:\.\w+)+|#{1,6} +::: ?\S.*) *$").expect("a valid pattern")
});
/// The characters a line of a paragraph written one short entry a line stays under.
const SHORT_ENTRY: usize = 60;
/// A URL, bare or an autolink.
const URL: &str = r"(?:<[A-Za-z][A-Za-z0-9+.-]*:[^<>\s]+>|[A-Za-z][A-Za-z0-9+.-]*://\S+)";
/// An admonition's first line, as Python-Markdown's `admonition` and `pymdownx.details` read one:
/// its type, then an optional title in double quotes; or a content tab's, as `pymdownx.tabbed`
/// reads one: `===`, an optional `!` or `+` marker, then a title in double quotes.
/// `admonition` needs a type; `pymdownx.details` takes a title alone (`??? "Title"`).
pub(crate) static ADMONITION: LazyLock<Regex> = LazyLock::new(|| {
    let kind = r"[\w-]+(?: +[\w-]+)*";
    let details = format!(r#"\?\?\?\+? ?(?:{kind})?(?: +"[^"]*")|\?\?\?\+? ?{kind}"#);
    Regex::new(&format!(
        r#"^(?:!!! ?{kind}(?: +"[^"]*")?|{details}|{TAB}) *$"#
    ))
    .expect("a valid pattern")
});
/// A content tab's first line, up to its title's closing quote, as `pymdownx.tabbed` reads one.
const TAB: &str = r#"===(?:\+|\+!|!\+|!)? +".*""#;
/// A whole line opening a content tab; `===` alone is a setext underline.
static TAB_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("^{TAB} *$")).expect("a valid pattern"));
/// The indentation of an admonition's body.
const ADMONITION_INDENT: &str = "    ";
/// What each line of a quote opens on.
const QUOTE_PREFIX: &str = "> ";
/// A label and one URL, and nothing else: `Diff: https://…`, `Docs : <…>`.
static LABEL_URL: LazyLock<Regex> = LazyLock::new(|| {
    let label = r"^(?:\*\*)?([\p{L}\p{N}][^:<>`\[\]]*?)[ \x{A0}\x{202F}]?:(?:\*\*)? +";
    Regex::new(&format!("{label}{URL}$")).expect("a valid pattern")
});
/// The words a label before a URL holds at most.
const LABEL_WORDS: usize = 3;
/// The characters a label before a URL holds at most, its colon included.
const LABEL_LENGTH: usize = 30;

/// One block of a Markdown file, by what the formatter does with it.
#[derive(Debug)]
enum Block<'a> {
    /// A heading: its level and its line.
    Heading(usize, &'a str),
    /// Lines kept as written that a tag spans or that hold only tags.
    Kept {
        /// The lines, as written.
        lines: Vec<&'a str>,
        /// Whether a line of the block above touches them, no blank line between.
        above: bool,
        /// Whether a line of the block below touches them, no blank line between.
        below: bool,
    },
    /// An admonition.
    Admonition {
        /// Its first line.
        header: &'a str,
        /// Whether a blank line follows its first line.
        gap: bool,
        /// Its body, unindented.
        body: Vec<&'a str>,
    },
    /// A list, formatted by `list::format`.
    List(Vec<&'a str>),
    /// A quote's content: its lines without their `>`.
    Quote(Vec<&'a str>),
    /// A raw HTML block: its lines kept, a long line of text broken, Markdown inside an element
    /// `md_in_html` reads it in formatted (`html`).
    Html(Vec<&'a str>),
    /// Kept as it is: the blocks the module documentation lists.
    Opaque(Vec<&'a str>),
    /// Blocks of a page kept with what parts them, one of which would render otherwise formatted
    /// (`fallback`).
    Held(Vec<&'a str>),
    /// A paragraph, filled to the width.
    Paragraph(Vec<&'a str>),
    /// A table, formatted by `table::format`.
    Table(Vec<&'a str>),
}

/// The blocks of a text.
struct Parsed<'a> {
    /// Its blocks, in order.
    blocks: Vec<Block<'a>>,
    /// For each block, whether it touches the block above it, no blank line between.
    touches: Vec<bool>,
    /// The index of the first line of each block.
    starts: Vec<usize>,
}

/// The text `parse` reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    /// A page, the only text to open on frontmatter.
    Page,
    /// An admonition's body, a quote or an HTML element in it included: its tables are kept as
    /// written.
    Admonition,
    /// A quote's content, outside an admonition.
    Quote,
    /// The Markdown content of an HTML element, outside an admonition.
    Html,
}

/// How a text is read and written.
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one answer for each question, each read alone"
)]
pub(crate) struct Options {
    /// What the user set.
    pub(crate) settings: Settings,
    /// Whether `md_in_html` reads Markdown inside an HTML element carrying `markdown`.
    pub(crate) md_in_html: bool,
    /// The containers read as such.
    pub(crate) containers: Containers,
    /// How many containers hold the text.
    depth: usize,
    /// How many of them are quotes of a list.
    listed: usize,
    /// Whether the page is one of a MkDocs site.
    on_site: bool,
    /// Whether a list right under a line of text gets a blank line above it.
    pub(crate) parts_lists: bool,
    /// How the lists are read.
    pub(crate) lists: Lists,
    /// Whether a line of a quote may open a callout (`Flavor::callouts`).
    callouts: bool,
    /// Whether a line that is no heading touches the last one of the text, under it.
    pub(crate) touched: bool,
}

impl Options {
    /// Return the options of a page written as `settings` set, read in `flavor`.
    fn of_page(settings: &Settings, flavor: &Flavor) -> Self {
        Self {
            settings: *settings,
            md_in_html: flavor.md_in_html,
            containers: flavor.containers,
            depth: 0,
            listed: 0,
            on_site: flavor.site.is_some(),
            parts_lists: true,
            lists: flavor.lists,
            callouts: flavor.callouts,
            touched: false,
        }
    }

    /// Return the options of a text one container deeper.
    fn nested(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }

    /// Return the options of a block that a line below has `touched`, or has not.
    pub(crate) fn touched(self, touched: bool) -> Self {
        Self { touched, ..self }
    }

    /// Return whether the paragraph that opens on `line` is a callout: outside a quote, a blank
    /// line would part the list under it from its box.
    pub(crate) fn opens_callout(self, line: &str) -> bool {
        self.callouts && CALLOUT.is_match(line.trim_start())
    }

    /// Return the options of the body of an admonition. Outside a site, GitHub and GitLab show it
    /// as a paragraph, where a blank line would turn the list under it into code.
    fn in_admonition(self) -> Self {
        Self {
            parts_lists: self.parts_lists && self.on_site,
            ..self
        }
    }
}

/// The containers past which a quote, an admonition or an HTML element is kept as written.
pub(crate) const MAX_NESTING: usize = 32;

/// The quotes held one in another's list past which one is kept as written: a list tries each quote
/// at two columns, which doubles the work at every level.
const MAX_LISTED: usize = 6;

/// The containers past which a quote with a lazy line is kept as written: the render of such a
/// quote is checked at each level.
const MAX_LAZY: usize = 6;

/// A page written.
pub(crate) struct Written {
    /// Its text.
    pub(crate) text: String,
    /// The lines of it kept as written on request, each run by its indexes.
    pub(crate) held: Vec<Range<usize>>,
    /// The lines of each block of the text it was written from, the blank lines under it left out,
    /// a run kept on request being one block.
    pub(crate) blocks: Vec<Range<usize>>,
}

/// The blocks of a page that take long to write, each with its lines once written: a page written
/// again finds most of them as they were.
#[derive(Default)]
pub(crate) struct Memo {
    /// The text written of each block, by its source.
    written: HashMap<String, String>,
}

impl Memo {
    /// Return the key of `block`: its source behind a letter for its kind and whether a line below
    /// has `touched` it, `None` for a block written in no time.
    fn key(block: &Block, touched: bool) -> Option<String> {
        let (kind, lines) = match block {
            Block::List(lines) => ("l".to_owned(), lines),
            Block::Quote(lines) => ("q".to_owned(), lines),
            Block::Html(lines) => ("h".to_owned(), lines),
            Block::Admonition { header, gap, body } => (format!("a{gap}{header}"), body),
            Block::Heading(..)
            | Block::Kept { .. }
            | Block::Opaque(_)
            | Block::Held(_)
            | Block::Paragraph(_)
            | Block::Table(_) => return None,
        };
        Some(format!("{kind}{touched}\n{}", lines.join("\n")))
    }

    /// Return the lines `write` makes of `block`, `touched` or not by a line below, taken from an
    /// earlier call on the same block.
    fn lines(
        &mut self,
        block: &Block,
        touched: bool,
        write: impl FnOnce() -> Vec<String>,
    ) -> Vec<String> {
        let Some(key) = Self::key(block, touched) else {
            return write();
        };
        if let Some(text) = self.written.get(&key) {
            return text.split('\n').map(str::to_owned).collect();
        }
        let lines = write();
        if !lines.is_empty() {
            self.written.insert(key, lines.join("\n"));
        }
        lines
    }
}

/// Return `text` written as `settings` set, read in `flavor`: its Jinja in its dialect, plain
/// Markdown when it has none; each run of lines of `held`, which opens on a block, as written. The
/// blocks `memo` holds, of a page written with the same settings and flavor, are not written again.
/// A page whose Jinja the lexer rejects is an error.
pub(crate) fn format_page(
    text: &str,
    settings: &Settings,
    flavor: &Flavor,
    held: &[Range<usize>],
    memo: &mut Memo,
) -> Result<Written, Rejected> {
    let masked = jinja::mask(text, flavor.jinja.as_ref())?;
    let lines: Vec<&str> = masked.text.lines().collect();
    let options = Options::of_page(settings, flavor);
    let parsed = parse(&lines, options, Within::Page, held);
    let (output, starts) = write(
        &parsed,
        settings.line_width,
        Within::Page,
        options,
        Some(memo),
    );
    let formatted = if output.is_empty() {
        String::new()
    } else {
        output.join("\n") + "\n"
    };
    let text = masked.restore(&formatted).ok_or_else(|| Rejected {
        line: None,
        message: "the formatter lost a Jinja tag".to_owned(),
    })?;
    let held = parsed
        .blocks
        .iter()
        .zip(starts)
        .filter_map(|(block, start)| match block {
            Block::Held(lines) => Some(start..start + lines.len()),
            Block::Heading(..)
            | Block::Kept { .. }
            | Block::Admonition { .. }
            | Block::List(_)
            | Block::Quote(_)
            | Block::Html(_)
            | Block::Opaque(_)
            | Block::Paragraph(_)
            | Block::Table(_) => None,
        })
        .collect();
    let ends = parsed.starts.iter().copied().skip(1).chain([lines.len()]);
    let blocks = parsed
        .starts
        .iter()
        .zip(ends)
        .map(|(&start, next)| start..start + trim_trailing_blank(&lines[start..next]).len())
        .collect();
    Ok(Written { text, held, blocks })
}

/// Return the lines of `parsed` alone, as `write` writes them.
fn render(parsed: &Parsed, width: LineWidth, within: Within, options: Options) -> Vec<String> {
    write(parsed, width, within, options, None).0
}

/// Return the lines of `parsed`, read `within` a text, prose filled to `width`, one blank line
/// between two blocks and as many above a `#` or `##` heading as `options` sets, none between kept
/// lines and a block that touches them, nor between two blocks that touch but for a heading; and
/// the index of the first line of each block. A block `memo` holds is not written again.
fn write(
    parsed: &Parsed,
    width: LineWidth,
    within: Within,
    options: Options,
    mut memo: Option<&mut Memo>,
) -> (Vec<String>, Vec<usize>) {
    let mut output: Vec<String> = Vec::new();
    let mut starts = Vec::new();
    for (index, block) in parsed.blocks.iter().enumerate() {
        if index > 0 {
            let blanks = blank_lines_above(parsed, index, options);
            output.extend(std::iter::repeat_n(String::new(), blanks));
        }
        starts.push(output.len());
        let below = parsed.blocks.get(index + 1);
        let options = options.touched(below.map_or(options.touched, |below| {
            let touched = parsed.touches[index + 1] && !matches!(below, Block::Heading(..));
            touched || opens_on_quote(block) && opens_on_quote(below)
        }));
        let write = || write_block(block, width, within, options);
        output.extend(match &mut memo {
            Some(memo) => memo.lines(block, options.touched, write),
            None => write(),
        });
    }
    (output, starts)
}

/// Return whether `block` starts with a quote. Python-Markdown reads two quotes as one, whatever
/// the blank lines between them.
fn opens_on_quote(block: &Block) -> bool {
    match block {
        Block::Quote(_) => true,
        Block::Paragraph(lines) | Block::Opaque(lines) | Block::Held(lines) => {
            lines[0].trim_start().starts_with('>')
        }
        Block::Heading(..)
        | Block::Kept { .. }
        | Block::Admonition { .. }
        | Block::List(_)
        | Block::Html(_)
        | Block::Table(_) => false,
    }
}

/// Return the lines of `block`, of a text `parse` read `within` another, prose filled to `width`.
fn write_block(block: &Block, width: LineWidth, within: Within, options: Options) -> Vec<String> {
    let content = |lines: &[&str], width: LineWidth, within: Within| {
        let options = match within {
            Within::Admonition => options.nested().in_admonition(),
            Within::Page | Within::Quote | Within::Html => options.nested(),
        };
        render(&parse(lines, options, within, &[]), width, within, options)
    };
    let inside = |other: Within| {
        if within == Within::Admonition {
            within
        } else {
            other
        }
    };
    match block {
        Block::Heading(_, line) => {
            vec![line.trim_end_matches(wrap::is_break_space).to_owned()]
        }
        Block::List(lines) => list::format(lines, width, options),
        Block::Opaque(lines) | Block::Held(lines) | Block::Kept { lines, .. } => {
            lines.iter().map(|line| (*line).to_owned()).collect()
        }
        Block::Admonition { header, gap, body } => {
            let mut output = vec![(*header).to_owned()];
            if *gap {
                output.push(String::new());
            }
            let width = width.behind(ADMONITION_INDENT.len());
            let body = content(body, width, Within::Admonition);
            output.extend(body.into_iter().map(|line| {
                if line.is_empty() {
                    line
                } else {
                    ADMONITION_INDENT.to_owned() + &line
                }
            }));
            output
        }
        Block::Paragraph(lines) => paragraph(lines, "", "", width),
        Block::Quote(lines) => {
            let written = content(
                lines,
                width.behind(QUOTE_PREFIX.len()),
                inside(Within::Quote),
            );
            let kept = options.callouts
                && !callouts(lines.iter().copied())
                    .eq(callouts(written.iter().map(String::as_str)));
            let as_written = || lines.iter().map(|line| (*line).to_owned()).collect();
            let lines: Vec<String> = if kept { as_written() } else { written };
            lines
                .into_iter()
                .map(|line| {
                    if line.is_empty() {
                        QUOTE_PREFIX.trim_end().to_owned()
                    } else {
                        QUOTE_PREFIX.to_owned() + &line
                    }
                })
                .collect()
        }
        Block::Table(lines) => table::format(lines, width),
        Block::Html(lines) => {
            let markdown =
                |lines: &[&str], width: LineWidth| content(lines, width, inside(Within::Html));
            html::format(lines, width, options.md_in_html, &markdown)
        }
    }
}

/// Return the lines among `lines`, the content of a quote, that open a callout: its kind.
fn callouts<'a>(lines: impl Iterator<Item = &'a str>) -> impl Iterator<Item = &'a str> {
    lines.filter_map(|line| Some(CALLOUT.find(line)?.as_str().trim_end()))
}

/// Return the count of blank lines between the block at `index` of `parsed`, not the first, and the
/// one above it.
fn blank_lines_above(parsed: &Parsed, index: usize, options: Options) -> usize {
    let (above, block) = (&parsed.blocks[index - 1], &parsed.blocks[index]);
    let kept = matches!(block, Block::Kept { above: true, .. })
        || matches!(above, Block::Kept { below: true, .. });
    // A heading ends the block above it and opens no block of the line under it, for every reader;
    // any other two blocks that touch may read as one, and keep touching.
    let heading = matches!(block, Block::Heading(..)) || matches!(above, Block::Heading(..));
    if kept || (parsed.touches[index] && !heading) {
        return 0;
    }
    let section = match block {
        Block::Heading(level, _) => *level <= 2,
        Block::Held(lines) => opens_section(lines[0]),
        Block::Kept { .. }
        | Block::Admonition { .. }
        | Block::List(_)
        | Block::Quote(_)
        | Block::Html(_)
        | Block::Opaque(_)
        | Block::Paragraph(_)
        | Block::Table(_) => false,
    };
    if section {
        options.settings.blank_lines_before_heading.lines()
    } else {
        1
    }
}

/// Return whether `line` is a heading written with `#`.
pub(crate) fn is_heading(line: &str) -> bool {
    HEADING.is_match(line)
}

/// Return whether `line` is a `#` or `##` heading.
fn opens_section(line: &str) -> bool {
    HEADING
        .captures(line)
        .is_some_and(|heading| heading[1].len() <= 2)
}

/// Return the lines of a paragraph filled to `width`, each `**Label:**` line opening a logical line
/// and each line that is only an attribute list standing as one, which `attr_list` reads on a line
/// alone. A kept line (`jinja::is_kept`) stands alone, after the prefix its place takes. Lines that
/// `LineWidth::filled` leaves too little room stay as typed under the first.
pub(crate) fn paragraph(lines: &[&str], first: &str, rest: &str, width: LineWidth) -> Vec<String> {
    let Some(limit) = width.columns() else {
        return keep_line_breaks(lines, first, rest);
    };
    if width.filled(rest.chars().count()).is_none() {
        let opening = format!("{first}{}", lines[0].trim_matches(wrap::is_break_space));
        let others = lines[1..].iter().map(|line| (*line).to_owned());
        return std::iter::once(opening).chain(others).collect();
    }
    let width = limit;
    let mut filled = Vec::new();
    let mut logical: Vec<&str> = Vec::new();
    let mut prefix = first;
    let mut after_attributes = false;
    for line in lines {
        if jinja::is_kept(line) {
            if !logical.is_empty() {
                filled.extend(fill_logical(&logical, prefix, rest, width));
                logical.clear();
                prefix = rest;
            }
            filled.push(if jinja::is_continued(line) {
                (*line).to_owned()
            } else {
                format!("{prefix}{}", line.trim_matches(wrap::is_break_space))
            });
            prefix = rest;
            after_attributes = false;
            continue;
        }
        let attributes = wrap::is_attribute_list(line) || stands_alone(line);
        if !logical.is_empty()
            && (HARD_START.is_match(line.trim_start()) || attributes || after_attributes)
        {
            filled.extend(fill_logical(&logical, prefix, rest, width));
            logical.clear();
            prefix = rest;
        }
        after_attributes = attributes;
        logical.push(line.trim_matches(wrap::is_break_space));
    }
    if !logical.is_empty() {
        filled.extend(fill_logical(&logical, prefix, rest, width));
    }
    filled
}

/// Return the lines of a paragraph each on its own line as typed, `first` before the first and
/// `rest` before the others in place of their indentation. A line that would open a block at that
/// column keeps the four spaces that make it text.
fn keep_line_breaks(lines: &[&str], first: &str, rest: &str) -> Vec<String> {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            if jinja::is_continued(line) {
                return (*line).to_owned();
            }
            let prefix = if index == 0 { first } else { rest };
            let text = line.trim_matches(wrap::is_break_space);
            let shield = if index > 0 && !jinja::is_kept(line) && interrupts_paragraph(text) {
                ADMONITION_INDENT
            } else {
                ""
            };
            format!("{prefix}{shield}{text}")
        })
        .collect()
}

/// Return whether `line` of a paragraph stands as a logical line of its own, as a line a reader
/// reads alone: an alert's marker (`[!NOTE]`), GitLab's `[[_TOC_]]` or `[TOC]`, or one holding only
/// Jinja tags, after an item's marker.
pub(crate) fn stands_alone(line: &str) -> bool {
    let line = line.trim_matches(wrap::is_break_space);
    ALONE.is_match(line) || jinja::holds_only_tags(line)
}

/// Return the lines of one logical line filled, the whole of it or any line of it that is a label
/// and a URL (`is_label_url`) kept as one word.
fn fill_logical(lines: &[&str], first: &str, rest: &str, width: usize) -> Vec<String> {
    let whole = lines.join(" ");
    if is_label_url(&whole, true) {
        return wrap::fill_words(vec![wrap::words(&whole).join(" ")], first, rest, width);
    }
    let mut words = Vec::new();
    let mut prose: Vec<&str> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if is_label_url(line, index == 0) {
            words.extend(wrap::words(&prose.join(" ")));
            prose.clear();
            words.push(wrap::words(line).join(" "));
        } else {
            prose.push(line);
        }
    }
    words.extend(wrap::words(&prose.join(" ")));
    wrap::fill_words(words, first, rest, width)
}

/// Return whether `line` is a label of at most `LABEL_WORDS` words and `LABEL_LENGTH` characters
/// and one URL, which no line break splits. A label past a logical line's start opens on a
/// capital: a lowercase one continues the sentence above it.
fn is_label_url(line: &str, opening: bool) -> bool {
    LABEL_URL.captures(line).is_some_and(|captures| {
        let label = &captures[1];
        label.split_whitespace().count() <= LABEL_WORDS
            && label.chars().count() < LABEL_LENGTH
            && (opening || label.starts_with(char::is_uppercase))
    })
}

/// Return the blocks of `lines`, read `within` a text, each run of `held` that a block opens on one
/// block, kept as written.
#[expect(
    clippy::too_many_lines,
    reason = "one branch for each kind of block, in the order they are tried"
)]
fn parse<'a>(
    lines: &[&'a str],
    options: Options,
    within: Within,
    held: &[Range<usize>],
) -> Parsed<'a> {
    let held_at = |start: usize| {
        let place = held.binary_search_by_key(&start, |range| range.start);
        place.ok().map(|place| &held[place])
    };
    let mut blocks = Vec::new();
    let mut touches = Vec::new();
    // The index of each block's first line.
    let mut starts = Vec::new();
    let mut index = 0;
    if within == Within::Page
        && held_at(0).is_none()
        && let Some(end) = front_matter_end(lines)
    {
        blocks.push(Block::Opaque(lines[..end].to_vec()));
        touches.push(false);
        starts.push(0);
        index = end;
    }
    let comments = comments_end(lines);
    let containers = container_ends(lines);
    // The index of the last list right under a line of text, which gets a blank line above it.
    let mut under_text = None;
    while index < lines.len() {
        let line = lines[index];
        if is_blank(line) {
            index += 1;
            continue;
        }
        let start = index;
        let touching = start > 0 && !is_blank(lines[start - 1]);
        touches.push(touching && (under_text != Some(start) || held_at(start).is_some()));
        starts.push(start);
        if let Some(range) = held_at(start) {
            index = range.end;
            blocks.push(Block::Held(lines[range.clone()].to_vec()));
        } else if jinja::is_kept(line) && !(LIST_ITEM.is_match(line) && leading_spaces(line) < 4) {
            index = run_end(lines, index + 1, jinja::is_kept);
            blocks.push(Block::Kept {
                lines: lines[start..index].to_vec(),
                above: touching,
                below: lines.get(index).is_some_and(|line| !is_blank(line)),
            });
        } else if QUOTE_FENCE.is_match(line) || line.trim() == MATH_FENCE {
            index = delimited_end(lines, start);
            // The quote's own lines are read past its `>>>`.
            let content = start + usize::from(QUOTE_FENCE.is_match(line));
            index = (content < index)
                .then(|| spaced_end(lines, content, index))
                .flatten()
                .unwrap_or(index);
            blocks.push(Block::Opaque(lines[start..index].to_vec()));
        } else if let Some(marker) = fence_opener(line) {
            index = fence_end(lines, index, marker);
            // One never closed holds the blank lines it ends on.
            blocks.push(Block::Opaque(lines[start..index].to_vec()));
        } else if let Some(end) = code_with_options_end(lines, start) {
            index = end;
            blocks.push(Block::Opaque(lines[start..index].to_vec()));
        } else if let Some(end) = container_end(lines, start, &containers) {
            let block = Block::Opaque(trim_trailing_blank(&lines[start..end]));
            index = push_unless_spaced(&mut blocks, block, lines, start, end);
        } else if let Some(heading) = HEADING.captures(line) {
            let heading = Block::Heading(heading[1].len(), line);
            index = push_unless_spaced(&mut blocks, heading, lines, start, start + 1);
        } else if opens_table(lines, index) {
            let (block, end) = table_block(lines, start, within, comments);
            index = push_unless_spaced(&mut blocks, block, lines, start, end);
        } else if THEMATIC_BREAK.is_match(line) {
            blocks.push(Block::Opaque(vec![line]));
            index += 1;
        } else if LIST_ITEM.is_match(line) && leading_spaces(line) < 4 {
            index = list::end(lines, index);
            if let Some(end) = end_over_html(lines, index, comments) {
                index = end;
                blocks.push(Block::Opaque(lines[start..index].to_vec()));
                continue;
            }
            let list = lines[start..index].to_vec();
            blocks.push(if underlines_item(lines, start, index) {
                Block::Opaque(list)
            } else {
                Block::List(list)
            });
            index = push_indented(
                &mut blocks,
                &mut touches,
                &mut starts,
                lines,
                index,
                comments,
            );
        } else if is_opaque_start(line) {
            index = opaque_end(lines, index, comments);
            let block = opaque_block(lines, start, index, options, comments);
            index = push_unless_spaced(&mut blocks, block, lines, start, index);
        } else {
            let (block, end) = text_block(lines, start, options);
            index = end;
            blocks.push(block);
            under_text = lines
                .get(end)
                .is_some_and(|line| is_marker_under_text(line))
                .then_some(end);
            // A marker under a line of text opens a list to CommonMark.
            if lines[start + 1..end]
                .iter()
                .any(|line| LIST_ITEM.is_match(line) && leading_spaces(line) < 4)
            {
                index = push_indented(&mut blocks, &mut touches, &mut starts, lines, end, comments);
            }
        }
    }
    keep_touching_as_written(&mut blocks, &touches, &starts, lines);
    debug_assert_eq!(blocks.len(), touches.len());
    Parsed {
        blocks,
        touches,
        starts,
    }
}

/// Push the lines of `lines` indented under the block that ends at `end`, blank lines between, and
/// return the index past them: CommonMark reads them in the last item of the list the block ends
/// on, which they would leave written at the margin. The comments of the text end at `comments`.
fn push_indented<'a>(
    blocks: &mut Vec<Block<'a>>,
    touches: &mut Vec<bool>,
    starts: &mut Vec<usize>,
    lines: &[&'a str],
    end: usize,
    comments: usize,
) -> usize {
    let start = run_end(lines, end, is_blank);
    let past = indented_end(lines, start, comments);
    if past == start {
        return end;
    }
    touches.push(!is_blank(lines[start - 1]));
    starts.push(start);
    blocks.push(Block::Opaque(lines[start..past].to_vec()));
    past
}

/// Return the block of the text opening on `lines[start]`, read with `options`, and the index past
/// it.
fn text_block<'a>(lines: &[&'a str], start: usize, options: Options) -> (Block<'a>, usize) {
    let mut end = start + 1;
    // Whether a marker may still open a list: only the first one under the text does. A text that
    // touches the block above it may be more of that block.
    let apart = start == 0 || is_blank(lines[start - 1]) || is_heading(lines[start - 1]);
    let mut parts_lists = options.parts_lists && apart && !options.opens_callout(lines[start]);
    while end < lines.len() && !HTML_TO_BLANK.is_match(lines[end]) {
        if is_marker_under_text(lines[end]) {
            let below = lines[end..].iter().map(|line| Some(*line));
            let below = below.chain(options.touched.then_some(None));
            if parts_lists && is_list_to_part(&lines[start..end], below) {
                break;
            }
            parts_lists = false;
        } else if interrupts_paragraph(lines[end]) {
            break;
        }
        end += 1;
    }
    // An end tag, or a tag Python-Markdown reads as text, runs the block on to a blank line.
    let html = lines
        .get(end)
        .is_some_and(|line| HTML_TO_BLANK.is_match(line) && html_block_tag(line).is_none());
    if html {
        end = run_end(lines, end, |line| !is_blank(line));
    }
    let spaced = spaced_end(lines, start, end);
    let end = spaced.unwrap_or(end);
    let block = lines[start..end].to_vec();
    // A title line one to three spaces in is text, and opens a container at the margin.
    let kept = html
        || spaced.is_some()
        || opens_admonition(lines[start].trim_start())
        || is_verbatim_paragraph(&block)
        || (block.len() > 1 && opens_description(lines, end))
        || is_entry_paragraph(&block, options.settings.line_width);
    let block = if kept {
        Block::Opaque(block)
    } else {
        Block::Paragraph(block)
    };
    (block, end)
}

/// Return the index past the front matter `lines`, a page, open on, or `None` when they open on
/// none: up to its delimiter again, `...` closing YAML too.
pub(crate) fn front_matter_end(lines: &[&str]) -> Option<usize> {
    let opening = lines.first()?.trim_end();
    if !FRONT_MATTER.contains(&opening) {
        return None;
    }
    let end = lines[1..].iter().position(|line| {
        let line = line.trim_end();
        line == opening || (opening == "---" && line == "...")
    })?;
    Some(end + 2)
}

/// Return the index past the last of `lines` that holds a `-->`: no comment opening there or below
/// closes.
fn comments_end(lines: &[&str]) -> usize {
    lines
        .iter()
        .rposition(|line| line.contains("-->"))
        .map_or(0, |last| last + 1)
}

/// Return, for the first line of each container of `lines`, the index past its last one: a `:::`
/// closed by the next `:::` alone no container inside takes, a `///` by one of as many slashes, or
/// at the end of the text, where `pymdownx.blocks` closes it. A `:::` never closed has none.
fn container_ends(lines: &[&str]) -> HashMap<usize, usize> {
    let mut ends = HashMap::new();
    let mut colons = Vec::new();
    // The first line of each block of slashes open, and its count of them; and the blocks open of
    // each count.
    let mut slashes: Vec<(usize, usize)> = Vec::new();
    let mut open: HashMap<usize, usize> = HashMap::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let start = index;
        index += 1;
        let count = line.trim().chars().take_while(|&next| next == '/').count();
        if let Some(marker) = fence_opener(line) {
            index = fence_end(lines, start, marker);
        } else if COLONS.is_match(line) {
            let options = lines.get(index).is_some_and(|next| is_indented(next));
            if !options && !IDENTIFIER.is_match(line) {
                colons.push(start);
            }
        } else if SLASHES.is_match(line) {
            slashes.push((start, count));
            *open.entry(count).or_default() += 1;
        } else if CLOSING.is_match(line) {
            if count == 0 {
                ends.extend(colons.pop().map(|opening| (opening, index)));
            } else if open.get(&count).is_some_and(|&blocks| blocks > 0) {
                // The blocks opened inside the one closed end with it, none of them closed.
                while let Some((opening, length)) = slashes.pop() {
                    *open.entry(length).or_default() -= 1;
                    if length == count {
                        ends.insert(opening, index);
                        break;
                    }
                }
            }
        }
    }
    ends.extend(
        slashes
            .into_iter()
            .map(|(opening, _)| (opening, lines.len())),
    );
    ends
}

/// Return the index past the container opening on `lines[start]`, one of `ends` or, when it is none
/// of them, up to the next blank line: an identifier mkdocstrings documents, its options under it.
/// `None` when the line opens none; a heading opens one only over options.
fn container_end(lines: &[&str], start: usize, ends: &HashMap<usize, usize>) -> Option<usize> {
    let options = lines.get(start + 1).is_some_and(|next| is_indented(next));
    let heading = HEADING.is_match(lines[start]);
    let opens = if heading {
        options && IDENTIFIER.is_match(lines[start])
    } else {
        is_container_line(lines[start])
    };
    opens.then(|| {
        let end = ends.get(&start).copied();
        end.unwrap_or_else(|| run_end(lines, start, |line| !is_blank(line)))
    })
}

/// Return whether `line` opens or closes a container written in `:::` or `///`.
pub(crate) fn is_container_line(line: &str) -> bool {
    COLONS.is_match(line) || SLASHES.is_match(line) || CLOSING.is_match(line)
}

/// Return whether `line` holds text four columns in or more.
fn is_indented(line: &str) -> bool {
    !is_blank(line) && indentation(line) >= 4
}

/// Return whether the first line of `lines` from `start` on that is not blank opens a description,
/// each line of the paragraph above it a term.
fn opens_description(lines: &[&str], start: usize) -> bool {
    lines[start..]
        .iter()
        .find(|line| !is_blank(line))
        .is_some_and(|line| indentation(line) < 4 && is_description(line.trim_start()))
}

/// Return whether `text`, a line past its indentation, is a description: a `:` and a space.
pub(crate) fn is_description(text: &str) -> bool {
    text.strip_prefix(':')
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// Push `block`, of `lines[start..end]`, onto `blocks`, and return the index past it; when it
/// leaves an element open that keeps its spaces, push the lines up to its end as written instead.
fn push_unless_spaced<'a>(
    blocks: &mut Vec<Block<'a>>,
    block: Block<'a>,
    lines: &[&'a str],
    start: usize,
    end: usize,
) -> usize {
    let Some(end) = spaced_end(lines, start, end) else {
        blocks.push(block);
        return end;
    };
    // One never closed holds the blank lines it ends on.
    blocks.push(Block::Opaque(lines[start..end].to_vec()));
    end
}

/// Return the index past the element that keeps its spaces opened in the block
/// `lines[start..end]` and not closed there: past its end tag and on to a blank line, or the end of
/// the text when it never closes. `None` when the block leaves none open, or is no text.
fn spaced_end(lines: &[&str], start: usize, end: usize) -> Option<usize> {
    if is_indented(lines[start]) {
        return None;
    }
    let mut place = leaves_spaced(&lines[start..end])?;
    let closing = lines[end..].iter().position(|line| {
        place.read(line);
        !place.keeps_spaces()
    });
    Some(closing.map_or(lines.len(), |offset| {
        run_end(lines, end + offset, |line| !is_blank(line))
    }))
}

/// Return what is open past `block` when that includes an element that keeps its spaces. `None`
/// for a quote or an admonition, whose content is read in turn and which closes what it opens.
pub(crate) fn leaves_spaced(block: &[&str]) -> Option<Place> {
    let first = block.first()?;
    if opens_admonition(first.trim_start()) || first.trim_start().starts_with('>') {
        return None;
    }
    let place = if html_block_tag(first.trim_start()).is_some() {
        past_html(block)
    } else {
        Inline::of(block).place
    };
    place.keeps_spaces().then_some(place)
}

/// Return what is open past `block`, a raw HTML block: CommonMark ends it at its first blank line,
/// and reads Markdown past that line, whose code opens nothing, but in an element that keeps its
/// spaces.
fn past_html(block: &[&str]) -> Place {
    let mut place = Place::default();
    let mut index = 0;
    while index < block.len() {
        let line = block[index];
        if place.keeps_spaces() || is_blank(line) {
            place.read(line);
            index += 1;
            continue;
        }
        if let Some(marker) = opening_fence(line).filter(|_| index > 0) {
            index = fence_end(block, index, marker);
            continue;
        }
        let end = run_end(block, index, |line| !is_blank(line));
        if index == 0 || line.trim_start().starts_with('<') && indentation(line) < 4 {
            for line in &block[index..end] {
                place.read(line);
            }
        } else if indentation(line) < 4 {
            place = Inline::after(place, &block[index..end]).place;
        }
        index = end;
    }
    place
}

/// Return the table opening on `lines[start]`, read `within` a text, and the index past it, the
/// comments of the text ending at `comments`. It runs to the next blank line, as Python-Markdown
/// reads it, a row without its pipes included; a raw HTML block, taken out before, ends it.
fn table_block<'a>(
    lines: &[&'a str],
    start: usize,
    within: Within,
    comments: usize,
) -> (Block<'a>, usize) {
    let mut index = run_end(lines, start, |line| {
        !is_blank(line) && fence_opener(line).is_none() && html_block_tag(line).is_none()
    });
    // Python-Markdown takes a fence out of its block and leaves one line in its place: a fence
    // right under the table, and the lines after it up to a blank line, render as more rows of it.
    // All are kept as written, a blank line between them changing the render, and a fence or a raw
    // HTML block among them taken whole.
    if lines
        .get(index)
        .is_some_and(|line| fence_opener(line).is_some())
    {
        while index < lines.len() && !is_blank(lines[index]) {
            index = whole_end(lines, index, comments);
        }
        return (
            Block::Opaque(trim_trailing_blank(&lines[start..index])),
            index,
        );
    }
    let rows = lines[start..index].to_vec();
    let aligned =
        rows.iter().all(|row| row.trim_start().starts_with('|')) || table::is_table(&rows);
    let block = if aligned && within != Within::Admonition {
        Block::Table(rows)
    } else {
        Block::Opaque(rows)
    };
    (block, index)
}

/// Keep as written each block of `blocks` that touches the block above it (`touches`), its first
/// line at `starts`, in `lines`.
fn keep_touching_as_written<'a>(
    blocks: &mut [Block<'a>],
    touches: &[bool],
    starts: &[usize],
    lines: &[&'a str],
) {
    // A block right under another, no blank line between, may read as part of it: a list under a
    // line of text is more of that text to Python-Markdown, a quote under a fence is code to it. It
    // is kept as written, but next to a heading or to lines kept for their Jinja, or an admonition
    // right under another, which Python-Markdown reads apart: the next tab of a group.
    for index in 1..blocks.len() {
        let apart = |block: &Block| {
            matches!(
                block,
                Block::Heading(..) | Block::Held(_) | Block::Kept { .. } | Block::Opaque(_)
            )
        };
        let admonition_pair = matches!(blocks[index], Block::Admonition { .. })
            && matches!(blocks[index - 1], Block::Admonition { .. });
        if touches[index]
            && !apart(&blocks[index])
            && !admonition_pair
            && !matches!(blocks[index - 1], Block::Heading(..) | Block::Kept { .. })
        {
            let end = starts.get(index + 1).copied().unwrap_or(lines.len());
            blocks[index] = Block::Opaque(trim_trailing_blank(&lines[starts[index]..end]));
        }
    }
}

/// Return the index past the GitLab multi-line quote (`>>>`) or the display math block (`$$`)
/// opening on `lines[start]`, which is kept whole as written; the end of the text when it never
/// closes.
fn delimited_end(lines: &[&str], start: usize) -> usize {
    let closing = |other: &str| {
        if lines[start].trim() == MATH_FENCE {
            other.trim() == MATH_FENCE
        } else {
            QUOTE_FENCE.is_match(other)
                && other.trim_end().chars().all(|character| character == '>')
        }
    };
    lines[start + 1..]
        .iter()
        .position(|other| closing(other))
        .map_or(lines.len(), |offset| start + offset + 2)
}

/// Return the block of `lines[start..end]`, opened by a line `is_opaque_start` reads, the comments
/// of the text ending at `comments`: an admonition `options` reads as one, a quote, a raw HTML
/// block, or lines kept as written, as is any of them past `MAX_NESTING` containers.
fn opaque_block<'a>(
    lines: &[&'a str],
    start: usize,
    end: usize,
    options: Options,
    comments: usize,
) -> Block<'a> {
    let block = trim_trailing_blank(&lines[start..end]);
    // CommonMark runs a raw HTML block on to a blank line: lines touching its end are kept
    // with it, as written.
    // One whose element never closes reads to the end of the page for Python-Markdown, to
    // a blank line for CommonMark: it is kept as written too.
    let html = html_block_end(lines, start, comments);
    let html_only =
        html.is_none_or(|(html_end, _)| html_end >= end && html_closes(lines, start, html_end));
    if options.depth >= MAX_NESTING {
        return Block::Opaque(block);
    }
    if opens_admonition(block[0]) && !options.containers.reads(block[0]) {
        return Block::Opaque(block);
    }
    let formatted = admonition(&block)
        .or_else(|| quote(&block, options))
        .or_else(|| {
            html_block_tag(block[0])
                .filter(|_| html_only)
                .map(|_| Block::Html(block.clone()))
        });
    formatted.unwrap_or(Block::Opaque(block))
}

/// Return whether a paragraph is written one entry a line, which a reflow would join into one line:
/// two lines or more, all whole code spans, all names with an address in angle brackets, or all
/// `key: value` lines; or each under `SHORT_ENTRY` characters, none but the last ending on `.`,
/// `?`, `!`, `;`, `,` or `:`, and each but the first opening as `opens_entry` reads an entry.
///
/// A line the next one's first word would not fit after is wrapped prose, its break forced by the
/// width: within `width` after a `key: value` line, within `SHORT_ENTRY` too after a short one.
fn is_entry_paragraph(lines: &[&str], width: LineWidth) -> bool {
    if lines.len() < 2 || lines.iter().any(|line| jinja::is_kept(line)) {
        return false;
    }
    let lines: Vec<&str> = lines
        .iter()
        .map(|line| line.trim_matches(wrap::is_break_space))
        .collect();
    let last = lines.len() - 1;
    let width = width.columns().unwrap_or(usize::MAX);
    let short_width = width.min(SHORT_ENTRY - 1);
    let room = |index: usize, width: usize| {
        lines.get(index + 1).is_none_or(|next| {
            let word = wrap::words(next)
                .first()
                .map_or(0, |word| word.chars().count());
            lines[index].chars().count() + 1 + word <= width
        })
    };
    let entries = lines.iter().all(|line| wrap::is_code_span(line))
        || lines.iter().all(|line| ADDRESS_LINE.is_match(line))
        || lines
            .iter()
            .enumerate()
            .all(|(index, line)| KEY_VALUE_LINE.is_match(line) && room(index, width));
    let short = lines.iter().enumerate().all(|(index, line)| {
        line.chars().count() <= short_width
            && room(index, short_width)
            && (index == last || !line.ends_with(['.', '?', '!', ';', ',', ':']))
            && (index == 0 || opens_entry(line))
    });
    entries || short
}

/// Return whether `line` opens as a short entry does: on a capital letter, after the markup of a
/// link, an image, a code span or emphasis, an opening parenthesis or quote; or on a number, such
/// as a date or a postal code, followed by such a word. A number closing a sentence or an item
/// (`400.`, `2)`) opens no entry.
fn opens_entry(line: &str) -> bool {
    let opens_on_capital = |text: &str| {
        text.trim_start_matches(['[', '!', '`', '*', '_', '(', '"', '\'', '«', '“', '‘'])
            .trim_start_matches(['\u{a0}', '\u{202f}'])
            .starts_with(char::is_uppercase)
    };
    match line.split_once(' ') {
        Some((number, rest)) if number.starts_with(char::is_numeric) => {
            !number.ends_with(['.', ')']) && opens_on_capital(rest)
        }
        _ => opens_on_capital(line),
    }
}

/// Return the admonition `lines` hold, its first line and its body, the body's lines all indented
/// by four spaces or continuing a tag; `None` when they hold none, or a line its body leaves out.
fn admonition<'a>(lines: &[&'a str]) -> Option<Block<'a>> {
    let (header, body) = lines.split_first()?;
    let indented =
        |line: &&str| is_blank(line) || leading_spaces(line) >= 4 || jinja::is_continued(line);
    if !ADMONITION.is_match(header)
        || body.iter().all(|line| is_blank(line))
        || !body.iter().all(indented)
    {
        return None;
    }
    let body = body
        .iter()
        .map(|line| {
            if is_blank(line) {
                ""
            } else {
                &line[leading_spaces(line).min(ADMONITION_INDENT.len())..]
            }
        })
        .collect::<Vec<_>>();
    let gap = is_blank(body[0]);
    let start = body.iter().position(|line| !is_blank(line)).unwrap_or(0);
    Some(Block::Admonition {
        header,
        gap,
        body: body[start..].to_vec(),
    })
}

/// Return the quote `lines`, of a text read with `options`, hold, each line without its `>` and the
/// space after it; `None` when the first line opens on no `>` at the first column, when a tab
/// follows one, or when the quote has no text. A lazy line, under the first and opening on no `>`,
/// is part of the quote as Python-Markdown's `BlockQuoteProcessor` reads it, and takes its `>`
/// back: its text stays as written, which that processor reads the same with or without the `>`.
/// `None` when CommonMark reads that line outside the quote. A quote nested in it stays in its
/// content, `>` and all, read there in turn.
fn quote<'a>(lines: &[&'a str], options: Options) -> Option<Block<'a>> {
    lines.first()?.strip_prefix('>')?;
    // An indented `>` under the first line is a lazy line to CommonMark and a quote marker to
    // Python-Markdown: such a quote is kept as written.
    if lines[1..]
        .iter()
        .any(|line| line.starts_with(' ') && line.trim_start().starts_with('>'))
        || lines.iter().any(|line| line.starts_with(">\t"))
        || lines
            .iter()
            .any(|line| FOLDED_CALLOUT.is_match(line) || options.callouts && CALLOUT.is_match(line))
    {
        return None;
    }
    let content: Vec<&str> = lines
        .iter()
        .map(|line| match line.strip_prefix('>') {
            Some(rest) => rest.strip_prefix(' ').unwrap_or(rest),
            None => line,
        })
        .collect();
    // An empty one has no text to write back behind its `>`.
    let empty = content.iter().all(|line| is_blank(line));
    let lazy = lines.iter().any(|line| !line.starts_with('>'));
    if empty || lazy && !joins_its_lazy_lines(lines, &content, options) {
        return None;
    }
    Some(Block::Quote(content))
}

/// Return whether the quote `lines`, of a text read with `options`, renders the same once each line
/// of its `content` has its `>`.
fn joins_its_lazy_lines(lines: &[&str], content: &[&str], options: Options) -> bool {
    // A tag alone ends the quote for GitHub, and is more of its text to CommonMark.
    let tag = |line: &&str| !line.starts_with('>') && is_lone_tag(line);
    if options.depth >= MAX_LAZY || lines.iter().any(tag) {
        return false;
    }
    let quoted: Vec<String> = content
        .iter()
        .map(|line| format!("{QUOTE_PREFIX}{line}"))
        .collect();
    let page = |text: String| Page::of(text, None, options.containers);
    page(lines.join("\n")).reads_as(&page(quoted.join("\n")))
}

/// Return the quote of a list that `lines` hold, formatted as one of a text read with `options` is,
/// prose filled to `width`, or `None` when they hold none or sit past `MAX_NESTING` containers or
/// `MAX_LISTED` quotes.
pub(crate) fn format_quote(
    lines: &[&str],
    width: LineWidth,
    options: Options,
) -> Option<Vec<String>> {
    if options.depth >= MAX_NESTING || options.listed >= MAX_LISTED {
        return None;
    }
    let block = quote(lines, options)?;
    let options = Options {
        listed: options.listed + 1,
        ..options
    };
    let parsed = Parsed {
        blocks: vec![block],
        touches: vec![false],
        starts: vec![0],
    };
    Some(render(&parsed, width, Within::Page, options))
}

/// Return whether `line` opens an admonition, a `pymdownx.details` block or a content tab: `!!!` or
/// `???` at its start, or a whole tab title line, `===` alone being a setext underline.
pub(crate) fn opens_admonition(line: &str) -> bool {
    line.starts_with("!!!") || line.starts_with("???") || TAB_TITLE.is_match(line)
}

/// Return whether `line` opens a block kept as it is, an admonition or a quote.
fn is_opaque_start(line: &str) -> bool {
    let trimmed = line.trim_start();
    indentation(line) >= 4
        || opens_admonition(line)
        || trimmed.starts_with('<')
        || trimmed.starts_with('>')
        || trimmed.starts_with("[^")
        || LINK_DEFINITION.is_match(line)
}

/// Return whether `lines`, a block nested in a list, is a paragraph a reflow keeps: no fence,
/// heading, table, list item, thematic break or block kept as written opens it, none of its lines
/// ends a paragraph, and nothing in it is kept whole, Jinja included.
pub(crate) fn is_plain_paragraph(lines: &[&str]) -> bool {
    let first = lines[0].trim_start();
    !lines.iter().any(|line| jinja::is_kept(line))
        && opening_fence(first).is_none()
        && !HEADING.is_match(first)
        && !first.starts_with('|')
        && !THEMATIC_BREAK.is_match(first)
        && !LIST_ITEM.is_match(first)
        && !is_opaque_start(first)
        && !is_container_line(first)
        && !is_verbatim_paragraph(lines)
        && lines[1..]
            .iter()
            .all(|line| !interrupts_paragraph(line.trim_start()))
}

/// Return whether `line` ends the paragraph above it: a blank line, or the start of a fence, a
/// heading, a list, an admonition, a content tab or a raw HTML block, a thematic break, a line of a
/// container (`is_container_line`), or a line kept for its Jinja that no tag above runs on. Inline
/// HTML, a quote, a link definition or a `|` line after a line of prose belongs to that paragraph,
/// as Python-Markdown reads it.
pub(crate) fn interrupts_paragraph(line: &str) -> bool {
    is_blank(line)
        || line.contains(jinja::KEPT)
        || fence_opener(line).is_some()
        || QUOTE_FENCE.is_match(line)
        || line.trim() == MATH_FENCE
        || HEADING.is_match(line)
        || opens_admonition(line)
        || is_container_line(line)
        || (opens_list(line) && leading_spaces(line) < 4)
        || html_block_tag(line).is_some()
        || breaks_after_text(line)
}

/// Return whether `line` is a thematic break under a line of text, where a line of `-` alone
/// underlines a setext heading instead.
pub(crate) fn breaks_after_text(line: &str) -> bool {
    THEMATIC_BREAK.is_match(line) && !SETEXT_UNDERLINE.is_match(line)
}

/// Return whether `lines[index]`, opening a block, opens a table, as Python-Markdown's `tables`
/// reads one at most three spaces in: a `|` line, or a header over a separator row with as many
/// cells, which opens no raw HTML block, taken out before.
fn opens_table(lines: &[&str], index: usize) -> bool {
    let line = lines[index];
    indentation(line) <= 3
        && html_block_tag(line).is_none()
        && (line.trim_start().starts_with('|')
            || (line.contains('|')
                && lines
                    .get(index + 1)
                    .is_some_and(|next| is_table_separator(next))
                && table::is_table(&lines[index..index + 2])))
}

/// Return what opens a raw HTML block on `line`, as Python-Markdown reads one at a line's start:
/// `!--` for a comment, or the lowercased name of a block-level tag.
pub(crate) fn html_block_tag(line: &str) -> Option<String> {
    let captures = HTML_BLOCK.captures(line)?;
    let Some(name) = captures.get(2) else {
        return Some("!--".to_owned());
    };
    let name = name.as_str().to_ascii_lowercase();
    BLOCK_TAGS.contains(&name.as_str()).then_some(name)
}

/// Return the raw HTML block opening on `lines[start]`: the index past it, and whether its end
/// closes its last line, under which a `|` line opens a table. It ends at the comment's `-->`, at
/// the end tag closing the opening one (the same tag nested inside counted), or at an empty tag
/// (`<hr>`, `<div />`); a tag never closed runs to the end of the text. `None` when the line opens
/// no such block, or a comment never closed, which Python-Markdown reads as text: no line from
/// `comments` on holds a `-->`.
pub(crate) fn html_block_end(
    lines: &[&str],
    start: usize,
    comments: usize,
) -> Option<(usize, bool)> {
    let name = html_block_tag(lines[start])?;
    if name == "!--" && start >= comments {
        return None;
    }
    let opening = leading_spaces(lines[start]);
    // The block is searched in a window of lines doubled until it ends there or the text does: an
    // end found in a window is the one the whole text gives, no tag or `-->` spanning a line break
    // past it.
    let mut count = 8;
    loop {
        let last = start.saturating_add(count).min(lines.len());
        let text = lines[start..last].join("\n");
        let found = if name == "hr" {
            Some(lines[start].find('>')? + 1)
        } else {
            html_end_in(&text, &name, opening)
        };
        match found {
            Some(end) => {
                let closes_line = text[end..].is_empty() || text[end..].starts_with('\n');
                return Some((start + text[..end].matches('\n').count() + 1, closes_line));
            }
            None if last == lines.len() => {
                return (name != "!--").then_some((lines.len(), true));
            }
            None => count *= 2,
        }
    }
}

/// The pattern of each block tag's opening and end tags, the end tag's `/` in the first group.
static BLOCK_TAG_PATTERNS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    BLOCK_TAGS
        .iter()
        .map(|name| {
            let pattern = format!(r"(?i)<(/?){name}(?:[\s/][^>]*)?>");
            (*name, Regex::new(&pattern).expect("a valid pattern"))
        })
        .collect()
});

/// Return the byte offset past the end of the raw HTML block that `text` opens with `name`, its
/// tag `opening` spaces in, or `None` when it does not end in `text`.
fn html_end_in(text: &str, name: &str, opening: usize) -> Option<usize> {
    if name == "!--" {
        return Some(text[opening + 4..].find("-->")? + opening + 7);
    }
    let (_, tags) = BLOCK_TAG_PATTERNS.iter().find(|(tag, _)| *tag == name)?;
    let mut depth = 0;
    for tag in tags.captures_iter(&text[opening..]) {
        let whole = tag.get(0).expect("group 0 is the whole match");
        if !tag[1].is_empty() {
            depth -= 1;
        } else if whole.as_str().ends_with("/>") {
            if depth == 0 {
                return Some(opening + whole.end());
            }
            continue;
        } else if depth > 0 && RAW_TEXT_TAGS.contains(&name) {
            continue;
        } else {
            depth += 1;
        }
        if depth == 0 {
            return Some(opening + whole.end());
        }
    }
    None
}

/// Return whether `line` opens a list after a line of text: a bullet, or an ordered marker
/// numbered 1, as CommonMark has it. `400. A serializer` continues the sentence above it.
pub(crate) fn opens_list(line: &str) -> bool {
    LIST_ITEM.captures(line).is_some_and(|captures| {
        let marker = &captures[2];
        !marker.starts_with(|character: char| character.is_ascii_digit())
            || marker.trim_end_matches(['.', ')']) == "1"
    })
}

/// Return whether a paragraph is kept as it is: one holding inline HTML, a quote or a `#` at a
/// line's start, the last a heading to Python-Markdown with or without a space after it; a line
/// past the first opening on a list marker, which CommonMark may read as a list and Python-Markdown
/// as more of the paragraph, or the other way round in a list item; a line opening on the `: ` of a
/// description; a hard line break, a link or abbreviation definition, a snippet inclusion, a setext
/// heading's underline or a table's separator row, none of which survives a reflow; or one whose
/// spaces or line breaks show (`Inline::spaces_show`). A line is judged at any indentation, the
/// paragraph's own included: an item's text or a block nested in a list is read from its column.
///
/// A line opening inside a code span a line above it opened is that span's text: the fill joins the
/// span back into one word.
pub(crate) fn is_verbatim_paragraph(lines: &[&str]) -> bool {
    if Inline::of(lines).spaces_show || holds_code_block(lines) {
        return true;
    }
    let in_span = wrap::lines_opening_in_code_span(lines);
    lines
        .iter()
        .zip(in_span)
        .enumerate()
        .any(|(index, (line, in_span))| {
            let trimmed = line.trim_start();
            (!in_span && trimmed.starts_with(['<', '>', '#']))
                || (!in_span && index > 0 && LIST_ITEM.is_match(trimmed))
                || (!in_span && is_description(trimmed))
                || line.ends_with("  ")
                || line.ends_with('\\')
                || LINK_DEFINITION.is_match(trimmed)
                || FENCE_WITH_OPTIONS.is_match(trimmed)
                || wrap::ABBREVIATION.is_match(trimmed)
                || wrap::SNIPPET_LINE.is_match(trimmed)
                || SETEXT_UNDERLINE.is_match(trimmed)
                || is_table_separator(line)
        })
}

/// Return whether `line` reads as a table's separator row: dashes, colons and spaces, split by `|`.
pub(crate) fn is_table_separator(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line
            .chars()
            .all(|character| matches!(character, '|' | ':' | '-' | ' '))
}

/// Return the index past the fenced block opening at `start` with `marker`, or the end of the text
/// when it never closes.
pub(crate) fn fence_end(lines: &[&str], start: usize, marker: &str) -> usize {
    lines[start + 1..]
        .iter()
        .position(|line| closes_fence(line, marker))
        .map_or(lines.len(), |offset| start + offset + 2)
}

/// Return whether a line of a paragraph opens a fence and one below closes it: four spaces in, text
/// to CommonMark, and code to `pymdownx.superfences`.
fn holds_code_block(lines: &[&str]) -> bool {
    let fence = |(index, line): (usize, &&str)| Some((index, opening_fence(line)?.to_owned()));
    lines
        .iter()
        .enumerate()
        .find_map(fence)
        .is_some_and(|(index, marker)| {
            lines[index + 1..]
                .iter()
                .any(|line| closes_fence(line, &marker))
        })
}

/// Return whether a line of `-` or `=` underlines an item of the list `lines[start..end]`, or its
/// last one from right under it: Python-Markdown reads a heading in an item of one line under a
/// blank one.
fn underlines_item(lines: &[&str], start: usize, end: usize) -> bool {
    (start + 1..lines.len().min(end + 1)).any(|index| {
        SETEXT_UNDERLINE.is_match(lines[index].trim_start())
            && LIST_ITEM.is_match(lines[index - 1])
            && leading_spaces(lines[index]) == leading_spaces(lines[index - 1])
            && (index == start + 1 || is_blank(lines[index - 2]))
    })
}

/// Return the index past the code block that opens at `start` on a `FENCE_WITH_OPTIONS`, `None`
/// without such a fence or when it never closes.
fn code_with_options_end(lines: &[&str], start: usize) -> Option<usize> {
    let marker = FENCE_WITH_OPTIONS.captures(lines[start])?.get(1)?;
    let end = fence_end(lines, start, marker.as_str());
    closes_fence(lines[end - 1], marker.as_str()).then_some(end)
}

/// Return the marker a line opens a fence with, at any indentation, as CommonMark reads an opener:
/// three or more backticks or tildes, a backtick fence's info string holding no backtick. A line
/// such as ```` ```[OS][VLAN]``` ```` opens on a code span instead. The indentation is left to the
/// caller: a fence nested in a list item sits as far in as the item's text.
pub(crate) fn opening_fence(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let character = trimmed
        .chars()
        .next()
        .filter(|&first| first == '`' || first == '~')?;
    let run = trimmed
        .chars()
        .take_while(|&next| next == character)
        .count();
    let info = &trimmed[run..];
    (run >= 3 && !(character == '`' && info.contains('`'))).then(|| &trimmed[..run])
}

/// Return the marker `line` opens a fence with as a block's first line, as `opening_fence` reads
/// one, at most three spaces in.
fn fence_opener(line: &str) -> Option<&str> {
    opening_fence(line).filter(|_| indentation(line) <= 3)
}

/// Return whether `line` closes the fence opened with `marker`: that character alone, at least as
/// many times, nothing but spaces around it.
pub(crate) fn closes_fence(line: &str, marker: &str) -> bool {
    let character = marker
        .chars()
        .next()
        .expect("a fence marker holds at least three characters");
    let trimmed = line.trim_matches(wrap::is_break_space);
    trimmed.len() >= marker.len() && trimmed.chars().all(|next| next == character)
}

/// Return the index past an opaque block: up to the next blank line, for a raw HTML block past
/// its end first, on to a blank line whatever follows when CommonMark runs it on
/// (`runs_to_blank_line`), and for an admonition or indented code, on through the blank lines
/// followed by lines indented by four spaces, an admonition up to the next one at its column, where
/// Python-Markdown ends its body. A `|` line right under the end of a comment opens a table and
/// ends it; one under a link or footnote definition is kept with it, as written. The comments of
/// the text end at `comments`.
fn opaque_end(lines: &[&str], start: usize, comments: usize) -> usize {
    let admonition = opens_admonition(lines[start]);
    let indented_body = admonition || indentation(lines[start]) >= 4;
    let html = html_block_end(lines, start, comments);
    let mut index = html.map_or(start + 1, |(end, _)| end);
    if runs_to_blank_line(lines[start]) {
        return run_end(lines, index, |line| !is_blank(line));
    }
    if html.is_some_and(|(_, closes_line)| closes_line)
        && lines.get(index).is_some_and(|line| line.starts_with('|'))
    {
        return index;
    }
    while index < lines.len() {
        let line = lines[index];
        if is_blank(line) {
            let next = lines[index..].iter().position(|line| !is_blank(line));
            match next {
                Some(offset) if indented_body && indentation(lines[index + offset]) >= 4 => {
                    index += offset;
                }
                _ => break,
            }
        } else if (!indented_body || admonition && opens_admonition(line))
            && interrupts_paragraph(line)
        {
            break;
        } else if !indented_body && HTML_TO_BLANK.is_match(line) {
            return run_end(lines, index, |line| !is_blank(line));
        } else {
            index += 1;
        }
    }
    index
}

/// Return whether the raw HTML block `lines[start..end]` ends before the end of the text, or on its
/// last line with the end tag of its element.
pub(crate) fn html_closes(lines: &[&str], start: usize, end: usize) -> bool {
    let Some(name) = html_block_tag(lines[start]) else {
        return true;
    };
    end < lines.len()
        || name == "!--"
        || name == "hr"
        || lines[end - 1]
            .to_ascii_lowercase()
            .contains(&format!("</{name}"))
        || lines[end - 1].trim_end().ends_with("/>")
}

/// Return whether the raw HTML block opening on `line` runs on to a blank line as CommonMark reads
/// it, past its end tag: any but a comment and the elements whose end tag ends it (`<pre>`,
/// `<script>`, `<style>`, `<textarea>`); the end tag of a block, and a tag alone on its line, open
/// one too.
fn runs_to_blank_line(line: &str) -> bool {
    match html_block_tag(line) {
        Some(tag) => !matches!(
            tag.as_str(),
            "!--" | "pre" | "script" | "style" | "textarea"
        ),
        None => HTML_TO_BLANK.is_match(line) || LONE_TAG.is_match(line),
    }
}

/// Return whether `line` holds a tag alone that opens raw HTML under a blank line and none under a
/// line of text, as CommonMark reads it: any but a block-level one and `<pre>` and its like.
pub(crate) fn is_lone_tag(line: &str) -> bool {
    LONE_TAG.is_match(line) && !HTML_TO_BLANK.is_match(line) && !VERBATIM_TAG.is_match(line)
}

/// Return the index past the list whose items end at `end` when a raw HTML block right under them
/// goes on into more items: CommonMark reads the block in the last item, and the list past it.
/// `None` when no such block touches them, or none of its lines past its end tag opens an item. The
/// comments of the text end at `comments`.
fn end_over_html(lines: &[&str], end: usize, comments: usize) -> Option<usize> {
    let mut end = end;
    let mut found = None;
    while lines
        .get(end)
        .is_some_and(|line| leading_spaces(line) >= 2 && html_block_tag(line).is_some())
        && let Some((html_end, _)) = html_block_end(lines, end, comments)
    {
        let past = run_end(lines, html_end, |line| !is_blank(line));
        if !lines[html_end..past]
            .iter()
            .any(|line| LIST_ITEM.is_match(line))
        {
            break;
        }
        // The list goes on past the blank line as past any other.
        let next = run_end(lines, past, is_blank);
        let goes_on = lines
            .get(next)
            .is_some_and(|line| LIST_ITEM.is_match(line) || indentation(line) >= 2);
        end = if goes_on {
            list::end(lines, next)
        } else {
            past
        };
        found = Some(end);
    }
    found
}

/// Return the index of the first line of `lines` from `start` on that fails `keep`, or their count
/// when none does.
fn run_end(lines: &[&str], start: usize, keep: impl Fn(&str) -> bool) -> usize {
    lines[start..]
        .iter()
        .position(|line| !keep(line))
        .map_or(lines.len(), |end| start + end)
}

/// Return the index past the last line of text of the run of lines from `start` indented by two
/// columns or more, blank lines, fences and raw HTML blocks among them taken whole. The comments of
/// the text end at `comments`.
fn indented_end(lines: &[&str], start: usize, comments: usize) -> usize {
    let mut index = start;
    let mut end = start;
    while index < lines.len() {
        if is_blank(lines[index]) {
            index += 1;
        } else if indentation(lines[index]) >= 2 {
            index = whole_end(lines, index, comments);
            end = index;
        } else {
            break;
        }
    }
    end
}

/// Return the index past the fence or the raw HTML block opening on `lines[start]`, else past that
/// line. The comments of the text end at `comments`.
fn whole_end(lines: &[&str], start: usize, comments: usize) -> usize {
    if let Some(marker) = fence_opener(lines[start]) {
        return fence_end(lines, start, marker);
    }
    html_block_end(lines, start, comments).map_or(start + 1, |(end, _)| end.max(start + 1))
}

/// Return `lines` without their trailing blank lines.
fn trim_trailing_blank<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let end = lines
        .iter()
        .rposition(|line| !is_blank(line))
        .map_or(0, |end| end + 1);
    lines[..end].to_vec()
}

/// Return whether `line` holds nothing but spaces that break, a no-break space being text.
pub(crate) fn is_blank(line: &str) -> bool {
    line.trim_matches(wrap::is_break_space).is_empty()
}

/// Return the column the text of `line` opens at, as CommonMark counts it, a tab reaching the next
/// multiple of four.
pub(crate) fn indentation(line: &str) -> usize {
    let mut column = 0;
    for character in line.chars() {
        match character {
            ' ' => column += 1,
            '\t' => column = (column / 4 + 1) * 4,
            _ => break,
        }
    }
    column
}

/// Return the count of spaces opening `line`.
pub(crate) fn leading_spaces(line: &str) -> usize {
    line.chars()
        .take_while(|&character| character == ' ')
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return `text` written once as `settings` set.
    fn written(text: &str, settings: &Settings) -> String {
        format_page(
            text,
            settings,
            &Flavor::default(),
            &[],
            &mut Memo::default(),
        )
        .unwrap()
        .text
    }

    /// Return `text` formatted with the defaults.
    fn format(text: &str) -> String {
        written(text, &Settings::default())
    }

    #[test]
    fn a_label_holds_three_words_and_29_characters_before_its_colon() {
        let url = "https://git.example.org/a";
        assert!(is_label_url(&format!("Merge request page: {url}"), true));
        assert!(is_label_url(&format!("**Docs**: <{url}>"), true));
        assert!(is_label_url(&format!("**Docs:** {url}"), true));
        assert!(is_label_url(&format!("{}: {url}", "x".repeat(29)), true));
        assert!(!is_label_url(&format!("{}: {url}", "x".repeat(30)), true));
        assert!(!is_label_url(&format!("A merge request page: {url}"), true));
        assert!(!is_label_url(&format!("the page: {url}"), false));
        assert!(!is_label_url(&format!("Diff: {url} and more"), true));
    }

    #[test]
    fn a_tag_in_a_table_counts_its_own_width() {
        let text = "| a | {{ x }} |\n|---|---|\n| long cell | b |\n";
        assert_eq!(
            format(text),
            "| a         | {{ x }} |\n|-----------|---------|\n| long cell | b       |\n"
        );
    }

    #[test]
    fn a_table_with_a_column_past_200_characters_keeps_its_rows_at_any_width() {
        let table = |length: usize| {
            format!(
                "| a | b |\n|---|---|\n| {} | c |\n| d | e |\n",
                "x".repeat(length)
            )
        };
        for line_width in [LineWidth::OFF, LineWidth::new(9_000).unwrap()] {
            let settings = Settings {
                line_width,
                ..Settings::default()
            };
            let format = |text: &str| written(text, &settings);
            assert_eq!(format(&table(201)), table(201));
            assert!(format(&table(200)).starts_with(&format!("| a{} | b |\n", " ".repeat(199))));
        }
    }

    #[test]
    fn an_equals_line_that_opens_no_tab_stays_prose_or_an_underline() {
        assert_eq!(format("Title\n===\n"), "Title\n===\n");
        assert_eq!(format("a === b\nc\n"), "a === b c\n");
        assert_eq!(format("a\n=== b\n"), "a === b\n");
    }

    #[test]
    fn a_no_break_space_binds_its_words() {
        let text =
            "Mot\u{a0}: valeur\u{202f}; 1\u{2007}000\n\u{a0}suite\n\n* a\u{a0}b `c\u{a0}d`\n";
        assert_eq!(
            format(text),
            "Mot\u{a0}: valeur\u{202f}; 1\u{2007}000 \u{a0}suite\n\n* a\u{a0}b `c\u{a0}d`\n"
        );
    }

    #[test]
    fn quotes_nested_a_hundred_thousand_deep_format_without_overflow() {
        let deep = format!("a\nb\n\n{}c\n", "> ".repeat(100_000));
        let formatted = std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(move || crate::format(&deep, &Settings::default(), &Flavor::default()).ok())
            .unwrap()
            .join()
            .unwrap()
            .unwrap();
        assert!(formatted.starts_with("a b\n\n> > > "));
    }

    #[test]
    fn without_a_width_a_paragraph_keeps_its_lines() {
        let settings = Settings {
            line_width: LineWidth::OFF,
            ..Settings::default()
        };
        let long = "word ".repeat(40);
        let text = format!("{long}\n  second   line\n\n- item\nlazy\n  - nested\n    more\n");
        assert_eq!(
            written(&text, &settings),
            format!(
                "{}\nsecond   line\n\n* item\n  lazy\n    * nested\n      more\n",
                long.trim_end()
            )
        );
        let shielded = "text\n      ```\nmore\n";
        assert_eq!(written(shielded, &settings), "text\n    ```\nmore\n");
    }

    #[test]
    fn a_page_holding_a_run_of_lines_names_the_lines_it_takes() {
        let text = "a\nb\n\n# T   #\n\n-   c\n\nd   e\n";
        let settings = Settings::default();
        let held = std::slice::from_ref(&(3..6));
        let memo = &mut Memo::default();
        let page = format_page(text, &settings, &Flavor::default(), &[], memo).unwrap();
        assert_eq!(page.blocks, [0..2, 3..4, 5..6, 7..8]);
        let page = format_page(text, &settings, &Flavor::default(), held, memo).unwrap();
        assert_eq!(page.blocks, [0..2, 3..6, 7..8]);
        assert_eq!(page.text, "a b\n\n\n# T   #\n\n-   c\n\nd e\n");
        assert_eq!(page.held, held);
    }
}
