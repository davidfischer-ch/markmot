//! The items of a list: one bullet at every level, four spaces a level, a block nested in an item
//! four spaces past its marker, and no blank line between the items of a list whose items each hold
//! one paragraph. Elsewhere a blank line stays where the page has one, and none is added.
//!
//! A list the nesting or the tightening would make read otherwise to CommonMark, GitHub or GitLab
//! is checked alone (`verify`) and keeps its own indentation, its blank lines, or both; its nested
//! blocks then stay where they are, but for those `place` fills at the column Python-Markdown nests
//! them at. Where the bullet set would join two lists, the list keeps its own markers.

use std::cell::LazyCell;
use std::collections::HashMap;
use std::iter;
use std::sync::LazyLock;

use regex::Regex;

use crate::blocks::{
    LIST_ITEM, Options, breaks_after_text, closes_fence, fence_end, format_quote, html_block_tag,
    indentation, interrupts_paragraph, is_blank, is_container_line, is_description, is_lone_tag,
    is_plain_paragraph, is_verbatim_paragraph, leading_spaces, leaves_spaced, opening_fence,
    opens_admonition, opens_list, paragraph,
};
use crate::jinja::is_continued;
use crate::joined::{introduces_list, is_list_to_part};
use crate::outgrows;
use crate::settings::{Bullet, LineWidth};
use crate::verify::Page;

/// A task list checkbox opening an item's text, as `pymdownx.tasklist` reads one, and the spaces
/// after it.
static CHECKBOX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[[ xX]\](?: +|$)").expect("a valid pattern"));

/// How the renderers read what follows an item's marker on its line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    /// Alike, as the item's text.
    Text,
    /// Nothing follows it, the text being on the lines below: Python-Markdown reads the item as a
    /// paragraph.
    Lone,
    /// Text past four spaces, which CommonMark reads as indented code.
    Code,
}

impl Opening {
    /// Return the opening of an item whose `text` follows its marker after `spaces` of them.
    fn of(text: &str, spaces: usize) -> Self {
        if is_blank(text) {
            Self::Lone
        } else if spaces > 4 {
            Self::Code
        } else {
            Self::Text
        }
    }
}

/// One list item.
struct Item<'a> {
    /// Its nesting level, 0 for a top-level item.
    depth: usize,
    /// The spaces before its marker in the source.
    indent: usize,
    /// The column of the item's text, as CommonMark reads it: one to four spaces past the marker.
    content: usize,
    /// The index of the item it nests under, `None` at the top level.
    parent: Option<usize>,
    /// Whether CommonMark still reads blocks into the item: a block indented short of its text, or
    /// of an item it nests under, ends it.
    open: bool,
    /// Whether a line under one of its blocks, short of its text, ends it for CommonMark, where
    /// Python-Markdown reads that line in the item.
    lazy_end: bool,
    /// What follows its marker on its line.
    opening: Opening,
    /// Its marker, as the source writes it.
    marker: String,
    /// The lines of its text.
    text: Vec<&'a str>,
    /// The blocks nested under it, in source order.
    nested: Vec<Nested<'a>>,
    /// The blank lines right above its marker.
    blanks_before: usize,
    /// The index of its first line in the list.
    line: usize,
}

impl Item<'_> {
    /// Return whether the item is an unordered one.
    fn is_bulleted(&self) -> bool {
        matches!(self.marker.as_str(), "*" | "-" | "+")
    }

    /// Return whether the item is an unordered one opened by another marker than `bullet`.
    fn takes_bullet(&self, bullet: Bullet) -> bool {
        self.is_bulleted() && self.marker != bullet.as_str()
    }

    /// Return whether `marker`, opening a line right under the item's text and deeper than the
    /// item, is more of that text, as `lone_marker_is_text` reads it.
    fn takes_marker_as_text(&self, marker: &str) -> bool {
        self.opening == Opening::Lone
            && self
                .text
                .last()
                .is_some_and(|above| lone_marker_is_text(&self.marker, above, marker))
    }

    /// Return whether its text opens on a fence, an admonition or a content tab, after the markers
    /// of the items it opens on.
    fn opens_on_block(&self) -> bool {
        self.text.first().is_some_and(|line| {
            let text = text_of(line);
            opening_fence(text).is_some() || opens_admonition(text)
        })
    }

    /// Return whether a tag alone on its line, short of the item's text, stands under a line of a
    /// paragraph of the item: it is more of that paragraph to CommonMark, and ends the item to
    /// GitHub and to GitLab.
    fn ends_on_a_tag(&self) -> bool {
        let ends = |lines: &[&str]| {
            lines
                .iter()
                .skip(1)
                .any(|line| indentation(line) < self.content && is_lone_tag(line))
        };
        ends(&self.text)
            || self
                .nested
                .iter()
                .any(|block| opening_fence(block.lines[0]).is_none() && ends(&block.lines))
    }

    /// Return whether a line of the item belongs to a container written in `:::` or `///`, or a
    /// block of it leaves an element open that keeps its spaces, or a tag alone ends it for some
    /// renderers, or its text opens on a block with content of its own: the blocks after it are its
    /// content, whichever way they read alone.
    fn runs_over_blocks(&self) -> bool {
        let runs_over = |lines: &[&str]| {
            lines
                .iter()
                .any(|line| is_container_line(line.trim_start()))
                || leaves_spaced(lines).is_some()
        };
        self.opens_on_block()
            || runs_over(&self.text)
            || self.ends_on_a_tag()
            || self
                .nested
                .iter()
                .any(|block| opening_fence(block.lines[0]).is_none() && runs_over(&block.lines))
    }
}

/// Return whether `marker`, opening a line under `above`, a line of the text of an item opened by
/// `own` standing alone on its line, is more of that text: Python-Markdown reads the item as a
/// paragraph, and the marker opens a sub-list only where the author shows one, with the item's own
/// marker or a line above it that `introduces_list`.
fn lone_marker_is_text(own: &str, above: &str, marker: &str) -> bool {
    marker != own && !introduces_list(above)
}

/// Return the text of `line` past the markers of the items it opens, one in the other.
fn text_of(line: &str) -> &str {
    let mut text = line;
    while let Some(marker) = LIST_ITEM.find(text).filter(|marker| !marker.is_empty()) {
        text = &text[marker.end()..];
    }
    text
}

/// Return the marker opening `line` as a list item, or `None`.
fn marker_of(line: &str) -> Option<&str> {
    LIST_ITEM.captures(line).map(|captures| {
        captures
            .get(2)
            .expect("group 2 of `LIST_ITEM`, the marker, takes part in every match")
            .as_str()
    })
}

/// A block nested under the last item read.
struct Nested<'a> {
    /// Its lines, as the source writes them.
    lines: Vec<&'a str>,
    /// The spaces before its first line in the source.
    indent: usize,
    /// The index of the item it belongs to by its indentation: the last item or one it nests under.
    owner: usize,
    /// Whether CommonMark reads it inside its owner.
    inside: bool,
    /// Whether it sits at the column Python-Markdown nests it at, where a paragraph is filled and a
    /// quote formatted.
    placed: bool,
    /// The blank lines right above it.
    blanks_before: usize,
}

impl<'a> Nested<'a> {
    /// Return the block opening on `line` under the last of `items`, and end the items it closes.
    /// It belongs to the innermost of that item and the ones it nests under that is still open and
    /// whose text starts at its column or before, else to the outermost, outside it.
    fn new(items: &mut [Item], line: &'a str) -> Self {
        let indent = leading_spaces(line);
        let (owner, inside) = close(items, indent);
        Self {
            lines: vec![line],
            indent,
            owner,
            inside,
            placed: false,
            blanks_before: 1,
        }
    }
}

/// Return the index of each item from `index` up: that item, the one it nests under, and so on.
fn ancestry(items: &[Item], index: usize) -> impl Iterator<Item = usize> {
    iter::successors(Some(index), |&index| items[index].parent)
}

/// End the items a line at `indent` closes, the last of `items` and the ones it nests under whose
/// text starts past it. Return the innermost of them still open, else the outermost, and whether
/// that one is open.
fn close(items: &mut [Item], indent: usize) -> (usize, bool) {
    let mut owner = items.len() - 1;
    while (!items[owner].open || items[owner].content > indent)
        && let Some(parent) = items[owner].parent
    {
        items[owner].open = false;
        owner = parent;
    }
    let open = items[owner].open && items[owner].content <= indent;
    items[owner].open = open;
    (owner, open)
}

/// Return whether `line`, under the last nested block of the last of `items`, carries on that block
/// as indented code: the block sits four spaces or more past its item's text, and so does the line.
fn in_indented_code(items: &[Item], line: &str) -> bool {
    let Some(block) = items.last().and_then(|item| item.nested.last()) else {
        return false;
    };
    let code_column = items[block.owner].content + 4;
    block.inside
        && block.indent >= code_column
        && opening_fence(block.lines[0]).is_none()
        && leading_spaces(line) >= code_column
}

/// Return the last of `items`, which the caller reads only once an item is open.
fn last_item<'items, 'a>(items: &'items mut [Item<'a>]) -> &'items mut Item<'a> {
    items.last_mut().expect("an item is open")
}

/// Return the last nested block of the last of `items`, which the caller reads only once a block
/// is open under it.
fn last_block<'items, 'a>(items: &'items mut [Item<'a>]) -> &'items mut Nested<'a> {
    last_item(items)
        .nested
        .last_mut()
        .expect("a block is open under the last item")
}

/// End the items a line of the last nested block closes, once that block is read whole; do nothing
/// when the last item holds none. A line indented short of an item's text continues a paragraph;
/// under any other block, code or a fence among them, it ends the item.
fn close_under_block(items: &mut [Item]) {
    let Some(block) = items.last().and_then(|item| item.nested.last()) else {
        return;
    };
    let code = block.inside && block.indent >= items[block.owner].content + 4;
    if is_plain_paragraph(&block.lines) && !code {
        return;
    }
    if let Some(indent) = block.lines[1..]
        .iter()
        .filter(|line| !is_blank(line))
        .map(|line| leading_spaces(line))
        .min()
    {
        let open: Vec<usize> = ancestry(items, items.len() - 1)
            .filter(|&index| items[index].open)
            .collect();
        close(items, indent);
        for index in open {
            items[index].lazy_end |= !items[index].open;
        }
    }
}

/// Set which nested blocks are `placed`: the ones four spaces past their item's marker, where
/// Python-Markdown and CommonMark both read them in the item. Which blocks stay as written is
/// stated in `docs/exceptions.md`, "Lists".
fn place(items: &mut [Item]) {
    let columns: Vec<(usize, usize)> = items
        .iter()
        .map(|item| (item.content, (item.indent / 4 + 1) * 4))
        .collect();
    // The indentation of the shallowest item nested in each.
    let mut shallowest = vec![usize::MAX; items.len()];
    for (index, item) in items.iter().enumerate().rev() {
        if let Some(parent) = item.parent {
            shallowest[parent] = shallowest[parent].min(item.indent).min(shallowest[index]);
        }
    }
    let mut takes_blocks: Vec<bool> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        takes_blocks.push(
            !item.marker.ends_with(')')
                && !item.text.is_empty()
                && !item.lazy_end
                && shallowest[index] >= columns[index].1
                && item.parent.is_none_or(|parent| {
                    takes_blocks[parent] && item.indent >= items[parent].content
                }),
        );
    }
    let mut kept = vec![false; items.len()];
    for block in items.iter().flat_map(|item| &item.nested) {
        let (content, column) = columns[block.owner];
        let short = |line: &&str| !is_blank(line) && leading_spaces(line) < column + 4;
        if block.inside && block.indent >= content + 4 && block.lines.iter().any(short) {
            for index in ancestry(items, block.owner) {
                // The items above one kept are kept already.
                if kept[index] {
                    break;
                }
                kept[index] = true;
            }
        }
    }
    // Whether Python-Markdown still reads blocks into each item: a block left short of the column
    // it nests them at ends it, and a sub-item four spaces in or more of an item ended is no item.
    let mut open = vec![true; items.len()];
    for holder in 0..items.len() {
        let item = &items[holder];
        open[holder] = item.indent < 4 || item.parent.is_none_or(|parent| open[parent]);
        for position in 0..items[holder].nested.len() {
            let block = &items[holder].nested[position];
            let (_, column) = columns[block.owner];
            let placed = block.inside
                && takes_blocks[block.owner]
                && open[block.owner]
                && !kept[block.owner]
                && block.indent == column
                && moves_whole(&block.lines, block.indent);
            for index in ancestry(items, holder) {
                open[index] &= columns[index].1 <= block.indent;
            }
            items[holder].nested[position].placed = placed;
        }
    }
}

/// Return whether a nested block indented by `indent` reads the same once its lines move right
/// together: a paragraph filled again, or a block whose lines all sit at that indentation, the
/// content of a fence aside. A line deeper or shallower could cross the indentation at which
/// CommonMark reads it as part of the block, a setext underline for one. A quote is formatted
/// again, its lazy lines taking their `>` back.
fn moves_whole(lines: &[&str], indent: usize) -> bool {
    let fence_content = opening_fence(lines[0]).map_or(1..1, |marker| {
        let close = lines[1..]
            .iter()
            .position(|line| closes_fence(line, marker));
        1..close.map_or(lines.len(), |offset| offset + 1)
    });
    is_plain_paragraph(lines)
        || lines[0].trim_start().starts_with('>')
        || lines
            .iter()
            .enumerate()
            .all(|(index, line)| fence_content.contains(&index) || leading_spaces(line) == indent)
}

/// Return the index past the list opening at `start`: its items, their continuation lines, and
/// what a blank line leaves inside it (another item, or a line indented by two columns or more).
/// The blank lines it ends on are the content of a fence never closed.
pub(crate) fn end(lines: &[&str], start: usize) -> usize {
    let mut index = opening_fence_end(lines, start).unwrap_or(start + 1);
    while index < lines.len() {
        let line = lines[index];
        if is_blank(line) {
            let Some(offset) = lines[index..].iter().position(|line| !is_blank(line)) else {
                break;
            };
            let next = lines[index + offset];
            if LIST_ITEM.is_match(next) || indentation(next) >= 2 {
                index += offset;
                continue;
            }
            break;
        }
        if let Some(end) = opening_fence_end(lines, index) {
            index = end;
            continue;
        }
        // A fence under an item's line, short of the two spaces a nested block takes, ends the list
        // as a blank line before it would.
        if let Some(marker) = opening_fence(line) {
            if indentation(line) < 2 {
                break;
            }
            index = fence_end(lines, index, marker);
            continue;
        }
        if indentation(line) == 0 && !LIST_ITEM.is_match(line) && interrupts_paragraph(line) {
            break;
        }
        // Python-Markdown reads a raw HTML block or a thematic break before the list around it.
        if leading_spaces(line) < 4 && (html_block_tag(line).is_some() || breaks_after_text(line)) {
            // The blank lines above it separate the two blocks: they are not the list's.
            while is_blank(lines[index - 1]) {
                index -= 1;
            }
            break;
        }
        index += 1;
    }
    index
}

/// Return the index past the fence the item on `lines[start]` opens on, `None` when it opens on
/// none: the fence ends with its closing line, or with the item, above a line short of its text.
fn opening_fence_end(lines: &[&str], start: usize) -> Option<usize> {
    let text = text_of(lines[start]);
    let column = lines[start].len() - text.len();
    if column == 0 {
        return None;
    }
    let marker = opening_fence(text)?;
    for (offset, line) in lines[start + 1..].iter().enumerate() {
        let index = start + 1 + offset;
        if !is_blank(line) && indentation(line) < column {
            let above = lines[..index].iter().rposition(|line| !is_blank(line));
            return above.map(|above| above + 1);
        }
        if closes_fence(line, marker) {
            return Some(index + 1);
        }
    }
    Some(lines.len())
}

/// Return whether a tab sets the column of a block of the list `lines`: after a marker, or before
/// the first line of a block.
fn is_set_by_tabs(lines: &[&str]) -> bool {
    let mut opens_block = true;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if is_blank(line) {
            opens_block = true;
            index += 1;
            continue;
        }
        let text = line.trim_start();
        let after_marker = LIST_ITEM
            .captures(text)
            .is_some_and(|item| item[3].contains('\t') && item[0].len() < text.len());
        let fence = opening_fence(line);
        let indented = line[..line.len() - text.len()].contains('\t');
        if after_marker || indented && (opens_block || fence.is_some()) {
            return true;
        }
        opens_block = fence.is_some();
        index = fence.map_or(index + 1, |marker| fence_end(lines, index, marker));
    }
    false
}

/// Where `format` writes each item and block.
#[derive(PartialEq, Eq)]
struct Layout {
    /// Each item's indentation.
    indents: Vec<usize>,
    /// Each item's nested blocks: the shift right (left when negative), and whether the block is
    /// filled again, a quote formatted, at its column.
    blocks: Vec<Vec<(isize, bool)>>,
}

impl Layout {
    /// Return the layout of a list kept at its own indentation, its blocks where they are. Those
    /// `placed` are filled where the site nests at four spaces.
    fn kept(items: &[Item], nests_at_four: bool) -> Self {
        Self {
            indents: items.iter().map(|item| item.indent).collect(),
            blocks: items
                .iter()
                .map(|item| {
                    let placed = |block: &Nested| (0, block.placed && nests_at_four);
                    item.nested.iter().map(placed).collect()
                })
                .collect(),
        }
    }

    /// Return the layout of a list nested at four spaces a level: each item four spaces past
    /// its parent's marker, each block nested in an item moved as its item moves, and moved on to
    /// four spaces past the item's marker when it sits short of them, where Python-Markdown nests
    /// it. Every line of a block moves alike, a fence's content included.
    /// `None` when an item is one Python-Markdown reads as text (`1)`) or one a line ends for
    /// CommonMark alone, when a block moving on would not move whole (`moves_whole`), or when a
    /// line of indented code would land short of the eight spaces past its item's marker where
    /// Python-Markdown reads code. Indented code moves as written, never filled.
    fn nested(items: &[Item]) -> Option<Self> {
        if items
            .iter()
            .any(|item| item.marker.ends_with(')') || item.lazy_end)
        {
            return None;
        }
        let indents: Vec<usize> = items.iter().map(|item| 4 * item.depth).collect();
        let mut blocks = Vec::with_capacity(items.len());
        for item in items {
            let mut shifts = Vec::with_capacity(item.nested.len());
            for block in &item.nested {
                if !block.inside {
                    shifts.push((0, false));
                    continue;
                }
                let owner = &items[block.owner];
                let moved = indents[block.owner].cast_signed() - owner.indent.cast_signed();
                let short = (owner.indent + 4).saturating_sub(block.indent);
                if short > 0 && !moves_whole(&block.lines, block.indent) {
                    return None;
                }
                let shift = moved + short.cast_signed();
                let shallowest = block
                    .lines
                    .iter()
                    .filter(|line| !is_blank(line))
                    .map(|line| leading_spaces(line))
                    .min()
                    .unwrap_or(0);
                if shallowest.cast_signed() + shift < 0 {
                    return None;
                }
                // Indented code a line of which lands short of eight spaces past its item's marker
                // is code to CommonMark and text to Python-Markdown.
                let code =
                    block.indent >= owner.content + 4 && opening_fence(block.lines[0]).is_none();
                if code
                    && shallowest.cast_signed() + shift < (indents[block.owner] + 8).cast_signed()
                {
                    return None;
                }
                shifts.push((shift, !code));
            }
            blocks.push(shifts);
        }
        Some(Self { indents, blocks })
    }
}

/// Return, for each item, whether the blank lines above it go: it follows a sibling, and each item
/// of its list holds one paragraph alone, no nested block and no sub-item. A list is a run of
/// siblings opened alike, `*`, `1.` or `1)`, as CommonMark reads one.
fn tightened(items: &[Item]) -> Vec<bool> {
    let kind = |item: &Item| {
        item.marker
            .chars()
            .last()
            .filter(|close| matches!(close, '.' | ')'))
            .unwrap_or('*')
    };
    // The list each item opens or continues, and whether it follows a sibling in it.
    let mut lists: Vec<usize> = Vec::with_capacity(items.len());
    let mut follows = vec![false; items.len()];
    // The last item read under each parent.
    let mut last_under: HashMap<Option<usize>, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        let sibling = last_under
            .insert(item.parent, index)
            .filter(|&above| kind(&items[above]) == kind(item));
        follows[index] = sibling.is_some();
        lists.push(sibling.map_or(index, |above| lists[above]));
    }
    let mut single = vec![true; items.len()];
    for (index, item) in items.iter().enumerate() {
        if !item.nested.is_empty() || last_under.contains_key(&Some(index)) {
            single[lists[index]] = false;
        }
    }
    (0..items.len())
        .map(|index| follows[index] && single[lists[index]])
        .collect()
}

/// One way to write a list.
#[derive(Clone, Copy)]
struct Variant<'a> {
    /// Where each item and block goes.
    layout: &'a Layout,
    /// For each item, whether the blank lines above it go.
    drop_blanks: &'a [bool],
    /// The bullet each unordered item takes, `None` to keep the source's.
    bullet: Option<Bullet>,
}

/// The quotes nested in a list, formatted, by item, block and column: each is formatted once for
/// every variant that writes it at one column.
type Quotes = HashMap<(usize, usize, usize), Option<Vec<String>>>;

/// Return the list's lines formatted, read with `options`, prose filled to `width`: nested at four
/// spaces a level and tightened where the list reads the same to CommonMark, GitHub and GitLab
/// (`verify`), each change given up alone where it would not, the list kept at its own indentation
/// then, and at last with its own bullets; and kept as written when none reads the same. A block
/// holding a line inside a Jinja tag spanning lines never moves, the tag's text with it.
pub(crate) fn format(lines: &[&str], width: LineWidth, options: Options) -> Vec<String> {
    let parted = part_lists(lines, options);
    format_parted(parted.as_deref().unwrap_or(lines), width, options)
}

/// Return the lines of a list with a blank line above each list right under a paragraph nested in
/// an item, where Python-Markdown reads more of that paragraph: `None` when there is none, or when
/// the list would read otherwise to CommonMark, GitHub or GitLab, a blank line making it loose.
fn part_lists<'a>(lines: &[&'a str], options: Options) -> Option<Vec<&'a str>> {
    if !options.parts_lists || !options.lists.nest_at_four || is_set_by_tabs(lines) {
        return None;
    }
    let items = parse(lines);
    let under_paragraph = |pair: &[Item]| {
        let [above, item] = pair else {
            return None;
        };
        let block = above.nested.last()?;
        let below = lines[item.line..].iter().map(|line| {
            let outside = !is_blank(line) && leading_spaces(line) < block.indent;
            (!outside).then(|| line.get(block.indent..).unwrap_or_default())
        });
        let below = below.chain(options.touched.then_some(None));
        let parts = item.blanks_before == 0
            && item.indent == block.indent
            && block.placed
            && (block.blanks_before > 0 || above.nested.len() == 1)
            && is_plain_paragraph(&block.lines)
            && !options.opens_callout(block.lines[0])
            && is_list_to_part(&block.lines, below);
        parts.then_some(item.line)
    };
    let places: Vec<usize> = items.windows(2).filter_map(under_paragraph).collect();
    if places.is_empty() {
        return None;
    }
    let mut parted = Vec::with_capacity(lines.len() + places.len());
    let mut start = 0;
    for place in places {
        parted.extend(&lines[start..place]);
        parted.push("");
        start = place;
    }
    parted.extend(&lines[start..]);
    let read = |lines: &[&str]| Page::of(lines.join("\n") + "\n", None, options.containers);
    read(lines).reads_as(&read(&parted)).then_some(parted)
}

/// Return the lines `format` returns, the lists of `lines` parted from the paragraphs above them.
fn format_parted(lines: &[&str], width: LineWidth, options: Options) -> Vec<String> {
    let as_written = || lines.iter().map(|line| (*line).to_owned()).collect();
    if is_set_by_tabs(lines) {
        return as_written();
    }
    let items = parse(lines);
    // A marker right under a block nested in an item, no blank line between, opens a list to
    // CommonMark and reads as text to Python-Markdown: the list is kept as written.
    // So does a marker right under the text of an item whose marker stands alone; and a list
    // holding such an item, which Python-Markdown reads as a paragraph, markers and all. A list
    // holding what `runs_over_blocks` reads, or an item CommonMark alone reads as code, is kept
    // too. With `sane_lists`, a bullet right under a numbered item is text as well.
    let kept_whole = items
        .iter()
        .any(|item| item.opening != Opening::Text || item.runs_over_blocks())
        || items.windows(2).any(|pair| {
            pair[1].blanks_before == 0
                && pair[0].indent == pair[1].indent
                && pair[0].is_bulleted() != pair[1].is_bulleted()
        })
        || items.iter().enumerate().any(|(index, item)| {
            index > 0
                && item.blanks_before == 0
                && (!items[index - 1].nested.is_empty()
                    || (items[index - 1].opening == Opening::Lone
                        && item.depth > items[index - 1].depth))
        });
    if kept_whole {
        return as_written();
    }
    let original = lines.join("\n") + "\n";
    let read = |text: String| Page::of(text, None, options.containers);
    let before = LazyCell::new(|| read(original.clone()));
    let reads_the_same = |output: &[String]| {
        let text = output.join("\n") + "\n";
        text == original || !outgrows(text.len(), original.len()) && before.reads_as(&read(text))
    };
    let nested = Layout::nested(&items).filter(|_| options.lists.nest_at_four);
    let kept = Layout::kept(&items, options.lists.nest_at_four);
    let loose = vec![false; items.len()];
    let tight = if options.lists.part_at_blanks {
        loose.clone()
    } else {
        tightened(&items)
    };
    let set = options.settings.bullet;
    let mut layouts = vec![
        (nested.as_ref(), &tight),
        (Some(&kept), &tight),
        (nested.as_ref(), &loose),
        (Some(&kept), &loose),
    ];
    // Two that are the same are checked once.
    if tight == loose {
        layouts.truncate(2);
    }
    layouts.dedup();
    let own = items.iter().all(|item| !item.takes_bullet(set)) || holds_two_lists(&items);
    let bullets: &[Option<Bullet>] = if own { &[None] } else { &[Some(set), None] };
    let moves_a_tag = |layout: &Layout| {
        items.iter().zip(&layout.blocks).any(|(item, shifts)| {
            item.nested.iter().zip(shifts).any(|(block, &(shift, _))| {
                shift != 0 && block.lines.iter().any(|line| is_continued(line))
            })
        })
    };
    let mut quotes = Quotes::new();
    for &bullet in bullets {
        for &(layout, drop_blanks) in &layouts {
            let Some(layout) = layout.filter(|layout| !moves_a_tag(layout)) else {
                continue;
            };
            let variant = Variant {
                layout,
                drop_blanks,
                bullet,
            };
            let output = write(&items, variant, width, options, &mut quotes);
            if reads_the_same(&output) {
                return output;
            }
        }
    }
    as_written()
}

/// Return whether two of `items` on lines that touch, or with blank lines alone between them, open
/// on two bullets at one indentation: they are two lists to CommonMark, which one bullet would
/// join.
fn holds_two_lists(items: &[Item]) -> bool {
    items.windows(2).any(|pair| {
        let [above, item] = pair else {
            return false;
        };
        above.is_bulleted()
            && item.is_bulleted()
            && above.marker != item.marker
            && (above.parent, above.indent) == (item.parent, item.indent)
            && above.nested.is_empty()
            && !above.text.is_empty()
            && !item.text.is_empty()
    })
}

/// Return the lines of `items` written as `variant`, their prose filled to `width`, the quotes they
/// hold taken from `quotes`, or added to it.
fn write(
    items: &[Item],
    variant: Variant,
    width: LineWidth,
    options: Options,
    quotes: &mut Quotes,
) -> Vec<String> {
    let Variant {
        layout,
        drop_blanks,
        bullet,
    } = variant;
    let mut output = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 && item.blanks_before > 0 && !drop_blanks[index] {
            output.push(String::new());
        }
        let indent = layout.indents[index];
        let marker = match bullet {
            Some(bullet) if item.takes_bullet(bullet) => bullet.as_str(),
            _ => &item.marker,
        };
        let first = format!("{}{marker} ", " ".repeat(indent));
        let rest = " ".repeat(indent + marker.len() + 1);
        if item.text.is_empty() {
            output.push(first.trim_end().to_owned());
        } else if item.opening == Opening::Lone && is_verbatim_paragraph(&item.text) {
            output.push(first.trim_end().to_owned());
            output.extend(item.text.iter().map(|line| (*line).to_owned()));
        } else if is_verbatim_paragraph(&item.text) {
            output.push(format!("{first}{}", item.text[0]));
            output.extend(item.text[1..].iter().map(|line| (*line).to_owned()));
        } else {
            let (text, first) = take_checkbox(&item.text, first);
            output.extend(paragraph(&text, &first, &rest, width));
        }
        for (position, block) in item.nested.iter().enumerate() {
            let (shift, placed) = layout.blocks[index][position];
            if block.blanks_before > 0 {
                output.push(String::new());
            }
            let column = " ".repeat(block.indent.saturating_add_signed(shift));
            // The lines above a description are its terms, one a line.
            let terms = block.lines.len() > 1
                && item
                    .nested
                    .get(position + 1)
                    .is_some_and(|next| is_description(next.lines[0].trim_start()));
            if placed && !terms && is_plain_paragraph(&block.lines) {
                output.extend(paragraph(&block.lines, &column, &column, width));
                continue;
            }
            if placed && block.lines[0].trim_start().starts_with('>') {
                let blanks = item.nested.get(position + 1).map(|next| next.blanks_before);
                let blanks = blanks.or(items.get(index + 1).map(|next| next.blanks_before));
                let options = options.touched(blanks.map_or(options.touched, |blanks| blanks == 0));
                let quote = quotes
                    .entry((index, position, column.len()))
                    .or_insert_with(|| {
                        let content: Vec<&str> = block
                            .lines
                            .iter()
                            .map(|line| &line[leading_spaces(line).min(block.indent)..])
                            .collect();
                        format_quote(&content, width.behind(column.len()), options)
                    });
                if let Some(quote) = quote {
                    output.extend(quote.iter().map(|line| format!("{column}{line}")));
                    continue;
                }
            }
            output.extend(block.lines.iter().map(|line| {
                if line.is_empty() {
                    String::new()
                } else if shift >= 0 {
                    format!("{}{line}", " ".repeat(shift.unsigned_abs()))
                } else {
                    // A line of spaces may be shorter than the shift.
                    line[leading_spaces(line).min(shift.unsigned_abs())..].to_owned()
                }
            }));
        }
    }
    output
}

/// Return an item's text and `first`, the prefix of its first line, a task list checkbox opening
/// the text moved onto `first`: `pymdownx.tasklist` reads a checkbox only with a word after it on
/// its line, so the marker, the checkbox and the first word are one, however long.
fn take_checkbox<'a>(text: &[&'a str], first: String) -> (Vec<&'a str>, String) {
    let opening = text[0].trim_start();
    let Some(checkbox) = CHECKBOX.find(opening) else {
        return (text.to_vec(), first);
    };
    let after = &opening[checkbox.end()..];
    let mut lines: Vec<&str> = text[1..].to_vec();
    if !is_blank(after) {
        lines.insert(0, after);
    }
    if lines.is_empty() {
        return (text.to_vec(), first);
    }
    (lines, format!("{first}{} ", checkbox.as_str().trim_end()))
}

/// Return the items of the list `lines`, in source order, each with its text and nested blocks.
fn parse<'a>(lines: &[&'a str]) -> Vec<Item<'a>> {
    let mut items: Vec<Item<'a>> = Vec::new();
    // The source indentation and depth of each open level.
    let mut levels: Vec<(usize, usize)> = Vec::new();
    // The last item read at each open depth.
    let mut path: Vec<usize> = Vec::new();
    // Whether a blank line came since the last line read, and whether the line above the one read
    // is blank, a fence's end aside.
    let (mut after_blank, mut blank) = (false, false);
    // Whether the lines now read belong to the last nested block rather than to the item's text.
    let mut in_nested = false;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if is_blank(line) {
            after_blank = true;
            blank = true;
            index += 1;
            continue;
        }
        if let Some(marker) = opening_fence(line) {
            let end = fence_end(lines, index, marker);
            if !items.is_empty() {
                close_under_block(&mut items);
                let mut block = Nested::new(&mut items, line);
                block.blanks_before = usize::from(blank);
                block.lines.extend(&lines[index + 1..end]);
                last_item(&mut items).nested.push(block);
            }
            // A line right under the fence opens a block of its own, as under a blank line.
            in_nested = true;
            after_blank = true;
            blank = false;
            index = end;
            continue;
        }
        // A line deep enough to carry on the indented code read is more of that code, a marker
        // included.
        if in_nested && !after_blank && in_indented_code(&items, line) {
            last_block(&mut items).lines.push(line);
            blank = false;
            index += 1;
            continue;
        }
        // An ordered marker past 1 right under an item's text continues that text rather than
        // opening a deeper list, as does any marker the item takes as text.
        let continues_text = !after_blank
            && !in_nested
            && levels
                .last()
                .is_some_and(|&(open, _)| leading_spaces(line) >= open + 2)
            && (!opens_list(line)
                || marker_of(line).is_some_and(|marker| {
                    items
                        .last()
                        .is_some_and(|item| item.takes_marker_as_text(marker))
                }));
        if let Some(captures) = LIST_ITEM.captures(line).filter(|_| !continues_text) {
            let indent = captures[1].len();
            let depth = depth(&mut levels, indent);
            let text_start = captures[0].len();
            let text = &line[text_start..];
            let content = if is_blank(text) || captures[3].len() > 4 {
                indent + captures[2].len() + 1
            } else {
                text_start
            };
            close_under_block(&mut items);
            path.truncate(depth);
            let parent = path.last().copied();
            path.push(items.len());
            items.push(Item {
                depth,
                indent,
                content,
                parent,
                open: true,
                lazy_end: false,
                opening: Opening::of(text, captures[3].len()),
                marker: captures[2].to_owned(),
                text: if is_blank(text) {
                    Vec::new()
                } else {
                    vec![text]
                },
                nested: Vec::new(),
                blanks_before: usize::from(blank),
                line: index,
            });
            in_nested = false;
        } else if !items.is_empty() {
            if after_blank {
                close_under_block(&mut items);
                let mut block = Nested::new(&mut items, line);
                block.blanks_before = usize::from(blank);
                last_item(&mut items).nested.push(block);
                in_nested = true;
            } else if in_nested {
                last_block(&mut items).lines.push(line);
            } else {
                last_item(&mut items).text.push(line);
            }
        }
        after_blank = false;
        blank = false;
        index += 1;
    }
    close_under_block(&mut items);
    place(&mut items);
    items
}

/// Return the depth of an item indented by `indent`, given the open levels, which it updates: two
/// spaces past a level open a deeper one, less closes it.
fn depth(levels: &mut Vec<(usize, usize)>, indent: usize) -> usize {
    loop {
        match levels.last() {
            None => {
                levels.push((indent, 0));
                return 0;
            }
            Some(&(open, depth)) if indent >= open + 2 => {
                levels.push((indent, depth + 1));
                return depth + 1;
            }
            Some(&(open, depth)) if indent >= open => {
                levels.pop();
                levels.push((indent, depth));
                return depth;
            }
            Some(_) => {
                levels.pop();
            }
        }
    }
}
