//! Where a space or a line break shows: in the raw HTML of a text, and in the inline HTML and the
//! math of a paragraph.

use crate::wrap::{Backticks, math_end, tag_length};

/// The elements whose lines are never broken: that of code first, then the `SPACED` ones, whose
/// spaces a browser keeps or whose text a line break changes.
const HOLDING: [&str; 5] = ["code", "pre", "script", "style", "textarea"];
/// The index in `HOLDING` of the first of the `SPACED` elements.
const SPACED: usize = 1;
/// The index in `HOLDING` of the first of the elements whose content is text, which only their end
/// tag closes.
const TEXT_ONLY: usize = 2;

/// A tag read up to a point before its `>`.
#[derive(Clone, Debug)]
struct Tag {
    /// Its element, lowercased.
    name: String,
    /// Whether it is an end tag.
    closing: bool,
    /// The quote of the attribute value being read, `None` outside one.
    quote: Option<char>,
}

/// What is open where a reading of raw HTML stands.
#[derive(Clone, Debug, Default)]
pub(crate) struct Place {
    /// Whether a comment is.
    comment: bool,
    /// The tag that is.
    tag: Option<Tag>,
    /// The `HOLDING` elements that are, each by its index there, the innermost last.
    elements: Vec<usize>,
    /// The count of each `HOLDING` element among `elements`.
    counts: [usize; HOLDING.len()],
}

impl Place {
    /// Read `html` on from here.
    pub(crate) fn read(&mut self, html: &str) {
        self.pieces(html, |_, _| {});
    }

    /// Read `html` on from here, and give `take` each piece of it with whether its spaces show: the
    /// quoted value of an attribute, and the text of a `SPACED` element.
    pub(crate) fn pieces<'a>(&mut self, html: &'a str, mut take: impl FnMut(&'a str, bool)) {
        let mut rest = html;
        while !rest.is_empty() {
            let (length, shown) = self.piece(rest);
            take(&rest[..length], shown);
            rest = &rest[length..];
        }
    }

    /// Return whether the text read next is in a `SPACED` element, at one cost however many are
    /// open.
    pub(crate) fn keeps_spaces(&self) -> bool {
        self.counts[SPACED..].iter().any(|&count| count > 0)
    }

    /// Return whether a line break written here would enter a comment, a tag, or an element whose
    /// lines are never broken.
    pub(crate) fn holds_lines(&self) -> bool {
        self.comment || self.tag.is_some() || !self.elements.is_empty()
    }

    /// Return the count of elements open, for `leave`.
    pub(crate) fn depth(&self) -> usize {
        self.elements.len()
    }

    /// Close the elements opened since the count of them was `depth`: the block holding them ends.
    pub(crate) fn leave(&mut self, depth: usize) {
        while self.elements.len() > depth {
            self.close_last();
        }
    }

    /// Close the tag or the comment the end of a piece of raw HTML cuts.
    pub(crate) fn end_markup(&mut self) {
        self.comment = false;
        self.tag = None;
    }

    /// Read the first piece of `html`, which is not empty: return its length, and whether its
    /// spaces show.
    fn piece(&mut self, html: &str) -> (usize, bool) {
        if self.comment {
            let end = html.find("-->").map(|start| start + 3);
            self.comment = end.is_none();
            return (end.unwrap_or(html.len()), false);
        }
        if let Some(tag) = &mut self.tag {
            if let Some(quote) = tag.quote {
                let end = html.find(quote);
                if end.is_some() {
                    tag.quote = None;
                }
                return (end.map_or(html.len(), |start| start + 1), true);
            }
            let Some(start) = html.find(['"', '\'', '>']) else {
                return (html.len(), false);
            };
            if html[start..].starts_with('>') {
                self.close_tag();
            } else {
                tag.quote = html[start..].chars().next();
            }
            return (start + 1, false);
        }
        let start = self.next_markup(html).unwrap_or(html.len());
        if start > 0 {
            return (start, self.keeps_spaces());
        }
        if html.starts_with("<!--") {
            self.comment = true;
            return (4, false);
        }
        let closing = html.starts_with("</");
        let from = if closing { 2 } else { 1 };
        let name: String = html[from..]
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric() || *character == '-')
            .collect();
        let length = from + name.len();
        self.tag = Some(Tag {
            name: name.to_ascii_lowercase(),
            closing,
            quote: None,
        });
        (length, false)
    }

    /// Return the offset of the next tag or comment opening in `html`: in a `TEXT_ONLY` element,
    /// the one end tag that closes it.
    fn next_markup(&self, html: &str) -> Option<usize> {
        let ending = self
            .elements
            .last()
            .filter(|&&element| element >= TEXT_ONLY)
            .map(|&element| format!("</{}", HOLDING[element]));
        html.match_indices('<')
            .map(|(offset, _)| offset)
            .find(|&offset| {
                let markup = &html[offset..];
                if let Some(ending) = &ending {
                    return markup
                        .get(..ending.len())
                        .is_some_and(|opening| opening.eq_ignore_ascii_case(ending));
                }
                let next = markup[1..].strip_prefix('/').unwrap_or(&markup[1..]);
                next.starts_with(|character: char| character.is_ascii_alphabetic())
                    || markup.starts_with("<!")
                    || markup.starts_with("<?")
            })
    }

    /// End the tag being read, which opens or closes its element.
    fn close_tag(&mut self) {
        let Some(tag) = self.tag.take() else {
            return;
        };
        let Some(element) = HOLDING.iter().position(|name| *name == tag.name) else {
            return;
        };
        if !tag.closing {
            self.elements.push(element);
            self.counts[element] += 1;
        } else if self.counts[element] > 0 {
            while self.close_last() != Some(element) {}
        }
    }

    /// Close the innermost element, and return its index in `HOLDING`, `None` when none is open.
    fn close_last(&mut self) -> Option<usize> {
        let element = self.elements.pop()?;
        self.counts[element] -= 1;
        Some(element)
    }
}

/// What the inline HTML and the math of a paragraph hold.
pub(crate) struct Inline {
    /// Whether joining its lines or its spaces would show: in the text of an element that keeps its
    /// spaces, in the quoted value of an attribute, after a TeX comment in math.
    pub(crate) spaces_show: bool,
    /// What is open past its end.
    pub(crate) place: Place,
}

impl Inline {
    /// Read the paragraph `lines`, its code spans and its escaped characters passed over.
    pub(crate) fn of(lines: &[&str]) -> Self {
        Self::after(Place::default(), lines)
    }

    /// Read the paragraph `lines` as `of` does, the raw HTML above it read up to `place`.
    pub(crate) fn after(place: Place, lines: &[&str]) -> Self {
        let mut found = Self {
            spaces_show: false,
            place,
        };
        let last = lines.len().saturating_sub(1);
        let commented = lines[..last].iter().any(|line| holds_comment(line));
        if !commented && !lines.iter().any(|line| line.contains('<')) {
            return found;
        }
        let text = lines.join("\n");
        let characters: Vec<char> = text.chars().collect();
        // The byte offset of each character, and one past the last.
        let offsets: Vec<usize> = text
            .char_indices()
            .map(|(offset, _)| offset)
            .chain([text.len()])
            .collect();
        let backticks = Backticks::new(&characters);
        let mut comments = true;
        let mut math = Math::default();
        let mut index = 0;
        while index < characters.len() {
            if commented && let Some(end) = math.end(&characters, &backticks, index) {
                let span = &text[offsets[index]..offsets[end]];
                found.spaces_show |= span
                    .split_inclusive('\n')
                    .any(|line| line.ends_with('\n') && holds_comment(line));
                index = end;
                continue;
            }
            match characters[index] {
                '\\' => index += 2,
                '`' => {
                    index = backticks
                        .span_end(index)
                        .unwrap_or_else(|| backticks.run_end(index));
                }
                '<' => {
                    let Some(length) = tag_length(&text[offsets[index]..], &mut comments) else {
                        index += 1;
                        continue;
                    };
                    let tag = &text[offsets[index]..offsets[index] + length];
                    found.place.pieces(tag, |piece, shown| {
                        found.spaces_show |= shown && piece.contains('\n');
                    });
                    found.spaces_show |= found.place.keeps_spaces();
                    let end = offsets[index] + length;
                    index = offsets.partition_point(|&offset| offset < end);
                }
                _ => index += 1,
            }
        }
        found
    }
}

/// Return whether a code span, math, a tag or a comment that `lines`, the text of a paragraph, open
/// is not closed there: what is under them may be more of it.
pub(crate) fn leaves_markup_open(lines: &[&str]) -> bool {
    let characters: Vec<char> = lines.join("\n").chars().collect();
    let follows = |start: usize, wanted: &str| {
        let mut following = characters[start..].iter();
        wanted
            .chars()
            .all(|wanted| following.next() == Some(&wanted))
    };
    let last_tag_end = characters.iter().rposition(|&character| character == '>');
    let backticks = Backticks::new(&characters);
    let mut math = Math::default();
    let mut index = 0;
    while index < characters.len() {
        if let Some(end) = math.end(&characters, &backticks, index) {
            index = end;
            continue;
        }
        if ["$$", "\\(", "\\[", "\\begin{"]
            .iter()
            .any(|opening| follows(index, opening))
        {
            return true;
        }
        match characters[index] {
            '\\' => index += 2,
            '`' => match backticks.span_end(index) {
                Some(end) => index = end,
                None => return true,
            },
            '<' => {
                let tag = characters
                    .get(index + 1)
                    .is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!'));
                if tag && last_tag_end.is_none_or(|end| end < index) {
                    return true;
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    false
}

/// The delimiters of math in a paragraph, and which of them no later one closes.
#[derive(Default)]
struct Math {
    /// For `$` and `$$` (`wrap::math_end`), where a scan found no closing one to the end.
    dollars: Option<[usize; 2]>,
    /// Whether a scan for each closing of `CLOSINGS` found none to the end.
    unclosed: [bool; 4],
}

/// What closes `$$`, `\(`, `\[` and `\begin{`, in this order.
const CLOSINGS: [&str; 4] = ["$$", "\\)", "\\]", "\\end{"];

impl Math {
    /// Return the index past the math opening at `start`: `$…$`, `$$…$$` and `` $`…`$ ``, and the
    /// `\(…\)`, `\[…\]` and `\begin{…` of `pymdownx.arithmatex`; `None` when none does.
    fn end(&mut self, characters: &[char], backticks: &Backticks, start: usize) -> Option<usize> {
        let opens = |opening: &str| {
            let mut following = characters[start..].iter();
            opening
                .chars()
                .all(|wanted| following.next() == Some(&wanted))
        };
        if opens("$`") {
            let end = backticks.span_end(start + 1)?;
            return (characters.get(end) == Some(&'$')).then_some(end + 1);
        }
        let opening = ["$$", "\\(", "\\[", "\\begin{"]
            .into_iter()
            .enumerate()
            .find(|(_, opening)| opens(opening));
        let Some((kind, opening)) = opening else {
            if characters[start] != '$' {
                return None;
            }
            let unclosed = self.dollars.get_or_insert([usize::MAX; 2]);
            return math_end(characters, start, unclosed);
        };
        if self.unclosed[kind] {
            return None;
        }
        let closing: Vec<char> = CLOSINGS[kind].chars().collect();
        let from = start + opening.len();
        let end = characters[from..]
            .windows(closing.len())
            .position(|window| window == closing)
            .map(|offset| from + offset + closing.len());
        self.unclosed[kind] = end.is_none();
        end
    }
}

/// Return whether `line` of math holds a TeX comment, a `%` no backslash escapes: the line break
/// after it ends it.
pub(crate) fn holds_comment(line: &str) -> bool {
    let mut escaped = false;
    line.chars().any(|character| {
        let comment = character == '%' && !escaped;
        escaped = character == '\\' && !escaped;
        comment
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return whether joining the spaces of `text` shows, and whether an element is open past it.
    fn read(text: &str) -> (bool, bool) {
        let inline = Inline::of(&text.lines().collect::<Vec<_>>());
        (inline.spaces_show, inline.place.keeps_spaces())
    }

    #[test]
    fn an_element_keeping_its_spaces_is_open_up_to_its_end_tag() {
        assert_eq!(read("a <pre>b"), (true, true));
        assert_eq!(read("a <TextArea id=\"x\">b</textarea> c"), (true, false));
        assert_eq!(read("a <script>if (b <c) {</pre>"), (true, true));
        assert_eq!(
            read("a `<pre>` \\<pre> <prefix> <em>b</em>"),
            (false, false)
        );
    }

    #[test]
    fn a_line_break_shows_in_a_quoted_value_alone() {
        assert_eq!(read("<b\nid='c'>d</b>"), (false, false));
        assert_eq!(read("<b id='c\nd'>e</b>"), (true, false));
    }

    #[test]
    fn a_line_break_shows_after_a_comment_in_math_alone() {
        for text in [
            "$x % a\ny$",
            "$$ x % a\ny $$",
            "$`x % a\ny`$",
            "\\[x % a\ny\\]",
        ] {
            assert!(read(text).0, "{text}");
        }
        for text in [
            "10 % a\nb",
            "$x$ 10 % a\n$y$",
            "$x \\% a\ny$",
            "`$x % a\ny$`",
            "$x\ny % a$",
        ] {
            assert!(!read(text).0, "{text}");
        }
    }

    #[test]
    fn a_tag_is_open_across_lines_up_to_its_end() {
        let mut place = Place::default();
        place.read("<div title=\"a > b");
        assert!(place.holds_lines());
        place.read("c\"");
        assert!(place.holds_lines());
        place.read("class=d>");
        assert!(!place.holds_lines());
        place.read("a <b> c < d </b>");
        assert!(!place.holds_lines());
    }
}
