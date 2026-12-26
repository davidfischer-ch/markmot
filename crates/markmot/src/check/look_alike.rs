//! The letters of another alphabet that imitate a Latin one in the address of a link.

use super::Report;
use super::anchors::decoded;
use super::catalog::Id;
use super::page::Page;

/// The Cyrillic letters drawn as a Latin one, each before that one.
const CYRILLIC: &str = "аaеeоoрpсcуyхxіiјjѕsԁdһhԛqԝwӏlАAВBЕEКKМMНHОOРPСCТTХXІIЈJЅSУY";
/// The Greek letters drawn as a Latin one, each before that one.
const GREEK: &str = "οoΑAΒBΕEΖZΗHΙIΚKΜMΝNΟOΡPΤTΥYΧX";

/// Where a word is in an address.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// In the name of the website.
    Domain,
    /// After it.
    Path,
}

/// A letter that imitates a Latin one.
pub(super) struct LookAlike {
    /// The letter.
    letter: char,
    /// Its alphabet.
    alphabet: &'static str,
    /// The Latin letter it is drawn as.
    latin: char,
}

impl LookAlike {
    /// Return what is wrong with the address holding it, and what to do about it.
    pub(super) fn described(&self) -> (String, String) {
        let Self {
            letter,
            alphabet,
            latin,
        } = self;
        (
            format!(
                "the address has the {alphabet} letter {letter} (U+{:04X}), which looks like the \
                 Latin {latin}",
                u32::from(*letter)
            ),
            format!("write the Latin {latin}, or copy the address again from a page you trust"),
        )
    }
}

/// Check the addresses of the links of `page` that lead to a website.
pub(super) fn check(page: &Page, report: &mut Report) {
    for link in &page.links {
        if page.holds_jinja(link.span.clone()) {
            continue;
        }
        let address = decoded(&link.address);
        let Some((_, rest)) = address.split_once("//") else {
            continue;
        };
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let (domain, path) = rest.split_once('/').unwrap_or((rest, ""));
        let found = domain
            .split(is_no_letter)
            .find_map(|word| in_word(word, Place::Domain));
        if let Some(found) = found.or_else(|| in_path(path)) {
            let (message, fix) = found.described();
            report.add(Id::LookAlike, link.span.start, message, fix);
        }
    }
}

/// Return the first letter of `path` that imitates a Latin one in a word of Latin letters.
pub(super) fn in_path(path: &str) -> Option<LookAlike> {
    path.split(is_no_letter)
        .find_map(|word| in_word(word, Place::Path))
}

/// Return whether `character` ends a word.
fn is_no_letter(character: char) -> bool {
    !character.is_alphabetic()
}

/// Return the first letter of `word` that imitates a Latin one, every other letter being Latin. In
/// a domain, one Latin letter is enough: no registry sells a name of two alphabets. Elsewhere, most
/// of the letters are Latin, and an ending put after an acronym is left alone.
fn in_word(word: &str, place: Place) -> Option<LookAlike> {
    if word.is_ascii() {
        return None;
    }
    let (mut latin, mut imitated) = (0, 0);
    let mut first = None;
    for character in word.chars() {
        if character.is_ascii() || matches!(character, '\u{c0}'..='\u{24f}') {
            latin += 1;
        } else {
            let found = look_alike(character)?;
            first.get_or_insert(found);
            imitated += 1;
        }
    }
    let ending = word.trim_start_matches(|letter: char| letter.is_ascii_uppercase());
    let declined = ending.chars().all(|letter| !letter.is_ascii()) && ending.len() < word.len();
    first.filter(|_| latin > 0 && (place == Place::Domain || (latin > imitated && !declined)))
}

/// Return what `letter` imitates, `None` when it imitates no Latin letter.
fn look_alike(letter: char) -> Option<LookAlike> {
    [("Cyrillic", CYRILLIC), ("Greek", GREEK)]
        .into_iter()
        .find_map(|(alphabet, pairs)| {
            let mut letters = pairs.chars();
            while let (Some(known), Some(latin)) = (letters.next(), letters.next()) {
                if known == letter {
                    return Some(LookAlike {
                        letter,
                        alphabet,
                        latin,
                    });
                }
            }
            None
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_letter_stands_before_the_latin_one_it_is_drawn_as() {
        for pairs in [CYRILLIC, GREEK] {
            let letters: Vec<char> = pairs.chars().collect();
            for pair in letters.chunks(2) {
                assert!(!pair[0].is_ascii() && pair[1].is_ascii(), "{pair:?}");
            }
        }
    }

    #[test]
    fn a_word_of_one_alphabet_imitates_nothing() {
        for (word, place, expected) in [
            ("аpple", Place::Domain, true),
            ("paypаl", Place::Path, true),
            ("аррӏе", Place::Domain, false),
            ("яндекс", Place::Domain, false),
            ("café", Place::Domain, false),
            ("αtest", Place::Domain, false),
            ("PDFа", Place::Path, false),
            ("Советc", Place::Path, false),
            ("cовет", Place::Path, false),
        ] {
            assert_eq!(in_word(word, place).is_some(), expected, "{word}");
        }
    }
}
