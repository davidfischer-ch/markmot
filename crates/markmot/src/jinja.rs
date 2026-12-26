//! The Jinja of a page mkdocs-macros renders, found with `MiniJinja`'s lexer, and the mask that
//! hides it from the formatter.
//!
//! A tag on one line stands as one word of as many characters, which the fill moves but never
//! splits. A line holding only tags, or one a tag spans past, is kept as written: it stands as one
//! marker character, its indentation kept.

use std::error::Error;
use std::fmt;
use std::ops::Range;

use minijinja::machinery::{Token, tokenize};
use minijinja::syntax::SyntaxConfig;
use regex::Regex;

use crate::flavor::{SiteError, value, value_of};
use crate::yaml::{self, Node};

/// The first character of a tag's stand-in, the others being `PAD`: private-use characters, which
/// no Markdown syntax reads and no line breaks at.
const WORD: char = '\u{E000}';
/// The character filling a tag's stand-in after its `WORD`, to the tag's width.
const PAD: char = '\u{E001}';
/// The stand-in for a kept line, or for the rest of a line from where a tag spanning lines opens.
pub(crate) const KEPT: char = '\u{E002}';
/// The stand-in for a line a tag opened above runs on, kept as written.
pub(crate) const CONTINUED: char = '\u{E003}';
/// The stand-in characters, which a page must not hold before it is masked.
const RESERVED: [char; 4] = [WORD, PAD, KEPT, CONTINUED];

/// The mkdocs-macros keys naming the block delimiters.
const BLOCK: [&str; 2] = ["j2_block_start_string", "j2_block_end_string"];
/// The mkdocs-macros keys naming the variable delimiters.
const VARIABLE: [&str; 2] = ["j2_variable_start_string", "j2_variable_end_string"];
/// The mkdocs-macros keys naming the comment delimiters.
const COMMENT: [&str; 2] = ["j2_comment_start_string", "j2_comment_end_string"];

/// The mkdocs-macros key setting whether a page that says nothing is rendered.
const RENDER_BY_DEFAULT: &str = "render_by_default";
/// The mkdocs-macros key listing the pages rendered whatever they set.
const FORCE_RENDER_PATHS: &str = "force_render_paths";

/// The tags the lexer rejects at most on a page that reads them as text: each one starts the lexer
/// again.
const MAX_UNREAD: usize = 100;
/// The bytes the lexer reads again at most on such a page, past each tag it rejects.
const MAX_READ_AGAIN: usize = 16 << 20;

/// What becomes of a page holding a tag the Jinja lexer rejects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnreadJinja {
    /// The delimiter opening that tag is text, and the lexer goes on after it. A page holding over
    /// 100 such tags, or whose tags would have it read over 16 MB again, is a
    /// [`Refusal`](crate::Refusal).
    Text,
    /// The page is a [`Refusal`](crate::Refusal).
    #[default]
    Refuse,
}

/// The delimiters of Jinja, what opens and what closes each kind of tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Delimiters<'a> {
    /// Those of a block, `{% … %}`.
    pub block: [&'a str; 2],
    /// Those of a variable, `{{ … }}`.
    pub variable: [&'a str; 2],
    /// Those of a comment, `{# … #}`.
    pub comment: [&'a str; 2],
}

impl Default for Delimiters<'_> {
    fn default() -> Self {
        Self {
            block: ["{%", "%}"],
            variable: ["{{", "}}"],
            comment: ["{#", "#}"],
        }
    }
}

/// How mkdocs-macros reads the pages of a project.
#[derive(Clone, Debug)]
pub(crate) struct Dialect {
    /// Its delimiters, as the lexer reads them.
    syntax: SyntaxConfig,
    /// A tag opening a `raw` block, at the end of a text.
    raw: Regex,
    /// The delimiters opening a block, a variable and a comment, the longest first.
    openings: Vec<String>,
    /// The delimiters around a comment.
    comment: [String; 2],
    /// What becomes of a page the lexer rejects.
    pub(crate) unread: UnreadJinja,
    /// Whether it renders a page whose front matter sets no `render_macros`.
    render_by_default: bool,
    /// Whether it renders some pages whatever they set, those of `force_render_paths`.
    forces_render: bool,
}

impl Default for Dialect {
    fn default() -> Self {
        Self::new(Delimiters::default()).expect("the default delimiters build a syntax")
    }
}

impl Dialect {
    /// Return the dialect of `delimiters`, any page of which is rendered but one that sets
    /// otherwise.
    pub(crate) fn new(delimiters: Delimiters) -> Result<Self, SiteError> {
        let Delimiters {
            block,
            variable,
            comment,
        } = delimiters;
        if [block, variable, comment]
            .iter()
            .flatten()
            .any(|delimiter| delimiter.is_empty())
        {
            return Err(SiteError::Delimiters);
        }
        let [block, variable, comment] =
            [block, variable, comment].map(|pair| pair.map(str::to_owned));
        let syntax = SyntaxConfig::builder()
            .block_delimiters(block[0].clone(), block[1].clone())
            .variable_delimiters(variable[0].clone(), variable[1].clone())
            .comment_delimiters(comment[0].clone(), comment[1].clone())
            .build()
            .map_err(|_| SiteError::Delimiters)?;
        let raw = Regex::new(&format!(
            r"{}[-+]?\s*raw\s*[-+]?{}$",
            regex::escape(&block[0]),
            regex::escape(&block[1])
        ))
        .expect("an escaped delimiter builds a pattern");
        let [opening, _] = block;
        let [variable_opening, _] = variable;
        let mut openings = vec![opening, variable_opening, comment[0].clone()];
        openings.sort_by_key(|opening| std::cmp::Reverse(opening.len()));
        Ok(Self {
            syntax,
            raw,
            openings,
            comment,
            unread: UnreadJinja::default(),
            render_by_default: true,
            forces_render: false,
        })
    }

    /// Return the dialect `config`, the settings of the `macros` plugin, sets, null for the
    /// defaults. A delimiter left empty is the default one. Which pages are rendered is not known
    /// where an environment variable sets it: every page is then read as rendered.
    pub(crate) fn from_config(config: &Node) -> Result<Self, SiteError> {
        let config = value(config, "macros")?;
        if !matches!(config, Node::Mapping(_) | Node::Null) {
            return Err(SiteError::Shape {
                key: "macros",
                takes: "keys and their values",
            });
        }
        let text = |key: &'static str| {
            let found = value_of(config, key)?;
            if *found == Node::Null {
                return Ok("");
            }
            found
                .as_text()
                .ok_or(SiteError::Shape { key, takes: "text" })
        };
        let mut delimiters = Delimiters::default();
        for (pair, keys) in [
            (&mut delimiters.block, BLOCK),
            (&mut delimiters.variable, VARIABLE),
            (&mut delimiters.comment, COMMENT),
        ] {
            for (delimiter, key) in pair.iter_mut().zip(keys) {
                let set = text(key)?;
                if !set.is_empty() {
                    *delimiter = set;
                }
            }
        }
        let mut dialect = Self::new(delimiters)?;
        dialect.render_by_default = match config.get(RENDER_BY_DEFAULT) {
            None | Some(Node::Null | Node::Variable { .. }) => true,
            Some(Node::Boolean(render)) => *render,
            Some(Node::Number(_) | Node::Text(_) | Node::Sequence(_) | Node::Mapping(_)) => {
                return Err(SiteError::Shape {
                    key: RENDER_BY_DEFAULT,
                    takes: "true or false",
                });
            }
        };
        dialect.forces_render = match text(FORCE_RENDER_PATHS) {
            Err(SiteError::Variable { .. }) => true,
            paths => !paths?.trim().is_empty(),
        };
        Ok(dialect)
    }

    /// Return whether mkdocs-macros renders a page of front matter `front_matter`: as its
    /// `render_macros` sets, else as the project's `render_by_default`; any page when the project
    /// forces some, which the path of the page alone would tell.
    fn renders(&self, front_matter: Option<&str>) -> bool {
        self.forces_render
            || front_matter
                .and_then(|yaml| yaml::load(yaml).ok())
                .and_then(|document| document.get("render_macros")?.as_boolean())
                .unwrap_or(self.render_by_default)
    }

    /// Return the byte offset of the delimiter opening the tag the lexer rejects in `body`, `from`
    /// being the end of its last token, and the offset past that delimiter. The comments between
    /// the two, of which the lexer gives no token, are passed over, the spaces around them
    /// included.
    fn rejected_opening(&self, body: &str, from: usize) -> (usize, usize) {
        let [start, end] = &self.comment;
        let past_spaces = |at: usize| body.len() - body[at..].trim_start().len();
        let mut at = past_spaces(from);
        while let Some(length) = body[at..]
            .strip_prefix(start.as_str())
            .and_then(|content| content.find(end.as_str()))
        {
            at = past_spaces(at + start.len() + length + end.len());
        }
        let found = body[at..].char_indices().find_map(|(offset, _)| {
            let opening = self
                .openings
                .iter()
                .find(|opening| body[at + offset..].starts_with(opening.as_str()))?;
            Some((at + offset, at + offset + opening.len()))
        });
        found.unwrap_or((body.len(), body.len()))
    }
}

/// Why a page's Jinja was not read. Its message leaves out the line.
#[derive(Debug)]
#[non_exhaustive]
pub struct Rejected {
    /// The line of the page the error names, if it names one.
    pub line: Option<usize>,
    /// What was found there.
    pub message: String,
}

impl fmt::Display for Rejected {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for Rejected {}

/// What a kept line takes back.
#[derive(Debug)]
enum Restore {
    /// Its text from its first tag on, after what the formatter wrote before its `KEPT`.
    After(String),
    /// The whole of a line a tag opened above runs on, as written.
    Continued(String),
}

/// A page with its Jinja masked.
#[derive(Debug)]
pub(crate) struct Masked {
    /// The text the formatter reads.
    pub(crate) text: String,
    /// Whether the page is plain Markdown, nothing masked.
    plain: bool,
    /// What each kept line takes back, in page order.
    kept: Vec<Restore>,
    /// The tags each `WORD` stands for, in page order.
    tags: Vec<String>,
}

impl Masked {
    /// Return `formatted`, the masked text once formatted, with its tags and kept lines put back,
    /// or `None` when it holds more or fewer stand-ins than the mask made.
    pub(crate) fn restore(&self, formatted: &str) -> Option<String> {
        if self.plain {
            return Some(formatted.to_owned());
        }
        let mut kept = self.kept.iter();
        let mut tags = self.tags.iter();
        let mut lines = Vec::new();
        for line in formatted.split('\n') {
            lines.push(match line.find([KEPT, CONTINUED]) {
                Some(position) => match kept.next()? {
                    Restore::After(text) => restore_words(&line[..position], &mut tags)? + text,
                    Restore::Continued(original) => original.clone(),
                },
                None => restore_words(line, &mut tags)?,
            });
        }
        (kept.next().is_none() && tags.next().is_none()).then(|| lines.join("\n"))
    }
}

/// Return the text of each run of Jinja in `text`, in page order, read in `dialect`: none when
/// `dialect` is `None` or mkdocs-macros does not render the page; `None` when the lexer rejects it.
pub(crate) fn tags(text: &str, dialect: Option<&Dialect>) -> Option<Vec<String>> {
    let (front_matter, body_start) = front_matter(text);
    let Some(dialect) = dialect.filter(|dialect| dialect.renders(front_matter)) else {
        return Some(Vec::new());
    };
    let body = &text[body_start..];
    let regions = regions(body, dialect).ok()?;
    Some(
        regions
            .into_iter()
            .map(|region| body[region].to_owned())
            .collect(),
    )
}

/// Return the byte range of each run of Jinja in `text`, read in `dialect`: none when `dialect` is
/// `None` or mkdocs-macros does not render the page. A tag the lexer rejects is text, whatever
/// `dialect` makes of it, and so is every tag of a page with too many of these.
pub(crate) fn ranges(text: &str, dialect: Option<&Dialect>) -> Vec<Range<usize>> {
    let (front_matter, body_start) = front_matter(text);
    let Some(dialect) = dialect.filter(|dialect| dialect.renders(front_matter)) else {
        return Vec::new();
    };
    let dialect = Dialect {
        unread: UnreadJinja::Text,
        ..dialect.clone()
    };
    regions(&text[body_start..], &dialect)
        .unwrap_or_default()
        .into_iter()
        .map(|region| region.start + body_start..region.end + body_start)
        .collect()
}

/// Return whether `text` holds a block or a variable of Jinja between the default delimiters, one
/// the lexer rejects included. A comment alone does not count, nor does the `{#` of `{#anchor}`.
pub(crate) fn holds_tag(text: &str) -> bool {
    let opens = |text: &str| text.contains("{{") || text.contains("{%");
    if !opens(text) {
        return false;
    }
    let dialect = Dialect {
        unread: UnreadJinja::Text,
        ..Dialect::default()
    };
    let Ok(regions) = regions(text, &dialect) else {
        return true;
    };
    let mut at = 0;
    for region in regions {
        // A region may be several comments and tags that follow each other.
        let mut read = &text[region.clone()];
        while let Some((_, rest)) = read
            .strip_prefix("{#")
            .and_then(|comment| comment.split_once("#}"))
        {
            read = rest.trim_start();
        }
        // What the lexer rejects is between two regions.
        if opens(read) || opens(&text[at..region.start]) {
            return true;
        }
        at = region.end;
    }
    opens(&text[at..])
}

/// Return `text` with each tag's stand-in replaced by the next of `tags`.
fn restore_words<'a>(text: &str, tags: &mut impl Iterator<Item = &'a String>) -> Option<String> {
    let mut restored = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            WORD => restored.push_str(tags.next()?),
            PAD => {}
            _ => restored.push(character),
        }
    }
    Some(restored)
}

/// Return whether `line` of a masked text holds tags, each on that line, and nothing else.
pub(crate) fn holds_only_tags(line: &str) -> bool {
    line.contains(WORD)
        && line
            .chars()
            .all(|character| matches!(character, WORD | PAD | ' '))
}

/// Return whether `line` of a masked text is kept as written, or the rest of it from a tag on.
pub(crate) fn is_kept(line: &str) -> bool {
    line.contains([KEPT, CONTINUED])
}

/// Return whether `line` of a masked text continues a tag opened above it.
pub(crate) fn is_continued(line: &str) -> bool {
    line.contains(CONTINUED)
}

/// Return `text` masked for the formatter, its Jinja read in `dialect`: as is when `dialect` is
/// `None` or mkdocs-macros does not render the page. A page the lexer rejects, or holding one of
/// the characters the mask stands in with, is an error.
pub(crate) fn mask(text: &str, dialect: Option<&Dialect>) -> Result<Masked, Rejected> {
    let (front_matter, body_start) = front_matter(text);
    let plain = || Masked {
        text: text.to_owned(),
        plain: true,
        kept: Vec::new(),
        tags: Vec::new(),
    };
    let Some(dialect) = dialect.filter(|dialect| dialect.renders(front_matter)) else {
        return Ok(plain());
    };
    let lines = line_ranges(text);
    let line_of = |offset: usize| lines.partition_point(|line| line.start <= offset) - 1;
    if let Some(offset) = text.find(RESERVED) {
        return Err(Rejected {
            line: Some(line_of(offset) + 1),
            message: "a private-use character U+E000 to U+E003, which stand for Jinja tags \
                      while a page is formatted"
                .to_owned(),
        });
    }
    let regions = regions(&text[body_start..], dialect).map_err(|rejected| Rejected {
        line: rejected
            .line
            .map(|line| line + text[..body_start].matches('\n').count()),
        ..rejected
    })?;
    let regions = regions
        .into_iter()
        .map(|region| region.start + body_start..region.end + body_start);
    let (kinds, inline) = classify(text, &lines, regions);
    let mut masked = Masked {
        text: String::with_capacity(text.len()),
        plain: false,
        kept: Vec::new(),
        tags: Vec::new(),
    };
    for (index, kind) in kinds.iter().enumerate() {
        let range = lines[index].clone();
        let line = &text[range.clone()];
        let prefix = &line[..line.len() - line.trim_start_matches([' ', '>']).len()];
        if index > 0 {
            masked.text.push('\n');
        }
        let end = match kind {
            Kind::Plain => range.end,
            Kind::Tail(start) => *start,
            Kind::Whole => {
                masked.text.push_str(prefix);
                masked.text.push(KEPT);
                masked
                    .kept
                    .push(Restore::After(line[prefix.len()..].to_owned()));
                continue;
            }
            Kind::Continued => {
                masked.text.push_str(prefix);
                masked.text.push(CONTINUED);
                masked.kept.push(Restore::Continued(line.to_owned()));
                continue;
            }
        };
        let mut at = range.start;
        for region in inline[index].iter().filter(|region| region.end <= end) {
            masked.text.push_str(&text[at..region.start]);
            let tag = &text[region.clone()];
            masked.text.push(WORD);
            masked
                .text
                .extend(std::iter::repeat_n(PAD, tag.chars().count() - 1));
            masked.tags.push(tag.to_owned());
            at = region.end;
        }
        masked.text.push_str(&text[at..end]);
        if let Kind::Tail(start) = kind {
            masked.text.push(KEPT);
            masked
                .kept
                .push(Restore::After(text[*start..range.end].to_owned()));
        }
    }
    if text.ends_with('\n') {
        masked.text.push('\n');
    }
    Ok(masked)
}

/// Return what the mask does with each line of `text`, cut at `lines`, given the byte range of each
/// run of Jinja in it, and the runs on one line each line holds.
fn classify(
    text: &str,
    lines: &[Range<usize>],
    regions: impl Iterator<Item = Range<usize>>,
) -> (Vec<Kind>, Vec<Vec<Range<usize>>>) {
    let line_of = |offset: usize| lines.partition_point(|line| line.start <= offset) - 1;
    let mut kinds = vec![Kind::Plain; lines.len()];
    let mut inline: Vec<Vec<Range<usize>>> = vec![Vec::new(); lines.len()];
    for region in regions {
        let (first, last) = (line_of(region.start), line_of(region.end - 1));
        if first == last {
            inline[first].push(region);
            continue;
        }
        if kinds[first] == Kind::Plain {
            let before = &text[lines[first].start..region.start];
            kinds[first] = if is_container_prefix(before) {
                Kind::Whole
            } else {
                Kind::Tail(region.start)
            };
        }
        for kind in &mut kinds[first + 1..=last] {
            *kind = Kind::Continued;
        }
    }
    for (index, kind) in kinds.iter_mut().enumerate() {
        if *kind != Kind::Plain || inline[index].is_empty() {
            continue;
        }
        let mut around = String::new();
        let mut at = lines[index].start;
        for region in &inline[index] {
            around.push_str(&text[at..region.start]);
            at = region.end;
        }
        around.push_str(&text[at..lines[index].end]);
        if is_container_prefix(&around) {
            *kind = Kind::Whole;
        }
    }
    (kinds, inline)
}

/// Return whether `text`, the part of a line around its tags, is only spaces and quote markers.
fn is_container_prefix(text: &str) -> bool {
    text.trim_start_matches([' ', '>']).trim().is_empty()
}

/// What the mask does with a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Its one-line tags stand in as words.
    Plain,
    /// Kept as written past its indentation and quote markers: it holds only tags, or opens a tag
    /// spanning lines after them.
    Whole,
    /// Kept from the byte offset where a tag spanning lines opens, after prose.
    Tail(usize),
    /// Kept as written: a tag opened above runs on it.
    Continued,
}

/// Return the byte range of each line of `text`, as `str::lines` cuts it, the line feed and a
/// carriage return before it left out.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        let content = content.strip_suffix('\r').unwrap_or(content);
        ranges.push(start..start + content.len());
        start += line.len();
    }
    if ranges.is_empty() {
        ranges.push(0..0);
    }
    ranges
}

/// Return the front matter's YAML, when `text` opens on one, and the byte offset its body starts
/// at, as MkDocs reads it: a `---` line first, up to the next `---` or `...` line.
pub(crate) fn front_matter(text: &str) -> (Option<&str>, usize) {
    let mut lines = text.split_inclusive('\n');
    let is_rule = |line: &str| matches!(line.trim_end(), "---" | "...");
    if lines.next().is_none_or(|line| line.trim_end() != "---") {
        return (None, 0);
    }
    let opening = text.find('\n').map_or(text.len(), |end| end + 1);
    let mut at = opening;
    for line in lines {
        if is_rule(line) {
            return (Some(&text[opening..at]), at + line.len());
        }
        at += line.len();
    }
    (None, 0)
}

/// Return the byte range of each run of Jinja in `body`, whitespace around it left out. A tag the
/// lexer rejects is an error, or text where `dialect` reads it as such, up to `MAX_UNREAD` of them
/// and `MAX_READ_AGAIN` bytes.
fn regions(body: &str, dialect: &Dialect) -> Result<Vec<Range<usize>>, Rejected> {
    let mut regions = Vec::new();
    let mut start = 0;
    let mut unread = 0;
    let mut read_again = 0;
    // The lexer's own count of lines stops at 65'535.
    let rejected_at = |offset: usize, message: String| Rejected {
        line: Some(body[..offset].matches('\n').count() + 1),
        message,
    };
    loop {
        let run = lex(&body[start..], dialect);
        regions.extend(
            run.regions
                .into_iter()
                .map(|region| region.start + start..region.end + start),
        );
        let Some(stop) = run.stop else {
            return Ok(regions);
        };
        let opening = start + stop.opening;
        if dialect.unread == UnreadJinja::Refuse {
            return Err(rejected_at(opening, stop.message));
        }
        unread += 1;
        if unread > MAX_UNREAD {
            let message = format!("over {MAX_UNREAD} tags that are no Jinja");
            return Err(rejected_at(opening, message));
        }
        read_again += stop.end.saturating_sub(stop.past);
        if read_again > MAX_READ_AGAIN {
            let message = "tags that are no Jinja, over too long a text".to_owned();
            return Err(rejected_at(opening, message));
        }
        start += stop.past;
    }
}

/// What the lexer reads in a text, up to its end or to the first tag it rejects.
struct Run {
    /// The byte range of each run of Jinja.
    regions: Vec<Range<usize>>,
    /// The tag it rejects.
    stop: Option<Stop>,
}

/// A tag the lexer rejects, by the byte offsets of the text it reads.
struct Stop {
    /// Where the delimiter opening it starts.
    opening: usize,
    /// Where that delimiter ends.
    past: usize,
    /// Where the lexer stopped.
    end: usize,
    /// Why the tag is rejected.
    message: String,
}

/// Return the runs of Jinja of `body`, whitespace around each left out: what lies between the
/// lexer's template data, a comment included, and a `raw` block whole. A tag the text ends inside
/// is rejected, which the lexer leaves to the parser.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "minijinja's lexer `Token`, read for the delimiters the check counts"
)]
fn lex(body: &str, dialect: &Dialect) -> Run {
    let mut regions: Vec<Range<usize>> = Vec::new();
    // Whether the template data read is the content of a `raw` block.
    let mut raw = false;
    let mut at = 0;
    let gap = |start: usize, end: usize, raw: bool, regions: &mut Vec<Range<usize>>| {
        let text = &body[start..end];
        let trimmed = text.trim_start();
        let start = start + text.len() - trimmed.len();
        let end = start + trimmed.trim_end().len();
        if start == end {
            return false;
        }
        match regions.last_mut() {
            Some(last) if raw => last.end = end,
            _ => regions.push(start..end),
        }
        dialect.raw.is_match(&body[start..end])
    };
    // The offset the tag read opens at, while it is open, and the end of the last token.
    let mut open: Option<usize> = None;
    let mut last = 0;
    // Why the lexer stopped, and where.
    let mut stopped = None;
    for token in tokenize(body, false, dialect.syntax.clone()) {
        let (token, span) = match token {
            Ok(read) => read,
            Err(error) => {
                let message = error
                    .detail()
                    .map_or_else(|| error.to_string(), str::to_owned);
                // The error names no offset: it is at the last token, or at the end of the text for
                // a string, a comment or a raw block that never ends.
                let end = if message.starts_with("unexpected end of") {
                    body.len()
                } else {
                    last
                };
                stopped = Some((end, message));
                break;
            }
        };
        last = span.end_offset as usize;
        match token {
            Token::TemplateData(_) => {
                let (start, end) = (span.start_offset as usize, span.end_offset as usize);
                raw = gap(at, start, raw, &mut regions);
                if raw {
                    regions
                        .last_mut()
                        .expect("a gap read as raw has pushed or extended a region")
                        .end = end;
                }
                at = end;
            }
            Token::VariableStart | Token::BlockStart => {
                open = Some(span.start_offset as usize);
            }
            Token::VariableEnd | Token::BlockEnd => open = None,
            _ => {}
        }
    }
    if stopped.is_none() && open.is_some() {
        stopped = Some((body.len(), "a tag never closed".to_owned()));
    }
    let Some((end, message)) = stopped else {
        gap(at, body.len(), raw, &mut regions);
        return Run {
            regions,
            stop: None,
        };
    };
    let (opening, past) = dialect.rejected_opening(body, open.unwrap_or(last));
    gap(at, opening, raw, &mut regions);
    let stop = Some(Stop {
        opening,
        past,
        end,
        message,
    });
    Run { regions, stop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flavor::Flavor;

    fn tags(text: &str, dialect: &Dialect) -> Vec<String> {
        regions(text, dialect)
            .unwrap()
            .into_iter()
            .map(|region| text[region].to_owned())
            .collect()
    }

    #[test]
    fn a_comment_a_raw_block_and_whitespace_control_are_regions() {
        let text = "a {# note #} b {%- if x -%}\n c {% raw %} {{ d {% endraw %} e {{ f }}";
        assert_eq!(
            tags(text, &Dialect::default()),
            [
                "{# note #}",
                "{%- if x -%}",
                "{% raw %} {{ d {% endraw %}",
                "{{ f }}"
            ]
        );
    }

    #[test]
    fn a_page_holding_a_tag_is_known() {
        for (text, expected) in [
            ("a {{ b }}", true),
            ("{%- if a %}b{% endif %}", true),
            ("{% raw %}a{% endraw %}", true),
            ("{# a #} {{ b }}", true),
            ("a {{ b", true),
            ("{% if a\n\nb", true),
            ("## A {#a}\n\n{{ b }}", true),
            ("{# {{ a }} #}\n{# {% b %} #} c", false),
            ("## A {#a}\n\nb { c } %}", false),
        ] {
            assert_eq!(holds_tag(text), expected, "{text}");
        }
        assert!(!holds_tag(&"## A {#a}\n".repeat(MAX_UNREAD + 1)));
    }

    #[test]
    fn a_tag_spanning_a_blank_line_is_one_region() {
        let text = "a {{ m(\n\n  'x') }} b\n";
        assert_eq!(tags(text, &Dialect::default()), ["{{ m(\n\n  'x') }}"]);
    }

    #[test]
    fn a_tag_the_lexer_rejects_is_text_among_the_ones_it_reads() {
        let dialect = Dialect {
            unread: UnreadJinja::Text,
            ..Dialect::default()
        };
        let read = |text: &str| tags(text, &dialect);
        assert_eq!(
            read("{{ a }}{# b #}{{ ? }} {{ c }} {#d} {% e %} {{ f("),
            ["{{ a }}{# b #}", "{{ c }}", "{% e %}"]
        );
        assert_eq!(read("{# a #}{#b} {{c}}"), ["{# a #}", "{{c}}"]);
        assert_eq!(read("a {#- b -#} {{ c("), ["{#- b -#}"]);
        assert_eq!(read("é {{é {% raw %} {{ a }}"), ["{{ a }}"]);
    }

    #[test]
    fn a_line_past_the_count_of_the_lexer_is_named() {
        let above = "\n".repeat(70_000);
        for (tag, unread) in [("{{ ?", 1), ("{{ a", 1), ("{{ ?\n", MAX_UNREAD + 1)] {
            let dialect = Dialect {
                unread: if unread == 1 {
                    UnreadJinja::Refuse
                } else {
                    UnreadJinja::Text
                },
                ..Dialect::default()
            };
            let rejected = regions(&(above.clone() + &tag.repeat(unread)), &dialect).unwrap_err();
            assert_eq!(rejected.line, Some(70_000 + unread), "{tag:?}");
        }
    }

    /// Each tag never closed has the lexer read up to the end of the text, whatever stands there.
    #[test]
    fn a_page_the_lexer_would_read_again_and_again_is_refused() {
        let dialect = Dialect {
            unread: UnreadJinja::Text,
            ..Dialect::default()
        };
        let page = |tag: &str, words: usize| tag.repeat(50) + &"a \n".repeat(words);
        for tag in ["{{ \"", "{# "] {
            assert!(regions(&page(tag, 1_000), &dialect).is_ok(), "{tag:?}");
            let rejected = regions(&page(tag, 400_000), &dialect).unwrap_err();
            assert!(rejected.message.contains("too long a text"), "{tag:?}");
        }
        // One rejected on the spot costs nothing.
        assert!(regions(&page("{{ ? ", 400_000), &dialect).is_ok());
    }

    /// A tag past the limit is never formatted as text: the page is refused, the tag's line named.
    #[test]
    fn a_page_holding_too_many_rejected_tags_is_refused() {
        let dialect = Dialect {
            unread: UnreadJinja::Text,
            ..Dialect::default()
        };
        let page = |count: usize| "a {{ ?\n".repeat(count) + "{{ b }}\n";
        assert_eq!(tags(&page(MAX_UNREAD), &dialect), ["{{ b }}"]);
        let text = format!("---\nc: d\n---\n{}", page(MAX_UNREAD + 1));
        let rejected = mask(&text, Some(&dialect)).unwrap_err();
        assert_eq!(rejected.line, Some(MAX_UNREAD + 4));
        assert!(rejected.to_string().starts_with("over 100 tags"));
    }

    #[test]
    fn a_rejected_page_names_its_line_past_the_front_matter() {
        let text = "---\ntitle: x\n---\n\nText {{ x\n";
        let rejected = mask(text, Some(&Dialect::default())).unwrap_err();
        assert_eq!(rejected.line, Some(5));
    }

    #[test]
    fn masked_lines_keep_their_count_and_restore_whole() {
        let text = "a {{ x }} b\n{% if y %}\nc {{ m(\n  z) }} d\n";
        let masked = mask(text, Some(&Dialect::default())).unwrap();
        assert_eq!(
            masked.text,
            "a \u{E000}\u{E001}\u{E001}\u{E001}\u{E001}\u{E001}\u{E001} b\n\
             \u{E002}\nc \u{E002}\n  \u{E003}\n"
        );
        assert_eq!(masked.restore(&masked.text).unwrap(), text);
    }

    #[test]
    fn the_mkdocs_config_sets_delimiters_and_rendering() {
        let config = "theme:\n  icon: !!python/name:material.x\nsite_url: !ENV [URL, x]\n\
                      plugins:\n  - search\n  - macros:\n      \
                      j2_variable_start_string: '[['\n      j2_variable_end_string: ']]'\n      \
                      render_by_default: false\n";
        let dialect = Flavor::from_mkdocs(config).unwrap().jinja.unwrap();
        assert!(!dialect.render_by_default);
        assert_eq!(tags("a [[ x ]] {{ y }}", &dialect), ["[[ x ]]"]);
        assert!(
            Flavor::from_mkdocs("plugins:\n  - search\n")
                .unwrap()
                .jinja
                .is_none()
        );
        assert!(
            Flavor::from_mkdocs("plugins:\n  macros: {}\n")
                .unwrap()
                .jinja
                .is_some()
        );
    }

    #[test]
    fn the_front_matter_sets_whether_a_page_renders() {
        let dialect = Dialect::default();
        assert!(dialect.renders(None));
        assert!(!dialect.renders(Some("render_macros: false\n")));
        assert_eq!(front_matter("---\na: 1\n---\nb\n"), (Some("a: 1\n"), 13));
    }
}
