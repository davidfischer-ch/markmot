//! Prose filled as late as possible up to the line width, a sentence or clause end (`.`, `?`, `!`
//! or `;`) within the last 20 characters of a line ending it, code spans and links never split.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

/// A sentence or clause end closer than this to the width ends the line.
const SENTENCE_ROOM: usize = 20;

/// An `attr_list` attribute list opening a text: `{ .class }`, `{: #id }`, `{key="a value"}`.
static ATTRIBUTE_LIST: LazyLock<Regex> = LazyLock::new(|| {
    let attribute = r#"(?:[#.][\w-]+|[\w-]+=(?:"[^"]*"|'[^']*'|[^\s"'{}]+))"#;
    let attributes = format!(r"^\{{:?[ \t]*{attribute}(?:[ \t]+{attribute})*[ \t]*\}}");
    Regex::new(&attributes).expect("a valid pattern")
});

/// Return `words`, the words of one logical line of prose, filled into lines of at most `width`
/// characters: the first behind `first`, the others behind `rest`. A word longer than the room
/// takes a line alone.
pub(crate) fn fill_words(words: Vec<String>, first: &str, rest: &str, width: usize) -> Vec<String> {
    let words = glue(words);
    let mut lines = Vec::new();
    let mut line = first.to_owned();
    let mut length = first.chars().count();
    let mut empty = true;
    for word in words {
        let word_length = word.chars().count();
        let room = width.saturating_sub(length);
        let ends_sentence = !empty && room < SENTENCE_ROOM && ends_clause(&line);
        if !empty && (length + 1 + word_length > width || ends_sentence) {
            lines.push(std::mem::take(&mut line));
            line.push_str(rest);
            length = rest.chars().count();
            empty = true;
        }
        if !empty {
            line.push(' ');
            length += 1;
        }
        line.push_str(&word);
        length += word_length;
        empty = false;
    }
    lines.push(line);
    lines
}

/// Abbreviations whose full stop ends no sentence.
const ABBREVIATIONS: [&str; 9] = [
    "approx.", "cf.", "etc.", "fig.", "incl.", "no.", "resp.", "st.", "vs.",
];

/// Return whether `line` ends on a sentence or clause end: `.`, `?`, `!` or `;`, before any
/// closing mark. A `.` closing an abbreviation (`e.g.`, `etc.`) or an ellipsis ends nothing; one
/// after a code span ends its sentence, whatever the span holds.
fn ends_clause(line: &str) -> bool {
    let word = line.rsplit(' ').next().unwrap_or(line);
    let word = word.trim_end_matches([')', '"', '\'', '*', '_', '»']);
    if word.ends_with([';', '?', '!']) {
        return true;
    }
    let Some(stem) = word.strip_suffix('.') else {
        return false;
    };
    if stem.ends_with('`') {
        return true;
    }
    let lowered = word
        .trim_start_matches(['(', '"', '«', '*', '_'])
        .to_lowercase();
    !stem.contains('.') && !ABBREVIATIONS.contains(&lowered.as_str())
}

/// Return whether `character` is a space a line may break at: the space and the tab. Any other, an
/// ideographic space (U+3000) or a no-break one among them, is part of the word around it.
pub(crate) fn is_break_space(character: char) -> bool {
    matches!(character, ' ' | '\t')
}

/// An inline HTML tag, as CommonMark reads one.
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    let value = r#"(?:"[^"]*"|'[^']*'|[^\s"'=<>`]+)"#;
    let attribute = format!(r"\s+[A-Za-z_:][\w.:-]*(?:\s*=\s*{value})?");
    let tag = format!(r"^</?[A-Za-z][A-Za-z0-9-]*(?:{attribute})*\s*/?>");
    Regex::new(&tag).expect("a valid pattern")
});

/// Return the length in bytes of the HTML tag or comment opening `text`, or `None` when it opens
/// none. `comments` turns false once no `-->` is left in the text, which no later call searches.
pub(crate) fn tag_length(text: &str, comments: &mut bool) -> Option<usize> {
    if text.starts_with("<!--") {
        if *comments {
            let end = text.find("-->").map(|start| start + 3);
            *comments = end.is_some();
            return end;
        }
        return None;
    }
    TAG.find(text).map(|found| found.end())
}

/// Split prose into words at the spaces a line may break at, a code span, a link, an `attr_list`
/// attribute list or an HTML tag counting as part of one word even where it holds spaces. All but
/// the link are kept as written, their spaces included; the spaces of a link outside its code spans
/// are kept as one space.
pub(crate) fn words(text: &str) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    // The byte offset of each character, and one past the last.
    let offsets: Vec<usize> = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain([text.len()])
        .collect();
    // Where a scan for the closing `$` of inline math, one or two of them, found none to the end.
    let mut math_unclosed = [usize::MAX; 2];
    let backticks = Backticks::new(&characters);
    let mut comments = true;
    let mut closers = None;
    let mut words = Vec::new();
    let mut word = String::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if is_break_space(character) {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            index += 1;
        } else if character == '`'
            && let Some(end) = backticks.span_end(index)
        {
            word.extend(&characters[index..end]);
            index = end;
        } else if character == '['
            && let Some(end) = link_end(
                &characters,
                closers.get_or_insert_with(|| Closers::new(&characters)),
                index,
            )
        {
            push_collapsed(&mut word, &characters[index..end]);
            index = end;
        } else if character == '$'
            && let Some(end) = math_end(&characters, index, &mut math_unclosed)
        {
            push_collapsed(&mut word, &characters[index..end]);
            index = end;
        } else if character == '{'
            && let Some(end) = attribute_list_end(text, &offsets, index)
        {
            word.extend(&characters[index..end]);
            index = end;
        } else if character == '<'
            && let Some(length) = tag_length(&text[offsets[index]..], &mut comments)
        {
            let end = offsets.partition_point(|&offset| offset < offsets[index] + length);
            word.extend(&characters[index..end]);
            index = end;
        } else {
            word.push(character);
            index += 1;
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Return whether `line`, its spaces aside, is only an `attr_list` attribute list.
pub(crate) fn is_attribute_list(line: &str) -> bool {
    let line = line.trim_matches(is_break_space);
    ATTRIBUTE_LIST
        .find(line)
        .is_some_and(|found| found.end() == line.len())
}

/// Return whether `line` has an `attr_list` attribute list somewhere.
pub(crate) fn holds_attribute_list(line: &str) -> bool {
    line.match_indices('{')
        .any(|(index, _)| ATTRIBUTE_LIST.is_match(&line[index..]))
}

/// Return the index past the `attr_list` attribute list opening at character `start` of `text`,
/// whose characters open at `offsets`, or `None` when the brace opens none.
fn attribute_list_end(text: &str, offsets: &[usize], start: usize) -> Option<usize> {
    let found = ATTRIBUTE_LIST.find(&text[offsets[start]..])?;
    let end = offsets[start] + found.end();
    Some(offsets.partition_point(|&offset| offset < end))
}

/// Push `characters` onto `word`, each run of spaces as one space, the code spans they hold kept as
/// written.
fn push_collapsed(word: &mut String, characters: &[char]) {
    let backticks = Backticks::new(characters);
    let mut previous_space = false;
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if character == '`'
            && let Some(end) = backticks.span_end(index)
        {
            word.extend(&characters[index..end]);
            previous_space = false;
            index = end;
            continue;
        }
        let space = is_break_space(character);
        if !(space && previous_space) {
            word.push(if space { ' ' } else { character });
        }
        previous_space = space;
        index += 1;
    }
}

/// Return, for each of `lines`, the lines of one paragraph, whether it opens inside a code span a
/// line above it opened, the lines read as joined by a space, as the fill joins them.
pub(crate) fn lines_opening_in_code_span(lines: &[&str]) -> Vec<bool> {
    let characters: Vec<char> = lines.join("\n").chars().collect();
    let mut starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for line in lines {
        starts.push(at);
        at += line.chars().count() + 1;
    }
    let backticks = Backticks::new(&characters);
    let mut opening_in_span = vec![false; lines.len()];
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == '\\' {
            index += 2;
        } else if characters[index] == '`' {
            let Some(end) = backticks.span_end(index) else {
                index = backticks.run_end(index);
                continue;
            };
            let first = starts.partition_point(|&start| start <= index);
            let last = starts.partition_point(|&start| start < end);
            opening_in_span[first..last.max(first)].fill(true);
            index = end;
        } else {
            index += 1;
        }
    }
    opening_in_span
}

/// Return whether `line` is one code span and nothing else.
pub(crate) fn is_code_span(line: &str) -> bool {
    matches!(code_spans(line).as_slice(), [span] if span == line)
}

/// Return the text of each code span of `text`, its backticks included, as CommonMark pairs their
/// runs: a backslash escapes the character after it outside a span.
pub(crate) fn code_spans(text: &str) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    let backticks = Backticks::new(&characters);
    let mut spans = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == '\\' {
            index += 2;
        } else if characters[index] == '`' {
            let end = backticks.span_end(index);
            if let Some(end) = end {
                spans.push(characters[index..end].iter().collect());
            }
            index = end.unwrap_or_else(|| backticks.run_end(index));
        } else {
            index += 1;
        }
    }
    spans
}

/// Return the index past the inline math opening at `start`, as GitLab's `math_dollars` reads it:
/// `$…$` or `$$…$$`, the opening `$` before no space, the closing one after no space and before no
/// digit; `None` when the dollar opens none. `unclosed` holds, for one dollar and for two, where a
/// scan found no closing one to the end, which no later scan reads again.
pub(crate) fn math_end(
    characters: &[char],
    start: usize,
    unclosed: &mut [usize; 2],
) -> Option<usize> {
    let run = if characters.get(start + 1) == Some(&'$') {
        2
    } else {
        1
    };
    let first = *characters.get(start + run)?;
    if first.is_whitespace() || first == '$' {
        return None;
    }
    let from = start + run + 1;
    let mut index = from;
    while index < characters.len().min(unclosed[run - 1]) {
        if characters[index] == '$'
            && !characters[index - 1].is_whitespace()
            && characters[index - 1] != '\\'
        {
            let closing = characters[index..]
                .iter()
                .take_while(|&&character| character == '$')
                .count();
            let after = characters.get(index + run);
            if closing >= run && !after.is_some_and(char::is_ascii_digit) {
                return Some(index + run);
            }
        }
        index += 1;
    }
    unclosed[run - 1] = unclosed[run - 1].min(from);
    None
}

/// The runs of backticks of a text, read in one pass.
pub(crate) struct Backticks {
    /// The index each run starts at and the one past it, in order.
    runs: Vec<(usize, usize)>,
    /// The index past each run, in order, by the length of the run.
    ends: HashMap<usize, Vec<usize>>,
}

impl Backticks {
    /// Read the runs of `characters`.
    pub(crate) fn new(characters: &[char]) -> Self {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (index, _) in characters
            .iter()
            .enumerate()
            .filter(|&(_, &character)| character == '`')
        {
            match runs.last_mut() {
                Some((_, end)) if *end == index => *end += 1,
                _ => runs.push((index, index + 1)),
            }
        }
        let mut ends: HashMap<usize, Vec<usize>> = HashMap::new();
        for &(start, end) in &runs {
            ends.entry(end - start).or_default().push(end);
        }
        Self { runs, ends }
    }

    /// Return the index past the run holding the backtick at `start`.
    pub(crate) fn run_end(&self, start: usize) -> usize {
        let run = self.runs.partition_point(|&(_, end)| end <= start);
        self.runs.get(run).map_or(start, |&(_, end)| end)
    }

    /// Return the index past the code span the backticks from `start` to the end of their run open,
    /// or `None` when no later run has as many.
    pub(crate) fn span_end(&self, start: usize) -> Option<usize> {
        let end = self.run_end(start);
        let ends = self.ends.get(&(end - start))?;
        ends.get(ends.partition_point(|&closing| closing <= end))
            .copied()
    }
}

/// The closing brackets `link_end` reads, found in one pass over a text.
struct Closers {
    /// For each `[`, the `]` that closes it as a link text; `None` when none does, when an unclosed
    /// code span cuts it, and for one in a code span.
    text: Vec<Option<usize>>,
    /// For each `(` and `[`, the closer of its kind that balances it, escapes and code spans read
    /// as plain characters.
    target: Vec<Option<usize>>,
}

impl Closers {
    /// Match every bracket of `characters` with one stack per scan.
    fn new(characters: &[char]) -> Self {
        let mut text = vec![None; characters.len()];
        // Each `[` open, and whether an escape hides it from the brackets around it: it takes the
        // `]` that closes the one below it.
        let mut open: Vec<(usize, bool)> = Vec::new();
        let backticks = Backticks::new(characters);
        let mut index = 0;
        while index < characters.len() {
            match characters[index] {
                '\\' => {
                    index += 1;
                    if characters.get(index) == Some(&'[') {
                        open.push((index, true));
                    }
                }
                '`' => {
                    index = backticks.span_end(index).unwrap_or_else(|| {
                        open.clear();
                        backticks.run_end(index)
                    });
                    continue;
                }
                '[' => open.push((index, false)),
                ']' => {
                    while let Some((start, escaped)) = open.pop() {
                        text[start] = Some(index);
                        if !escaped {
                            break;
                        }
                    }
                }
                _ => {}
            }
            index += 1;
        }

        let mut target = vec![None; characters.len()];
        let (mut parentheses, mut brackets) = (Vec::new(), Vec::new());
        for (index, &character) in characters.iter().enumerate() {
            match character {
                '(' => parentheses.push(index),
                '[' => brackets.push(index),
                ')' | ']' => {
                    let stack = if character == ')' {
                        &mut parentheses
                    } else {
                        &mut brackets
                    };
                    if let Some(start) = stack.pop() {
                        target[start] = Some(index);
                    }
                }
                _ => {}
            }
        }
        Self { text, target }
    }
}

/// Return the index past the inline link or image opening at `start` (`[text](url)` or
/// `[text][ref]`), or `None` when it is not one.
fn link_end(characters: &[char], closers: &Closers, start: usize) -> Option<usize> {
    let close = closers.text[start]?;
    match characters.get(close + 1) {
        Some('(' | '[') => closers.target[close + 1].map(|end| end + 1),
        _ => None,
    }
}

/// The currency signs that stay on the line of the number before them.
const CURRENCIES: &str = "$€£¥¢₣₹₽₩₪₺₿";

/// The unit symbols that stay on the line of the number before them, a currency sign aside.
const UNITS: [&str; 25] = [
    "%", "‰", "°C", "°F", "ms", "s", "min", "h", "kB", "MB", "GB", "TB", "W", "kW", "Wh", "kWh",
    "MWh", "mm", "cm", "m", "km", "m²", "m³", "g", "kg",
];

/// Join the words no line may separate: an opening guillemet and the word after it, a closing
/// guillemet or a French double punctuation and the word before it, a word that would open a
/// block at a line's start (a list marker, a heading, a setext underline or thematic break, a
/// fence, a table row, a quote, HTML, an admonition or a content tab, a container, a description, a
/// definition, an abbreviation, a snippet, display math) and the word before it, and a number and
/// the unit or the group of three digits after it.
fn glue(words: Vec<String>) -> Vec<String> {
    let mut glued: Vec<String> = Vec::new();
    let mut join_next = false;
    for word in words {
        let after_number = glued
            .last()
            .is_some_and(|last| last.ends_with(|character: char| character.is_ascii_digit()));
        let join = join_next
            || (!glued.is_empty() && binds_back(&word))
            || (after_number && continues_number(&word));
        join_next = word.ends_with('«');
        match glued.last_mut() {
            Some(last) if join => {
                last.push(' ');
                last.push_str(&word);
            }
            _ => glued.push(word),
        }
    }
    glued
}

/// Return whether `word` stays on the line of the word before it: a word that would open a block at
/// a line's start, or a closing guillemet or French double punctuation.
fn binds_back(word: &str) -> bool {
    let first = word.chars().next().unwrap_or(' ');
    let rule = word
        .chars()
        .all(|character| matches!(character, '-' | '=' | '*' | '_'));
    rule || matches!(word, "+" | ":" | ";" | "!" | "?" | "$$")
        || word.starts_with("===")
        || SNIPPET_MARKER.is_match(word)
        || ABBREVIATION.is_match(word)
        || matches!(first, '»' | '#' | '|' | '>' | '<' | '{')
        || word.starts_with("```")
        || word.starts_with("~~~")
        || word.starts_with("!!!")
        || word.starts_with("???")
        || word.starts_with(":::")
        || word.starts_with("///")
        || definition_label(word)
        || ordered_marker(word)
}

/// A `pymdownx.snippets` marker, its `;` escape included: `--8<--`, `;--8<--`.
static SNIPPET_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^;*-+8<-+$").expect("a valid pattern"));

/// A line `pymdownx.snippets` reads as an inclusion: `--8<-- "file.md"`, `--8<--` alone, either
/// escaped with `;`.
pub(crate) static SNIPPET_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^;*-+8<-+(?:[ \t]|$)").expect("a valid pattern"));

/// An `abbr` definition's label opening a line: `*[HTML]:`, `*[HTML] :`.
pub(crate) static ABBREVIATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\*\[[^\]]+\] ?:").expect("a valid pattern"));

/// Return whether `word` opens a link or footnote definition at a line's start: `[x]:` or `[^x]:`.
fn definition_label(word: &str) -> bool {
    word.starts_with('[')
        && word
            .find("]:")
            .is_some_and(|end| end > 1 && !word[1..end].contains(['[', ']']))
}

/// Return whether `word`, closing punctuation aside, continues the number before it: a unit symbol,
/// a currency sign or a group of exactly three digits.
fn continues_number(word: &str) -> bool {
    let core = word.trim_end_matches([',', '.', ';', ':', '!', '?', ')', ']', '»', '"', '\'', '*']);
    let currency = core.chars().count() == 1 && CURRENCIES.contains(core);
    let group = core.len() == 3 && core.chars().all(|character| character.is_ascii_digit());
    currency || group || UNITS.contains(&core)
}

/// Return whether `word` reads as an ordered list marker: digits, then `.` or `)`.
fn ordered_marker(word: &str) -> bool {
    let digits = word.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && matches!(&word[digits..], "." | ")")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_keep_a_code_span_and_a_link_whole() {
        assert_eq!(
            words("a `b c`, [d e](f g) h"),
            ["a", "`b c`,", "[d e](f g)", "h"]
        );
    }

    #[test]
    fn words_keep_an_html_tag_and_a_comment_whole() {
        assert_eq!(
            words("a <b c=\"d  e\" f>g h</b> <!-- i  j --> k <!-- l m"),
            [
                "a",
                "<b c=\"d  e\" f>g",
                "h</b>",
                "<!-- i  j -->",
                "k",
                "<!--",
                "l",
                "m"
            ]
        );
        assert_eq!(words("1 <2 and 3> 2"), ["1", "<2", "and", "3>", "2"]);
    }

    #[test]
    fn words_keep_the_spaces_of_a_code_span() {
        assert_eq!(
            words("a `b  c` [d  `e  f`](g)"),
            ["a", "`b  c`", "[d `e  f`](g)"]
        );
    }

    #[test]
    fn a_code_span_closes_on_a_run_of_its_own_length() {
        assert_eq!(code_spans("a `b` c ``d ` e`` f"), ["`b`", "``d ` e``"]);
        assert_eq!(code_spans("a ``b` c"), Vec::<String>::new());
        assert!(is_code_span("``d ` e``"));
        assert!(!is_code_span("`b` c"));
        assert!(!is_code_span("`b` `c`"));
    }

    #[test]
    fn glue_keeps_a_number_with_its_unit_or_its_next_group() {
        let glued = glue(words("18 000 kWh, 19 °C, 18.5 °C. 10 %) 5 €"));
        assert_eq!(glued, ["18 000 kWh,", "19 °C,", "18.5 °C.", "10 %)", "5 €"]);
        let apart = glue(words("12 rooms 18 0000"));
        assert_eq!(apart, ["12", "rooms", "18", "0000"]);
    }

    #[test]
    fn an_abbreviation_or_an_ellipsis_ends_no_sentence() {
        assert!(ends_clause("a sentence."));
        assert!(ends_clause("a clause;"));
        assert!(ends_clause("(a quote.)"));
        assert!(!ends_clause("as in e.g."));
        assert!(!ends_clause("and so on, etc."));
        assert!(!ends_clause("then..."));
    }

    #[test]
    fn a_question_or_an_exclamation_ends_a_sentence_and_a_colon_nothing() {
        assert!(ends_clause("a question?"));
        assert!(ends_clause("une question ?"));
        assert!(ends_clause("**an exclamation!**"));
        assert!(!ends_clause("a label:"));
    }

    #[test]
    fn words_keep_an_attribute_list_whole_and_as_written() {
        assert_eq!(
            words("[a](b){ .c  d=\"e f\" } g {not a list}"),
            ["[a](b){ .c  d=\"e f\" }", "g", "{not", "a", "list}"]
        );
    }

    #[test]
    fn a_line_of_an_attribute_list_alone_is_one() {
        assert!(is_attribute_list("{ .annotate }"));
        assert!(is_attribute_list("   {: #intro .lead }  "));
        assert!(is_attribute_list("{#intro .lead data-level=2}"));
        assert!(!is_attribute_list("{ .annotate } and more"));
        assert!(!is_attribute_list("text { .annotate }"));
        assert!(!is_attribute_list("{not a list}"));
    }

    #[test]
    fn inline_math_is_one_word_and_a_price_is_none() {
        assert_eq!(words("a $x + y$ b"), ["a", "$x + y$", "b"]);
        assert_eq!(words("a $$x + y$$ b"), ["a", "$$x + y$$", "b"]);
        assert_eq!(words("costs $5 and $10"), ["costs", "$5", "and", "$10"]);
    }

    #[test]
    fn a_definition_label_binds_back() {
        assert!(binds_back("[^1]:"));
        assert!(binds_back("[name]:"));
        assert!(binds_back("!!!"));
        assert!(!binds_back("[link](x)"));
    }

    #[test]
    fn an_unclosed_backtick_is_a_plain_character() {
        assert_eq!(words("a ` b"), ["a", "`", "b"]);
    }

    #[test]
    fn glue_keeps_guillemets_and_markers_with_their_neighbours() {
        let glued = glue(words("« a » b * c 1. d (« e » f) g <h>"));
        assert_eq!(
            glued,
            ["« a »", "b *", "c 1.", "d", "(« e »", "f)", "g <h>"]
        );
    }

    #[test]
    fn a_tab_marker_or_a_snippet_marker_binds_back() {
        for word in [
            "===", "===+", "===!", "===+!", "===!+", "--8<--", ";--8<--", "-8<-",
        ] {
            assert!(binds_back(word), "{word}");
        }
        assert!(binds_back("*[HTML]:"));
        assert!(!binds_back("8<"));
    }
}
