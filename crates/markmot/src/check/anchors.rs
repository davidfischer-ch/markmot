//! The anchors of a page: those GitHub, GitLab and Python-Markdown's `toc` make of its headings,
//! and those it sets itself.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use comrak::Anchorizer;
use regex::Regex;

use super::page::{Heading, Page, without_entities};
use super::source::HIDDEN;

/// An anchor the page sets: `{ #name }` of `attr_list`, the attribute `id` or `name` of a tag, the
/// `id:` of a block of `pymdownx.blocks`, or `(name)=` alone on its line.
static SET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?im)\{:?[^{}\n]*?#([^\s{}]+)|\b(?:id|name)\s*[=:]\s*["']?([^\s"'<>{}]+)|^\(([^()\s]+)\)=\s*$"#,
    )
    .expect("a valid pattern")
});
/// A line opening on `#`, which is a heading to one renderer at least, or the title of a content
/// tab: its text.
static TITLE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^[ \t>]*(?:#{1,6}(.+)|===[!+]* +"(.*)" *)$"#).expect("a valid pattern")
});
/// The short name of an emoji or of an icon: one renderer at least leaves it out of the anchor.
static SHORT_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r":[\w+-]+:").expect("a valid pattern"));
/// A line of a file on GitHub, or several.
static CODE_LINES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^L[0-9]+(?:C[0-9]+)?(?:-L?[0-9]+(?:C[0-9]+)?)?$").expect("a valid pattern")
});
/// The attribute list a heading ends on.
static ATTRIBUTES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*\{:?[^{}]*\}\s*$").expect("a valid pattern"));
/// The bytes of the longest heading whose content tabs are read.
const LONGEST: usize = 1000;
/// The anchors of a footnote and of its reference, a number or a label after each.
const FOOTNOTES: [&str; 4] = ["fn:", "fnref:", "fn-", "fnref-"];
/// The Latin letters with an accent, by the letter Python-Markdown makes of each.
#[rustfmt::skip]
const ACCENTS: [(char, &str); 25] = [
    ('a', "àáâãäåāăą"), ('c', "çćĉċč"), ('d', "ď"), ('e', "èéêëēĕėęě"), ('g', "ĝğġģ"), ('h', "ĥ"),
    ('i', "ìíîïĩīĭį"), ('j', "ĵ"), ('k', "ķ"), ('l', "ĺļľ"), ('n', "ñńņň"), ('o', "òóôõöōŏőơ"),
    ('r', "ŕŗř"), ('s', "śŝşšș"), ('t', "ţťț"), ('u', "ùúûüũūŭůűųư"), ('w', "ŵ"), ('y', "ýÿŷ"),
    ('z', "źżž"), ('1', "¹"), ('2', "²"), ('3', "³"),
    // The letters it leaves out.
    ('\0', "æœøßđħłŧıþð"), ('-', "\u{a0}\u{202f}"), ('.', "·…"),
];

/// The anchors of a page.
#[derive(Debug)]
pub(super) struct Anchors {
    /// Every anchor known.
    known: HashSet<String>,
    /// The same in lower case.
    lowered: HashSet<String>,
    /// The anchors several headings give, without the numbers at their ends: the renderers add a
    /// number to each, in ways of their own.
    repeated: HashSet<String>,
    /// The anchor to write for the first heading of each text, by the letters and the digits of
    /// each anchor it gives.
    letters: HashMap<String, String>,
    /// The letters and the digits of each heading with those of a content tab under it: the site
    /// may make one anchor of both.
    tabs: HashSet<String>,
    /// Whether a heading gives an anchor that cannot be told.
    unsure: bool,
    /// Whether the site makes anchors in a way of its own: only letters and digits compare.
    own: bool,
    /// Whether an anchor in capitals is another one: MkDocs distinguishes them, and GitHub does
    /// not.
    case: bool,
    /// The offsets of the headings with no anchor of their own, by the anchor to write for the
    /// first of them.
    shared: HashMap<String, Vec<usize>>,
    /// The anchors the page sets itself.
    set: HashSet<String>,
}

/// A heading whose anchor an earlier heading has too.
pub(super) struct Repeated {
    /// The anchor both texts give.
    pub(super) anchor: String,
    /// The offset of the first heading, the one the anchor leads to.
    pub(super) first: usize,
    /// The anchor of the heading itself, with its number.
    pub(super) own: String,
}

impl Anchors {
    /// Return the anchors of `page`.
    pub(super) fn of(page: &Page) -> Self {
        let mut anchors = Self {
            known: HashSet::new(),
            lowered: HashSet::new(),
            repeated: HashSet::new(),
            letters: HashMap::new(),
            tabs: HashSet::new(),
            unsure: false,
            own: page
                .flavor
                .site
                .as_ref()
                .is_some_and(|site| site.own_anchors),
            case: page.flavor.site.is_some(),
            shared: HashMap::new(),
            set: HashSet::new(),
        };
        for captures in SET.captures_iter(&page.source.text) {
            let set = (1..=3).find_map(|group| captures.get(group));
            let set = set.map(|set| settled(&without_entities(set.as_str())));
            anchors.set.extend(set);
        }
        // The anchors the headings read so far give.
        let mut given = anchors.set.clone();
        for heading in &page.headings {
            anchors.unsure |= heading.text.contains(char::from(HIDDEN));
            let mut made = Vec::new();
            for text in [&heading.text, &heading.described] {
                made.extend(anchors.made_of(without_attributes(text)));
                made.extend(anchors.made_of(text));
            }
            made.sort_unstable();
            made.dedup();
            let right = page.numbers(heading).then(|| anchors.right(heading));
            if let Some(right) = &right
                && !ATTRIBUTES.is_match(&heading.text)
            {
                let shared = anchors.shared.entry(right.clone()).or_default();
                shared.push(heading.offset);
            }
            for anchor in made {
                if let Some(right) = &right {
                    let entry = anchors.letters.entry(letters(&anchor));
                    entry.or_insert_with(|| right.clone());
                }
                if given.contains(&anchor) {
                    let unnumbered = unnumbered(&anchor);
                    if anchors.own {
                        anchors.repeated.insert(letters(unnumbered));
                    }
                    anchors.repeated.insert(unnumbered.to_owned());
                }
                given.insert(anchor);
            }
        }
        anchors.known = given;
        for range in &page.source.lines {
            let Some(captures) = TITLE_LINE.captures(&page.visible[range.clone()]) else {
                continue;
            };
            if let Some(tab) = captures.get(2) {
                let above = page
                    .headings
                    .partition_point(|above| above.offset < range.start);
                let heading = above.checked_sub(1).map(|index| &page.headings[index]);
                anchors.unsure |= heading.is_some_and(|heading| heading.text.len() > LONGEST);
                if let Some(heading) = heading.filter(|_| !anchors.unsure) {
                    // The icon of a tab is left out of its anchor.
                    let tab = tab.as_str();
                    for tab in [Cow::Borrowed(tab), SHORT_NAME.replace_all(tab, "")] {
                        let both = format!("{}{tab}", heading.text);
                        anchors.tabs.insert(letters(&both));
                    }
                }
            }
            let title = captures.get(1).or(captures.get(2));
            let title = title.map_or("", |title| title.as_str().trim_end_matches('#'));
            let made = anchors.made_of(title);
            anchors.known.extend(made);
        }
        anchors.lowered = anchors.known.iter().map(|set| set.to_lowercase()).collect();
        anchors
    }

    /// Return the anchor to write for `heading`, as long as no other one has its text.
    fn right(&self, heading: &Heading) -> String {
        let shown = without_attributes(&heading.text);
        if self.case {
            on_mkdocs(&SHORT_NAME.replace_all(shown, ""), &mut false)
        } else {
            shown_by_github(shown)
        }
    }

    /// Return the anchor that a link to `heading`, one of the page, writes; `None` when it cannot
    /// be told, or when the heading has none.
    pub(super) fn own(&self, heading: &Heading) -> Option<String> {
        if self.unsure || heading.text.contains(char::from(HIDDEN)) {
            return None;
        }
        // An attribute list may set it.
        let set = ATTRIBUTES.find(&heading.text).and_then(|list| {
            let mut words = list.as_str().split([' ', '{', '}', ':']);
            words.find_map(|word| word.strip_prefix('#'))
        });
        if let Some(set) = set {
            return Some(set.to_owned());
        }
        let own = self.repeated(heading).map(|repeated| repeated.own);
        let own = own.unwrap_or_else(|| self.right(heading));
        (!letters(&own).is_empty()).then_some(own)
    }

    /// Return the anchors of `heading`, one of the page, when an earlier heading has the same text;
    /// `None` when there is none, or when the anchors cannot be told.
    pub(super) fn repeated(&self, heading: &Heading) -> Option<Repeated> {
        let anchor = self.right(heading);
        let shared = self.shared.get(&anchor)?;
        let number = shared.binary_search(&heading.offset).ok()?;
        let separator = if self.case { '_' } else { '-' };
        let own = format!("{anchor}{separator}{number}");
        let taken = self.set.contains(&settled(&anchor))
            || self.known.contains(&settled(&own))
            || unnumbered(&anchor) != anchor;
        if self.unsure || self.own || number == 0 || taken {
            return None;
        }
        Some(Repeated {
            first: shared[0],
            anchor,
            own,
        })
    }

    /// Return the anchors the renderers make of a heading of text `text`, with and without its
    /// short names of emojis.
    fn made_of(&mut self, text: &str) -> Vec<String> {
        let mut made = self.made_of_plain(text);
        if let Cow::Owned(text) = SHORT_NAME.replace_all(text, "") {
            made.extend(self.made_of_plain(&text));
        }
        made
    }

    /// Return the anchors the renderers make of a heading of text `text`, its short names kept.
    fn made_of_plain(&mut self, text: &str) -> Vec<String> {
        let github = on_github(text);
        let gitlab = joined(&github);
        let digits = gitlab.chars().all(|character| character.is_ascii_digit());
        let numbered = digits.then(|| format!("anchor-{gitlab}"));
        let mkdocs = on_mkdocs(text, &mut self.unsure);
        let mut made = vec![github, gitlab, mkdocs];
        made.extend(numbered);
        made
    }

    /// Return whether one renderer at least gives the page the anchor `anchor`, as a link writes
    /// it, or whether this cannot be told. The link is on a page of the site when `on_site`.
    pub(super) fn holds(&self, anchor: &str, on_site: bool) -> bool {
        let case = self.case && on_site;
        let decoded = decoded(anchor);
        let written = decoded.strip_prefix("user-content-").unwrap_or(&decoded);
        // The top of the page, the README, the tabs and the lines of code of GitHub, a tab or an
        // annotation MkDocs numbers, a route of an application, an option or a tag of Material for
        // MkDocs.
        if self.unsure
            || matches!(written, "" | "top" | "toc" | "readme")
            || written.ends_with("-ov-file")
            || CODE_LINES.is_match(written)
            || written.starts_with(['_', '/', '!', ':', '+', HIDDEN.into()])
            || written.starts_with("tag:")
            || FOOTNOTES.iter().any(|prefix| written.starts_with(prefix))
        {
            return true;
        }
        // GitHub adds this prefix to an anchor the page sets, and a link goes without it.
        if self
            .known
            .contains(&settled(&format!("user-content-{written}")))
        {
            return true;
        }
        let mut anchor = settled(written);
        if !case {
            anchor = anchor.to_lowercase();
        }
        if self.known.contains(&anchor) || (!case && self.lowered.contains(&anchor)) {
            return true;
        }
        let spelled = letters(&anchor);
        if self.tabs.contains(&spelled) || (self.own && self.letters.contains_key(&spelled)) {
            return true;
        }
        let text = unnumbered(&anchor);
        self.repeated.contains(text) || (self.own && self.repeated.contains(&letters(text)))
    }

    /// Return the anchor of a heading whose letters are those of `anchor`.
    pub(super) fn closest(&self, anchor: &str) -> Option<&str> {
        let closest = self.letters.get(&letters(&decoded(anchor)))?;
        (!letters(closest).is_empty()).then_some(closest.as_str())
    }
}

/// Return `anchor` without the numbers at its end, each behind a `-` or a `_`.
fn unnumbered(anchor: &str) -> &str {
    let mut text = anchor;
    loop {
        let shorter = text.trim_end_matches(|last: char| last.is_ascii_digit());
        match shorter.strip_suffix(['-', '_']) {
            Some(rest) if shorter.len() < text.len() => text = rest,
            _ => return text,
        }
    }
}

/// Return the text of a heading without the attribute list it ends on.
pub(super) fn without_attributes(text: &str) -> &str {
    let end = ATTRIBUTES
        .find(text)
        .map_or(text.len(), |list| list.start());
    &text[..end]
}

/// Return the anchor GitHub makes of a heading of text `text`. That of `🎉 News` is `-news`.
fn shown_by_github(text: &str) -> String {
    Anchorizer::new().anchorize(text.trim())
}

/// Return the same anchor, as anchors compare.
fn on_github(text: &str) -> String {
    settled(&shown_by_github(text))
}

/// Return the anchor Python-Markdown makes of a heading of text `text`, its accents taken off, and
/// set `unsure` when a character of it cannot be told.
fn on_mkdocs(text: &str, unsure: &mut bool) -> String {
    let plain: String = text
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|character| {
            let known = plain(character);
            *unsure |= known.is_none();
            known.filter(|&plain| {
                plain.is_ascii_alphanumeric()
                    || plain.is_ascii_whitespace()
                    || matches!(plain, '_' | '-')
            })
        })
        .collect();
    joined(&plain.replace(|character: char| character.is_whitespace(), "-"))
}

/// Return the letters and the digits of `anchor`, in lower case.
pub(super) fn letters(anchor: &str) -> String {
    let kept = anchor
        .chars()
        .filter(|character| character.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}

/// Return `anchor` without what an emoji leaves of it: the marks that choose its look, and the `-`
/// at its ends.
fn settled(anchor: &str) -> String {
    let anchor = anchor.replace(['\u{fe0e}', '\u{fe0f}', '\u{200d}'], "");
    anchor.trim_matches('-').to_owned()
}

/// Return `anchor` with one `-` for several in a row, and none at its ends.
fn joined(anchor: &str) -> String {
    let parts: Vec<&str> = anchor.split('-').filter(|part| !part.is_empty()).collect();
    parts.join("-")
}

/// Return the ASCII character Python-Markdown makes of `character`, in lower case, `\0` when it
/// leaves it out; `None` when that is not known.
fn plain(character: char) -> Option<char> {
    if character.is_ascii() {
        return Some(character);
    }
    let accented = ACCENTS
        .iter()
        .find(|(_, accented)| accented.contains(character));
    match accented {
        Some((plain, _)) => Some(*plain),
        // A Latin letter of another table, or one of another width or shape.
        None if matches!(character, '\u{180}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}'
            | '\u{2070}'..='\u{209f}' | '\u{2100}'..='\u{218b}' | '\u{fb00}'..='\u{fb06}'
            | '\u{ff01}'..='\u{ff5e}') =>
        {
            None
        }
        None => Some('\0'),
    }
}

/// Return `anchor` with each `%C3%A9` read as the character it stands for, as written when it
/// stands for none.
pub(super) fn decoded(anchor: &str) -> String {
    let bytes = anchor.as_bytes();
    let mut read = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let code = (bytes[index] == b'%')
            .then(|| anchor.get(index + 1..index + 3))
            .flatten()
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        read.push(code.unwrap_or(bytes[index]));
        index += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(read).unwrap_or_else(|_| anchor.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_that_is_no_number_stays_as_written() {
        for (typed, expected) in [
            ("caf%C3%A9", "café"),
            ("100%+abc.md", "100%+abc.md"),
            ("100%", "100%"),
            ("%FF", "%FF"),
        ] {
            assert_eq!(decoded(typed), expected);
        }
    }

    #[test]
    fn the_numbers_at_the_end_of_an_anchor_are_left_out() {
        for (anchor, expected) in [
            ("foo-1-1", "foo"),
            ("step_2", "step"),
            ("2024", "2024"),
            ("foo1", "foo1"),
            ("foo-", "foo-"),
        ] {
            assert_eq!(unnumbered(anchor), expected);
        }
    }
}
