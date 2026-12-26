//! The words of a page that the settings name: a name with one spelling, a word to avoid.
//!
//! A word counts when it stands alone in the text a reader sees. In code, in an address, in the
//! name of a file or between quotation marks, it stands for something else than itself.

use std::collections::BTreeMap;
use std::ops::Range;

use super::Report;
use super::catalog::Id;
use super::links::Lists;
use super::page::Page;

/// The characters that make a longer name, a path or an address of the word beside them.
const JOINING: [char; 17] = [
    '_', '-', '/', '\\', '@', '#', '=', '$', '%', '&', '~', '+', '<', '\u{1a}', '\u{2010}',
    '\u{2011}', '\u{200d}',
];
/// The quotation marks a word may be between.
const QUOTES: [(char, char); 8] = [
    ('"', '"'),
    ('\'', '\''),
    ('“', '”'),
    ('„', '“'),
    ('‘', '’'),
    ('«', '»'),
    ('»', '«'),
    ('「', '」'),
];

/// Words to look for in a page, each of one word or more, as a tree of their characters: the time
/// to find them does not depend on their number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Phrases {
    /// The starts of the phrases, the empty one first.
    starts: Vec<Start>,
}

/// The first characters of some phrases.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Start {
    /// The index of the start with one character more, by this character as `folded` returns it.
    next: BTreeMap<char, usize>,
    /// The phrases that are this start and nothing more: they only differ by their capitals.
    whole: Vec<String>,
}

impl Phrases {
    /// Return the phrases `texts`, each with one space between its words.
    pub(super) fn of(texts: Vec<String>) -> Self {
        let mut starts = vec![Start::default()];
        for text in texts {
            let mut at = 0;
            for character in text.chars().map(folded) {
                let new = starts.len();
                at = *starts[at].next.entry(character).or_insert(new);
                if at == new {
                    starts.push(Start::default());
                }
            }
            starts[at].whole.push(text);
        }
        Self { starts }
    }

    /// Return the bytes of each phrase that stands alone in `text`, whatever its capitals, and the
    /// ways to write it: the longest one where several start.
    fn found_in(&self, text: &str) -> Vec<(Range<usize>, &[String])> {
        let mut found = Vec::new();
        let mut end = 0;
        for (start, _) in text.char_indices() {
            if start < end {
                continue;
            }
            let longest = self.starting(text, start).into_iter().rev();
            let mut alone = longest.filter(|(range, _)| stands_alone(text, range));
            if let Some((range, phrases)) = alone.next() {
                end = range.end;
                found.push((range, phrases));
            }
        }
        found
    }

    /// Return the same for the phrases that start at `start`, standing alone or not, the shortest
    /// one first. A space of a phrase is any run of spaces and line ends.
    fn starting(&self, text: &str, start: usize) -> Vec<(Range<usize>, &[String])> {
        let mut found = Vec::new();
        let mut at = &self.starts[0];
        let mut rest = &text[start..];
        while let Some(typed) = rest.chars().next() {
            let space = typed.is_whitespace();
            let Some(&next) = at.next.get(&if space { ' ' } else { folded(typed) }) else {
                break;
            };
            at = &self.starts[next];
            rest = if space {
                rest.trim_start()
            } else {
                &rest[typed.len_utf8()..]
            };
            if !at.whole.is_empty() {
                found.push((start..text.len() - rest.len(), at.whole.as_slice()));
            }
        }
        found
    }
}

/// Check that `page` spells the names of the settings as they do, and has none of the words they
/// forbid.
pub(super) fn check(page: &Page, report: &mut Report) {
    let checks = report.checks;
    let of = |id: Id| checks.runs(id, page.flavor);
    let settings = &checks.settings;
    let names = settings.names.as_ref().filter(|_| of(Id::NameSpelling));
    let words = settings.words.as_ref().filter(|_| of(Id::WordForbidden));
    if names.is_none() && words.is_none() {
        return;
    }
    let lists = Lists::of(page);
    for leaf in &page.leaves {
        let text = &page.words[leaf.clone()];
        for (range, names) in names.iter().flat_map(|names| names.found_in(text)) {
            let typed = &text[range.clone()];
            let offset = leaf.start + range.start;
            if names.iter().any(|name| is_written_as(name, typed))
                || is_in_capitals(text, &range)
                || lists.hold(page, offset)
            {
                continue;
            }
            let name = &names[0];
            report.add(
                Id::NameSpelling,
                offset,
                format!("{name} is written {} here", on_a_line(typed)),
                format!("write {name}, or put it between backticks if it is code"),
            );
        }
        for (range, forbidden) in words.iter().flat_map(|words| words.found_in(text)) {
            let offset = leaf.start + range.start;
            if !lists.hold(page, offset) {
                report.add(
                    Id::WordForbidden,
                    offset,
                    format!("\"{}\" is forbidden in the settings", forbidden[0]),
                    "write the sentence without it",
                );
            }
        }
    }
}

/// Return whether the words of `range` and the one before or after them are all in capitals in
/// `text`, as in a title.
fn is_in_capitals(text: &str, range: &Range<usize>) -> bool {
    let is_shown_so = |word: &str| {
        word.chars().filter(|letter| letter.is_uppercase()).count() > 1
            && !word.contains(char::is_lowercase)
    };
    let is_mark = |character: char| !character.is_alphanumeric();
    let before = text[..range.start].trim_end_matches(is_mark);
    let before = before.rsplit(is_mark).next();
    let after = text[range.end..].trim_start_matches(is_mark);
    let after = after.split(is_mark).next();
    is_shown_so(&text[range.clone()]) && before.into_iter().chain(after).any(is_shown_so)
}

/// Return `character` as two texts compare, whatever their capitals and their apostrophes.
fn folded(character: char) -> char {
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some('’'), None) => '\'',
        (Some(lower), None) => lower,
        _ => character,
    }
}

/// Return whether `typed` is `phrase`, but for its apostrophes and the length of its spaces.
fn is_written_as(phrase: &str, typed: &str) -> bool {
    let mut words = typed.split_whitespace();
    let same = |one: &str, other: &str| one.replace('’', "'") == other.replace('’', "'");
    phrase
        .split(' ')
        .all(|word| words.next().is_some_and(|typed| same(word, typed)))
        && words.next().is_none()
}

/// Return whether the bytes of `range` are a whole word, or several, of `text`: no part of a longer
/// word, of an address or of a name, and no word quoted.
fn stands_alone(text: &str, range: &Range<usize>) -> bool {
    let word = &text[range.clone()];
    let mut before = text[..range.start].chars().rev();
    let mut after = text[range.end..].chars();
    let (Some(first), Some(last)) = (word.chars().next(), word.chars().next_back()) else {
        return false;
    };
    let (left, right) = (before.next(), after.next());
    let quoted = |both: (char, char)| QUOTES.contains(&both);
    // French has a space inside its quotation marks.
    let spaced = text[..range.start].trim_end().chars().next_back();
    let spaced = spaced.zip(text[range.end..].trim_start().chars().next());
    let quoted = left.zip(right).is_some_and(quoted) || spaced == Some(('«', '»'));
    let opened = left.is_some_and(|left| {
        continues(first, left) || JOINING.contains(&left) || matches!(left, '.' | ':')
    });
    // `github.com`, `github:a` and `github()` go on, `github.` and `github:` end there.
    let goes_on = match right {
        Some('.' | ':') => after
            .next()
            .is_some_and(|next| next.is_alphanumeric() || next == ':'),
        Some(right) => continues(last, right) || JOINING.contains(&right) || right == '(',
        None => false,
    };
    !quoted && !opened && !goes_on
}

/// Return whether `beside`, next to `edge` at one end of a word, is a letter of the same word. A
/// language without spaces ends no word in a way that shows, and another script always does.
fn continues(edge: char, beside: char) -> bool {
    if matches!(beside, '\u{300}'..='\u{36f}') {
        return true;
    }
    beside.is_alphanumeric()
        && !is_spaceless(edge)
        && !is_spaceless(beside)
        && is_hangul(edge) == is_hangul(beside)
}

/// Return whether `character` is of a script that puts no space between its words.
pub(super) fn is_spaceless(character: char) -> bool {
    matches!(character, '\u{e00}'..='\u{eff}' | '\u{f00}'..='\u{109f}' | '\u{1780}'..='\u{17ff}'
        | '\u{2e80}'..='\u{312f}' | '\u{3190}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

/// Return whether `character` is a Korean letter.
fn is_hangul(character: char) -> bool {
    matches!(character, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}'
        | '\u{ac00}'..='\u{d7ff}')
}

/// Return `text` on one line.
fn on_a_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_is_found_where_it_stands_alone() {
        let phrases = ["GitHub", "GitHub Actions", "C++", "l'API", "白名单"];
        let phrases = Phrases::of(phrases.map(str::to_owned).to_vec());
        for (text, expected) in [
            ("On github, and GITHUB.", &["github", "GITHUB"][..]),
            ("github\n  actions run", &["github\n  actions"]),
            ("github actionsets", &["github"]),
            ("(github's) **github**: github:", &["github"; 3]),
            ("在github上 github를", &["github", "github"]),
            ("c++ and c+", &["c++"]),
            ("L’api", &["L’api"]),
            ("我的白名单在", &["白名单"]),
            (
                "github.com github.md a/github github/a @github #github",
                &[],
            ),
            ("mygithub github2 github_token github-cli a.github", &[]),
            ("\"github\" « github » “github”", &[]),
            (":github: github:a github() \u{1a}github", &[]),
        ] {
            let found = phrases.found_in(text).into_iter();
            let found: Vec<&str> = found.map(|(range, _)| &text[range]).collect();
            assert_eq!(found, expected, "{text}");
        }
        assert!(is_written_as("GitHub Actions", "GitHub\nActions"));
        assert!(!is_written_as("GitHub Actions", "Github Actions"));
    }
}
