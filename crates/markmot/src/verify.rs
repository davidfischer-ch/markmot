//! The render check: the page before and after formatting parse to the same document under every
//! renderer that reads it.
//!
//! Each text is parsed with `comrak` once per `Renderer` (CommonMark, GitHub, GitLab), and its tree
//! reduced to a list of nodes normalized for what formatting may change and nothing else: a soft
//! break reads as a space, a run of spaces in text as one, a list's marker character and the
//! numbers of its items past the first are not read, nor a table cell's padding, and a raw HTML
//! block's spaces collapse as a browser collapses them. The quoted value of an attribute, and any
//! text while an element that keeps its spaces is open, compare as written. A list whose items each
//! hold one paragraph may go from loose to tight, the blank lines between its items removed, and no
//! other way. An admonition, a `pymdownx.details` body or a content tab whose extension the site
//! enables, indented code to CommonMark, is lifted out first and compared as a document of its own,
//! its title line as written. Jinja compares as the exact text of its tags and of the lines it
//! spans.

use std::cell::OnceCell;
use std::error::Error;
use std::fmt;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::LazyLock;

use comrak::nodes::{AstNode, ListType, NodeValue};
use comrak::{Arena, Options, parse_document};
use regex::Regex;

use crate::blocks::{ADMONITION, MAX_NESTING};
use crate::flavor::Containers;
use crate::jinja::{self, Dialect};
use crate::refusal::Refusal;
use crate::spaces::{Place, holds_comment};

/// The longest excerpt of a node a difference quotes.
const EXCERPT: usize = 80;

/// The leading spaces and quote markers a line's block sits behind.
static CONTAINER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ >]*").expect("a valid pattern"));

/// A renderer of Markdown a page may be shown with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Renderer {
    /// CommonMark, no extension.
    CommonMark,
    /// GitHub Flavored Markdown.
    GitHub,
    /// GitLab Flavored Markdown, as GitLab's `glfm_markdown` sets `comrak`.
    GitLab,
}

impl Renderer {
    /// Every renderer, in the order a difference is looked for.
    pub(crate) const ALL: [Self; 3] = [Self::CommonMark, Self::GitHub, Self::GitLab];

    /// Return the HTML this renderer makes of `text`, raw HTML left out.
    #[must_use]
    pub fn html(self, text: &str) -> String {
        comrak::markdown_to_html(text, &self.options())
    }

    /// Return the `comrak` options that read a page as this renderer does.
    pub(crate) fn options(self) -> Options<'static> {
        let mut options = Options::default();
        if self == Self::CommonMark {
            return options;
        }
        let extension = &mut options.extension;
        extension.table = true;
        extension.strikethrough = true;
        extension.autolink = true;
        extension.tasklist = true;
        extension.footnotes = true;
        extension.alerts = true;
        if self == Self::GitLab {
            extension.multiline_block_quotes = true;
            extension.math_dollars = true;
            extension.math_dollars_block = true;
            extension.math_code = true;
            extension.front_matter_delimiter = Some("---".to_owned());
            extension.description_lists = true;
        }
        options
    }
}

impl fmt::Display for Renderer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::CommonMark => "CommonMark",
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
        })
    }
}

/// Where two texts first read differently. Its message leaves out the line.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Difference {
    /// The renderer, `None` for Jinja or an admonition's title, read alike by every one.
    pub renderer: Option<Renderer>,
    /// The line of the text before formatting.
    pub line: usize,
    /// The node read there.
    pub node: String,
}

impl fmt::Display for Difference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.renderer {
            Some(renderer) => write!(formatter, "{renderer}: {}", self.node),
            None => formatter.write_str(&self.node),
        }
    }
}

impl Error for Difference {}

/// Return whether `before` and `after` render alike under every `Renderer`, their Jinja read in
/// `dialect` and the containers `containers` reads lifted out; the first difference when they do
/// not, or the first container past `MAX_NESTING`, which is not compared.
pub(crate) fn compare(
    before: &str,
    after: &str,
    dialect: Option<&Dialect>,
    containers: Containers,
) -> Result<(), Refusal> {
    let page = |text: &str| Page::of(text.to_owned(), dialect, containers);
    page(before).compare(&page(after))
}

/// Where two pages first render differently.
pub(crate) struct Spot {
    /// The renderer, `None` for Jinja or an admonition's title, read alike by every one.
    pub(crate) renderer: Option<Renderer>,
    /// The line of the page before formatting.
    pub(crate) line: usize,
}

/// A page read for the check. Each renderer parses it once, when it is first compared.
pub(crate) struct Page {
    /// Its text.
    text: String,
    /// Its tags, in page order, `None` when its Jinja is not read.
    tags: Option<Vec<String>>,
    /// What it holds, its containers lifted out.
    document: Document,
}

impl Page {
    /// Return the page `text`, its Jinja read in `dialect`, the containers `containers` reads
    /// lifted out.
    pub(crate) fn of(text: String, dialect: Option<&Dialect>, containers: Containers) -> Self {
        Self {
            tags: jinja::tags(&text, dialect),
            document: Document::of(&Text::of(&text), containers, 0),
            text,
        }
    }

    /// Return whether the page renders as `after` does under every `Renderer`; the first
    /// difference when it does not, or the first container past `MAX_NESTING`.
    pub(crate) fn compare(&self, after: &Self) -> Result<(), Refusal> {
        self.compare_tags(after).map_err(Refusal::Render)?;
        self.document
            .mismatch(&after.document, 0)
            .map_or(Ok(()), |mismatch| Err(mismatch.into()))
    }

    /// Return where the page first renders otherwise than `after`, `None` when it does not, or the
    /// first container past `MAX_NESTING`: `compare` without the nodes read there, which it parses
    /// both texts again to describe.
    pub(crate) fn locate(&self, after: &Self) -> Result<Option<Spot>, Refusal> {
        if let Err(difference) = self.compare_tags(after) {
            return Ok(Some(Spot {
                renderer: None,
                line: difference.line,
            }));
        }
        match self.document.mismatch(&after.document, 0) {
            None => Ok(None),
            Some(Mismatch::Node {
                before,
                renderer,
                index,
                ..
            }) => Ok(Some(Spot {
                renderer: Some(renderer),
                line: before.line_of(renderer, index),
            })),
            Some(Mismatch::Title(admonition)) => Ok(Some(Spot {
                renderer: None,
                line: admonition.number,
            })),
            Some(nesting @ Mismatch::Nesting(_)) => Err(nesting.into()),
        }
    }

    /// Return whether the page, whose Jinja is not read, renders as `after` does.
    pub(crate) fn reads_as(&self, after: &Self) -> bool {
        self.document.mismatch(&after.document, 0).is_none()
    }

    /// Return whether the Jinja of the page and of `after` is the same text, tag for tag.
    fn compare_tags(&self, after: &Self) -> Result<(), Difference> {
        let Some(before) = &self.tags else {
            return Ok(());
        };
        let after = after.tags.as_deref().unwrap_or_default();
        if before == after {
            return Ok(());
        }
        let index = before
            .iter()
            .zip(after)
            .position(|(left, right)| left != right)
            .unwrap_or(before.len().min(after.len()));
        let tag = before
            .get(index)
            .or(after.get(index))
            .map_or("", String::as_str);
        // The same tag may stand several times above: each is looked for past the one before it.
        let (_, mut offset) = jinja::front_matter(&self.text);
        for above in &before[..index.min(before.len())] {
            if let Some(found) = self.text[offset..].find(above.as_str()) {
                offset += found + above.len();
            }
        }
        offset += self.text[offset..].find(tag).unwrap_or(0);
        let line = self.text[..offset].matches('\n').count() + 1;
        Err(Difference {
            renderer: None,
            line,
            node: format!("Jinja `{}`", excerpt(tag)),
        })
    }

    /// Return the index of each block `renderer` reads otherwise in the page than in `after`, the
    /// first lines of whose blocks, counted from 0, are at `starts` and at `after_starts`, block
    /// for block.
    pub(crate) fn differing(
        &self,
        after: &Self,
        renderer: Renderer,
        starts: &[usize],
        after_starts: &[usize],
    ) -> Vec<usize> {
        let before = self.document.nodes_by_block(renderer, starts);
        let after = after.document.nodes_by_block(renderer, after_starts);
        let mut others = after.as_slice();
        let mut found = Vec::new();
        let mut take = |block: usize, nodes: &[(usize, Node)]| {
            let end = others.partition_point(|&(other, _)| other <= block);
            let (own, rest) = others.split_at(end);
            others = rest;
            let alike = own.len() == nodes.len()
                && nodes
                    .iter()
                    .zip(own)
                    .all(|((left, node), (right, other))| left == right && node.reads_as(*other));
            if !alike {
                found.push(block);
            }
        };
        let mut nodes = before.as_slice();
        while let Some(&(block, _)) = nodes.first() {
            let end = nodes.partition_point(|&(other, _)| other <= block);
            let (own, rest) = nodes.split_at(end);
            take(block, own);
            nodes = rest;
        }
        found
    }
}

/// A text lifted from a page.
#[derive(Clone, Debug)]
pub(crate) struct Text {
    /// Its lines.
    pub(crate) lines: Vec<String>,
    /// For each line, its line number in the page it was lifted from.
    pub(crate) numbers: Vec<usize>,
}

impl Text {
    /// Return the whole page `text`, each line numbered from 1. A carriage return ends a line, as
    /// CommonMark reads it, the line feed after it included.
    pub(crate) fn of(text: &str) -> Self {
        let text = text.replace("\r\n", "\n");
        let mut lines: Vec<String> = text.split(['\n', '\r']).map(str::to_owned).collect();
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let numbers = (1..=lines.len()).collect();
        Self { lines, numbers }
    }

    /// Return the line number in the page of line `line` of the text, counted from 1, past its end
    /// the last line's.
    fn number(&self, line: usize) -> usize {
        let index = line
            .saturating_sub(1)
            .min(self.numbers.len().saturating_sub(1));
        self.numbers.get(index).copied().unwrap_or(1)
    }
}

/// An admonition lifted out of a text.
pub(crate) struct Lifted {
    /// Its title line.
    title: String,
    /// The line number of its title line in the page.
    pub(crate) number: usize,
    /// Its body.
    pub(crate) body: Text,
}

/// An admonition of a document.
struct Admonition {
    /// Its title line.
    title: String,
    /// The line number of its title line in the page.
    number: usize,
    /// Its body, `None` past `MAX_NESTING`.
    body: Option<Document>,
}

/// What tells two documents apart.
enum Mismatch<'a> {
    /// A node.
    Node {
        /// The document, before formatting.
        before: &'a Document,
        /// The one after.
        after: &'a Document,
        /// The renderer that reads the node.
        renderer: Renderer,
        /// Its index among the nodes of both.
        index: usize,
    },
    /// The title of this admonition, before formatting.
    Title(&'a Admonition),
    /// This admonition, past `MAX_NESTING`: it is not compared.
    Nesting(&'a Admonition),
}

impl From<Mismatch<'_>> for Refusal {
    fn from(mismatch: Mismatch) -> Self {
        match mismatch {
            Mismatch::Node {
                before,
                after,
                renderer,
                index,
            } => Self::Render(before.difference(after, renderer, index)),
            Mismatch::Title(admonition) => Self::Render(Difference {
                renderer: None,
                line: admonition.number,
                node: format!("admonition title `{}`", excerpt(admonition.title.trim())),
            }),
            Mismatch::Nesting(admonition) => Self::Nesting {
                line: admonition.number,
            },
        }
    }
}

/// A text without its admonitions, and each of them.
struct Document {
    /// The text, a line standing for each admonition.
    outer: Text,
    /// The nodes each renderer reads in it, in the order of `Renderer::ALL`, once it has.
    nodes: [OnceCell<Vec<Node>>; Renderer::ALL.len()],
    /// Its admonitions, in order.
    admonitions: Vec<Admonition>,
}

impl Document {
    /// Return the document of `text`, `depth` admonitions holding it, the containers `containers`
    /// reads lifted out.
    fn of(text: &Text, containers: Containers, depth: usize) -> Self {
        let (outer, lifted) = lift(text, containers);
        let admonitions = lifted.into_iter().map(|lifted| Admonition {
            title: lifted.title,
            number: lifted.number,
            body: (depth < MAX_NESTING).then(|| Self::of(&lifted.body, containers, depth + 1)),
        });
        Self {
            admonitions: admonitions.collect(),
            outer,
            nodes: Default::default(),
        }
    }

    /// Return the nodes `renderer` reads in the text, its admonitions aside.
    fn nodes(&self, renderer: Renderer) -> &[Node] {
        self.nodes[renderer as usize].get_or_init(|| nodes(&self.outer, renderer, None).0)
    }

    /// Return what tells the document from `after`, `depth` admonitions holding both, `None` when
    /// they render alike: their texts under each renderer, then each pair of admonitions, title and
    /// body.
    fn mismatch<'a>(&'a self, after: &'a Self, depth: usize) -> Option<Mismatch<'a>> {
        for renderer in Renderer::ALL {
            let index = first_difference(self.nodes(renderer), after.nodes(renderer));
            if let Some(index) = index {
                return Some(Mismatch::Node {
                    before: self,
                    after,
                    renderer,
                    index,
                });
            }
        }
        if depth == MAX_NESTING
            && let Some(admonition) = self.admonitions.first()
        {
            return Some(Mismatch::Nesting(admonition));
        }
        let mut pairs = self.admonitions.iter().zip(&after.admonitions);
        pairs.find_map(|(admonition, other)| {
            if admonition.title.trim() != other.title.trim() {
                return Some(Mismatch::Title(admonition));
            }
            let (body, other) = (admonition.body.as_ref()?, other.body.as_ref()?);
            body.mismatch(other, depth + 1)
        })
    }

    /// Return the line in the page of the node of `index` `renderer` reads, past them all the last
    /// one's.
    fn line_of(&self, renderer: Renderer, index: usize) -> usize {
        let nodes = self.nodes(renderer);
        let node = nodes.get(index).or(nodes.last());
        self.outer.number(node.map_or(1, |node| node.line))
    }

    /// Return the difference `renderer` reads at the node of `index` in the document and in
    /// `after`, each read again for the text of that node.
    fn difference(&self, after: &Self, renderer: Renderer, index: usize) -> Difference {
        let describe = |document: &Self| {
            nodes(&document.outer, renderer, Some(index))
                .1
                .map_or("nothing".to_owned(), |text| excerpt(&text))
        };
        Difference {
            renderer: Some(renderer),
            line: self.line_of(renderer, index),
            node: format!("`{}` becomes `{}`", describe(self), describe(after)),
        }
    }

    /// Return the nodes `renderer` reads in the document, its admonitions' included, each with the
    /// index of its block, by block: the first lines of the blocks of the page are at `starts`.
    fn nodes_by_block(&self, renderer: Renderer, starts: &[usize]) -> Vec<(usize, Node)> {
        let block = |number: usize| {
            starts
                .partition_point(|&start| start < number)
                .saturating_sub(1)
        };
        let mut found = Vec::new();
        let mut documents = vec![self];
        while let Some(document) = documents.pop() {
            let nodes = document.nodes(renderer).iter();
            found.extend(nodes.map(|&node| (block(document.outer.number(node.line)), node)));
            let bodies = document.admonitions.iter().rev();
            documents.extend(bodies.filter_map(|admonition| admonition.body.as_ref()));
        }
        found.sort_by_key(|&(block, _)| block);
        found
    }
}

/// Return `text` with each admonition `containers` reads replaced by a line standing for it, and
/// the admonitions, as Python-Markdown's `admonition`, `pymdownx.details` and `pymdownx.tabbed`
/// read one at any depth: a title line behind its container's spaces and `>`, then the lines
/// indented four spaces past them, blank lines between them included.
pub(crate) fn lift(text: &Text, containers: Containers) -> (Text, Vec<Lifted>) {
    let mut outer = Text {
        lines: Vec::new(),
        numbers: Vec::new(),
    };
    let mut lifted = Vec::new();
    let lines = &text.lines;
    let mut index = 0;
    while index < lines.len() {
        let line = &lines[index];
        let prefix = CONTAINER.find(line).map_or("", |found| found.as_str());
        let header = &line[prefix.len()..];
        if !ADMONITION.is_match(header) || !containers.reads(header) {
            outer.lines.push(line.clone());
            outer.numbers.push(text.numbers[index]);
            index += 1;
            continue;
        }
        let indented = format!("{prefix}    ");
        let is_blank = |line: &str| line.trim_end() == prefix.trim_end() || line.trim().is_empty();
        let mut end = index + 1;
        while end < lines.len() && (lines[end].starts_with(&indented) || is_blank(&lines[end])) {
            end += 1;
        }
        while end > index + 1 && is_blank(&lines[end - 1]) {
            end -= 1;
        }
        if end == index + 1 {
            outer.lines.push(line.clone());
            outer.numbers.push(text.numbers[index]);
            index += 1;
            continue;
        }
        let body = Text {
            lines: lines[index + 1..end]
                .iter()
                .map(|line| line.get(indented.len()..).unwrap_or("").to_owned())
                .collect(),
            numbers: text.numbers[index + 1..end].to_vec(),
        };
        outer
            .lines
            .push(format!("{prefix}markmot-admonition-{}", lifted.len()));
        outer.numbers.push(text.numbers[index]);
        lifted.push(Lifted {
            title: header.to_owned(),
            number: text.numbers[index],
            body,
        });
        index = end;
    }
    (outer, lifted)
}

/// Return the index of the first node `before` and `after` differ at.
fn first_difference(before: &[Node], after: &[Node]) -> Option<usize> {
    before
        .iter()
        .zip(after)
        .position(|(left, right)| !left.reads_as(*right))
        .or_else(|| (before.len() != after.len()).then(|| before.len().min(after.len())))
}

/// Return `text` on one line, cut to `EXCERPT` characters.
fn excerpt(text: &str) -> String {
    let text = text.replace('\n', " ");
    if text.chars().count() <= EXCERPT {
        return text;
    }
    text.chars().take(EXCERPT).collect::<String>() + "…"
}

/// One node of a normalized document.
#[derive(Clone, Copy, Debug)]
struct Node {
    /// Its line in the text parsed.
    line: usize,
    /// The hash of what it reads as: the nodes of a page take a few bytes each, whatever they hold.
    text: u64,
    /// For a list whose items each hold one paragraph, whether it is tight, which `text` leaves
    /// out.
    tight: Option<bool>,
}

impl Node {
    /// Return whether the node, before formatting, reads as `after`: the same text, and a list of
    /// single paragraphs tight before still tight after.
    fn reads_as(self, after: Self) -> bool {
        self.text == after.text && !(self.tight == Some(true) && after.tight == Some(false))
    }
}

/// The nodes read so far in a text.
struct Nodes {
    /// The nodes.
    list: Vec<Node>,
    /// The index of the one whose text is kept.
    wanted: Option<usize>,
    /// The text of that one, once read.
    text: Option<String>,
}

impl Nodes {
    /// Add the node reading as `text` at `line`, a list of single paragraphs when `tight` says how
    /// it is spaced.
    fn push(&mut self, line: usize, text: String, tight: Option<bool>) {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        if self.wanted == Some(self.list.len()) {
            self.text = Some(text);
        }
        self.list.push(Node {
            line,
            text: hasher.finish(),
            tight,
        });
    }
}

/// Return the nodes `renderer` reads in `text`, in document order, normalized, and the text of the
/// one at `wanted`. CommonMark reads no table: a line of text that holds a `|` then compares as
/// table rows do.
fn nodes(text: &Text, renderer: Renderer, wanted: Option<usize>) -> (Vec<Node>, Option<String>) {
    let tables = renderer != Renderer::CommonMark;
    let arena = Arena::new();
    let mut source = text.lines.join("\n");
    source.push('\n');
    let root = parse_document(&arena, &source, &renderer.options());
    let mut nodes = Nodes {
        list: Vec::new(),
        wanted,
        text: None,
    };
    // The blocks still to visit, last first, and for a block whose children are visited, its line
    // and the node count before them, which an "end of block" node closes.
    let mut stack: Vec<Visit> = root.reverse_children().map(Visit::Enter).collect();
    let mut place = Place::default();
    while let Some(visit) = stack.pop() {
        match visit {
            Visit::Enter(node) => {
                if let Some(line) = block(node, tables, &mut place, &mut nodes) {
                    stack.push(Visit::Close {
                        line,
                        start: nodes.list.len(),
                        elements: place.depth(),
                    });
                    stack.extend(node.reverse_children().map(Visit::Enter));
                }
            }
            Visit::Close {
                line,
                start,
                elements,
            } => {
                place.leave(elements);
                if nodes.list.len() > start {
                    nodes.push(line, "end of block".to_owned(), None);
                }
            }
        }
    }
    (nodes.list, nodes.text)
}

/// A step of the walk over a document's blocks, which a page nested deep cannot overflow.
enum Visit<'a> {
    /// A block to read, its children pushed after it.
    Enter(&'a AstNode<'a>),
    /// The end of a block whose children were read.
    Close {
        /// Its line.
        line: usize,
        /// The node count before them.
        start: usize,
        /// The count of HTML elements open before them.
        elements: usize,
    },
}

/// Push the normalized node of a block, the raw HTML above it read up to `place`, and return its
/// line when the blocks it holds are read.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "comrak's `NodeValue`, read for the few nodes the check compares"
)]
fn block<'a>(
    node: &'a AstNode<'a>,
    tables: bool,
    place: &mut Place,
    nodes: &mut Nodes,
) -> Option<usize> {
    let data = node.data();
    let line = data.sourcepos.start.line;
    let mut tight = None;
    let text = match &data.value {
        NodeValue::FrontMatter(text) => format!("front matter {}", text.trim_end()),
        NodeValue::BlockQuote | NodeValue::MultilineBlockQuote(_) => "quote".to_owned(),
        NodeValue::List(list) => {
            let kind = match list.list_type {
                ListType::Bullet => "bullet list".to_owned(),
                ListType::Ordered => format!("ordered list from {}", list.start),
            };
            if single_paragraphs(node) {
                tight = Some(list.tight);
                format!("{kind} of single paragraphs")
            } else {
                format!("{kind}, tight {}", list.tight)
            }
        }
        NodeValue::Item(_) => "item".to_owned(),
        NodeValue::TaskItem(task) => format!("task item, checked {}", task.symbol.is_some()),
        NodeValue::DescriptionList => "description list".to_owned(),
        NodeValue::DescriptionItem(_) => "description item".to_owned(),
        NodeValue::DescriptionTerm => "description term".to_owned(),
        NodeValue::DescriptionDetails => "description details".to_owned(),
        NodeValue::CodeBlock(code) => format!("code `{}` {:?}", code.info, code.literal),
        NodeValue::HtmlBlock(html) => format!("html {}", html_text(&html.literal, place)),
        NodeValue::Paragraph => format!("paragraph {}", inline(node, tables, place)),
        NodeValue::Heading(heading) => {
            format!("heading {} {}", heading.level, inline(node, tables, place))
        }
        NodeValue::ThematicBreak(_) => "thematic break".to_owned(),
        NodeValue::FootnoteDefinition(footnote) => format!("footnote [^{}]", footnote.name),
        NodeValue::Table(table) => format!("table {:?}", table.alignments),
        NodeValue::TableRow(row) => format!("row, header {}", row.header),
        NodeValue::TableCell => format!("cell {}", inline(node, tables, place)),
        NodeValue::Alert(alert) => format!("alert {:?} {:?}", alert.alert_type, alert.title),
        NodeValue::MathBlock(math) => format!("math block {:?}", math.literal),
        other => format!("{other:?}"),
    };
    let leaf = matches!(
        data.value,
        NodeValue::Paragraph | NodeValue::Heading(_) | NodeValue::TableCell
    );
    drop(data);
    nodes.push(line, text, tight);
    (!leaf).then_some(line)
}

/// Return whether each item of `list` holds one paragraph and nothing else, which a blank line
/// between them renders as a paragraph and no blank line as text.
fn single_paragraphs<'a>(list: &'a AstNode<'a>) -> bool {
    list.children().all(|item| {
        let mut blocks = item.children();
        blocks
            .next()
            .is_some_and(|block| matches!(block.data().value, NodeValue::Paragraph))
            && blocks.next().is_none()
    })
}

/// Return the inline content of a block as one line: text with its spaces collapsed, a soft break
/// read as a space, each other inline node marked with what it holds that renders. Without
/// `tables`, each line holding a `|` compares as a table row: its pipes read as spaces, a
/// separator row's runs of dashes as one. The raw HTML above it is read up to `place`: text in an
/// element that keeps its spaces shows each of them.
fn inline<'a>(node: &'a AstNode<'a>, tables: bool, place: &mut Place) -> String {
    let mut text = String::new();
    // The nodes still to read, last first, `None` closing the mark of the one whose children were
    // read: a line nested deep cannot overflow the walk.
    let mut stack: Vec<Option<&AstNode>> = node.reverse_children().map(Some).collect();
    while let Some(step) = stack.pop() {
        match step {
            Some(node) if push_inline(node, place, &mut text) => {
                stack.push(None);
                stack.extend(node.reverse_children().map(Some));
            }
            Some(_) => {}
            None => text.push('⟩'),
        }
    }
    if !tables {
        text = text
            .split(LINE)
            .map(|line| {
                if line.contains('|') {
                    separator_columns(&line.replace('|', " "))
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    let text = text.replace(LINE, " ");
    let mut collapsed = String::new();
    push_spaces_collapsed(&mut collapsed, &text);
    collapsed.trim_matches(' ').to_owned()
}

/// What a soft break stands as until `inline` has read each line.
const LINE: char = '\u{E010}';
/// What a line break that shows stands as: in an element that keeps its spaces, or after a comment
/// in math.
const KEPT_LINE: char = '⏎';

/// Push the normalized text of the inline `node` onto `text`, each node but text and a soft break
/// marked between `⟨` and `⟩`, and read its raw HTML on from `place`. Return whether its children
/// come next, its mark left open.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "comrak's `NodeValue`, read for the few nodes the check compares"
)]
fn push_inline<'a>(node: &'a AstNode<'a>, place: &mut Place, text: &mut String) -> bool {
    match &node.data().value {
        NodeValue::Text(written) if place.keeps_spaces() => text.push_str(&literal(written)),
        NodeValue::SoftBreak if place.keeps_spaces() => text.push(KEPT_LINE),
        NodeValue::Text(written) => text.push_str(written),
        NodeValue::SoftBreak => text.push(LINE),
        NodeValue::LineBreak => text.push_str("⟨br⟩"),
        NodeValue::Code(code) => {
            let _ = write!(text, "⟨code {}⟩", literal(&code.literal));
        }
        NodeValue::HtmlInline(html) => {
            let _ = write!(text, "⟨html {}⟩", literal(&tag_text(html)));
            place.read(html);
            place.end_markup();
        }
        NodeValue::Math(math) => {
            let mut collapsed = String::new();
            for line in math.literal.split_inclusive('\n') {
                push_spaces_collapsed(&mut collapsed, line);
                if line.ends_with('\n') && holds_comment(line) {
                    collapsed.push(KEPT_LINE);
                }
            }
            let _ = write!(text, "⟨math {} {}⟩", math.display_math, literal(&collapsed));
        }
        NodeValue::FootnoteReference(footnote) => {
            let _ = write!(text, "⟨footnote {}⟩", footnote.name);
        }
        NodeValue::Link(link) => {
            let (url, title) = (literal(&link.url), literal(&link.title));
            let _ = write!(text, "⟨link {url} {title} ");
            return true;
        }
        NodeValue::Image(link) => {
            let (url, title) = (literal(&link.url), literal(&link.title));
            let _ = write!(text, "⟨image {url} {title} ");
            return true;
        }
        other => {
            let name = format!("{other:?}");
            let name = name.split(['(', ' ', '{']).next().unwrap_or("");
            let _ = write!(text, "⟨{name} ");
            return true;
        }
    }
    false
}

/// Return `line`, its pipes read as spaces, with each run of dashes as one when it is a table's
/// separator row: the padding the formatter gives a table, read where no table extension reads one.
fn separator_columns(line: &str) -> String {
    if !line.contains('-')
        || !line
            .chars()
            .all(|character| matches!(character, ':' | '-' | ' '))
    {
        return line.to_owned();
    }
    let mut columns = String::new();
    for character in line.chars() {
        if !(character == '-' && columns.ends_with('-')) {
            columns.push(character);
        }
    }
    columns
}

/// Return a literal an inline node holds, quoted, each of its spaces shown as `␣`: the spaces
/// `inline` collapses leave it as written.
fn literal(text: &str) -> String {
    format!("{text:?}").replace(' ', "␣")
}

/// Push `literal` onto `text`, each run of ASCII whitespace as one space.
fn push_spaces_collapsed(text: &mut String, literal: &str) {
    for character in literal.chars() {
        if character.is_ascii_whitespace() {
            if !text.ends_with(' ') {
                text.push(' ');
            }
        } else {
            text.push(character);
        }
    }
}

/// Return an inline HTML tag or comment as a browser reads its spaces: each run one space, but in
/// the quoted value of an attribute.
fn tag_text(html: &str) -> String {
    let comment = html.starts_with("<!--");
    let mut text = String::new();
    let mut quote = None;
    for character in html.chars() {
        let space = character.is_ascii_whitespace() && quote.is_none();
        if !(space && text.ends_with(' ')) {
            text.push(if space { ' ' } else { character });
        }
        if quote == Some(character) {
            quote = None;
        } else if quote.is_none() && !comment && matches!(character, '"' | '\'') {
            quote = Some(character);
        }
    }
    text
}

/// Return a raw HTML block's text as a browser reads its spaces on from `place`: each run
/// collapsed, but in the quoted value of an attribute and in an element that keeps them.
fn html_text(literal: &str, place: &mut Place) -> String {
    let mut text = String::new();
    place.pieces(literal, |piece, shown| {
        if shown {
            text.push_str(piece);
        } else {
            push_spaces_collapsed(&mut text, piece);
        }
    });
    place.end_markup();
    text.trim_matches(' ').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(before: &str, after: &str) -> bool {
        compare(before, after, Some(&Dialect::default()), Containers::ALL).is_ok()
    }

    /// Return where `before` and `after` first read differently.
    fn difference(before: &str, after: &str) -> Difference {
        match compare(before, after, None, Containers::ALL) {
            Err(Refusal::Render(difference)) => difference,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_line_break_in_a_tag_reads_as_a_space_but_in_a_value() {
        assert!(same("a <b\nid=\"c\"> d</b>\n", "a <b id=\"c\"> d</b>\n"));
        assert!(same("a <!-- b\nc --> d\n", "a <!-- b c --> d\n"));
        assert!(!same("a <b id=\"c\nd\"></b>\n", "a <b id=\"c d\"></b>\n"));
    }

    #[test]
    fn a_soft_break_reads_as_a_space() {
        assert!(same("a b\nc d\n", "a\nb c d\n"));
    }

    #[test]
    fn a_run_of_spaces_reads_as_one() {
        assert!(same("a  b   c\n", "a b c\n"));
    }

    #[test]
    fn the_marker_character_and_the_later_numbers_are_free() {
        assert!(same("- a\n- b\n", "* a\n* b\n"));
        assert!(same("1. a\n1. b\n", "1. a\n2. b\n"));
    }

    #[test]
    fn the_first_number_of_a_list_is_kept() {
        assert!(!same("1. a\n2. b\n", "3. a\n4. b\n"));
    }

    #[test]
    fn a_table_cell_padding_is_free() {
        assert!(same(
            "| a | b |\n|---|---|\n| long | c |\n",
            "| a    | b |\n|------|---|\n| long | c |\n"
        ));
    }

    #[test]
    fn a_dropped_word_is_caught() {
        let difference = difference("a b c\n", "a c\n");
        assert_eq!(difference.renderer, Some(Renderer::CommonMark));
        assert_eq!(difference.line, 1);
    }

    #[test]
    fn a_split_code_span_is_caught() {
        assert!(!same("a `b c` d\n", "a `b` `c` d\n"));
    }

    #[test]
    fn a_code_span_across_lines_joined_is_the_same() {
        assert!(same("a `b\nc` d\n", "a `b c` d\n"));
    }

    #[test]
    fn an_item_leaving_its_list_is_caught() {
        assert!(!same("* a\n* b\n\nc\n", "* a\n\nb\n\nc\n"));
        assert!(!same("* a\n\n    b\n", "* a\n\nb\n"));
    }

    #[test]
    fn a_fence_content_touched_is_caught() {
        assert!(!same("```\na  b\n```\n", "```\na b\n```\n"));
        assert!(!same("```\na\n```\n", "```text\na\n```\n"));
    }

    #[test]
    fn a_paragraph_joined_to_a_list_is_caught() {
        assert!(!same("a\n* b\n", "a * b\n"));
        assert!(!same("text\n\n* b\n", "text * b\n"));
    }

    #[test]
    fn a_loose_list_of_single_paragraphs_may_turn_tight() {
        assert!(same("* a\n\n* b\n", "* a\n* b\n"));
        assert!(same("1. a\n\n2. b\n", "1. a\n2. b\n"));
        assert!(same("* a\n    * b\n\n    * c\n", "* a\n    * b\n    * c\n"));
    }

    #[test]
    fn a_tight_list_of_single_paragraphs_made_loose_is_caught() {
        assert!(!same("* a\n* b\n", "* a\n\n* b\n"));
    }

    #[test]
    fn a_loose_list_with_an_item_of_two_blocks_made_tight_is_caught() {
        assert!(!same("* a\n\n* b\n    * c\n", "* a\n* b\n    * c\n"));
        assert!(!same(
            "* a\n\n* b\n  ```\n  c\n  ```\n",
            "* a\n* b\n  ```\n  c\n  ```\n"
        ));
    }

    #[test]
    fn a_list_of_single_paragraphs_keeps_its_items() {
        assert!(!same("* a\n\n* b\n", "* a\nb\n"));
        assert!(!same("* a\n\n* b\n", "* a\n* b\n* c\n"));
    }

    #[test]
    fn a_link_destination_is_kept() {
        assert!(!same(
            "[a](https://example.org/a)\n",
            "[a](https://example.org/b)\n"
        ));
    }

    #[test]
    fn a_word_opening_a_block_on_a_new_line_is_caught() {
        assert!(!same("a b - c\n", "a b\n- c\n"));
        assert!(!same("a b # c\n", "a b\n# c\n"));
        assert!(!same("a b === c\n", "a b\n===\n"));
    }

    #[test]
    fn an_admonition_body_is_compared_as_a_document() {
        let before = "!!! note \"Title\"\n\n    a b\n    c\n";
        assert!(same(before, "!!! note \"Title\"\n\n    a b c\n"));
        assert!(!same(before, "!!! note \"Title\"\n\n    a c\n"));
        assert!(!same(before, "!!! note \"Other\"\n\n    a b c\n"));
    }

    #[test]
    fn a_nested_admonition_is_lifted_in_turn() {
        let before = "??? tip\n\n    !!! note\n\n        a\n        b\n";
        assert!(same(before, "??? tip\n\n    !!! note\n\n        a b\n"));
        assert!(!same(
            before,
            "??? tip\n\n    !!! note\n\n        a\n\n        b\n"
        ));
    }

    #[test]
    fn a_content_tab_is_lifted_and_compared_as_an_admonition() {
        let before = "=== \"A\"\n    a\n    b\n=== \"B\"\n    c\n";
        assert!(same(before, "=== \"A\"\n    a b\n=== \"B\"\n    c\n"));
        assert!(!same(before, "=== \"A\" a b === \"B\" c\n"));
        assert!(!same(before, "=== \"A\"\n    a b\n=== \"C\"\n    c\n"));
    }

    #[test]
    fn a_jinja_tag_compares_as_its_exact_text() {
        assert!(same("a {{ x }}\nb\n", "a {{ x }} b\n"));
        assert!(!same("a {{ x  }} b\n", "a {{ x }} b\n"));
    }

    #[test]
    fn a_tag_that_differs_is_found_past_the_same_one_above_it() {
        let page =
            |tag: &str| format!("---\nb: '{{{{ y }}}}'\n---\n\n{{{{ x }}}}\n\n{{{{ {tag} }}}}\n");
        let (before, after) = (page("x"), page("y"));
        let result = compare(&before, &after, Some(&Dialect::default()), Containers::ALL);
        let Err(Refusal::Render(difference)) = result else {
            panic!("{result:?}");
        };
        assert_eq!(difference.line, 7);
    }

    #[test]
    fn an_html_block_compares_its_spaces_collapsed_but_in_pre() {
        assert!(same("<div>\na b\nc\n</div>\n", "<div>\na b c\n</div>\n"));
        assert!(!same("<pre>\na\nb\n</pre>\n", "<pre>\na b\n</pre>\n"));
    }

    #[test]
    fn a_quoted_value_of_an_html_block_compares_as_written() {
        let before = "<div\n  title=\"a\nb\">\nc\n</div>\n";
        assert!(same(before, "<div title=\"a\nb\">\nc\n</div>\n"));
        assert!(!same(before, "<div\n  title=\"a b\">\nc\n</div>\n"));
    }

    #[test]
    fn text_compares_as_written_while_an_element_keeping_its_spaces_is_open() {
        assert!(!same("Out: <pre>a  b</pre>\n", "Out: <pre>a b</pre>\n"));
        assert!(!same("Out: <pre>a\nb</pre>\n", "Out: <pre>a b</pre>\n"));
        assert!(!same(
            "Out: <PRE>a\n\nb  c\n\nd</PRE>\n",
            "Out: <PRE>a\n\nb c\n\nd</PRE>\n"
        ));
        assert!(!same(
            "* <div><pre>\n\n    a  b\n",
            "* <div><pre>\n\n    a b\n"
        ));
        assert!(same("<pre>a</pre> b  c\nd\n", "<pre>a</pre> b c\nd\n"));
        assert!(same(
            "Out: <pre>a</pre> b  c\nd\n",
            "Out: <pre>a</pre> b c d\n"
        ));
        assert!(same("Out: `<pre>` a  b\n", "Out: `<pre>` a b\n"));
        assert!(same("> a <pre>\n\nb  c\n", "> a <pre>\n\nb c\n"));
    }

    #[test]
    fn a_comment_in_math_keeps_its_line_break() {
        assert!(!same("a $$x % b\ny$$ c\n", "a $$x % b y$$ c\n"));
        assert!(same("a $$x \\% b\ny$$ c\n", "a $$x \\% b y$$ c\n"));
    }

    #[test]
    fn inline_math_keeps_its_content_and_a_hard_break_stays() {
        assert!(!same("a $x + y$ b\n", "a $x + z$ b\n"));
        assert!(!same("a  \nb\n", "a b\n"));
    }

    #[test]
    fn an_alert_marker_joined_to_its_text_is_caught() {
        assert!(!same("> [!NOTE]\n> a\n", "> [!NOTE] a\n"));
    }

    #[test]
    fn the_difference_names_the_renderer_and_the_line() {
        let difference = difference("a\n\n* [ ] b\n", "a\n\n* [  ] b\n");
        assert_eq!(difference.renderer, Some(Renderer::GitHub));
        assert_eq!(difference.line, 3);
    }
}
