//! The settings of the checks that find nothing without them.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use super::Checks;
use super::anchors::without_attributes;
use super::catalog::Id;
use super::page::Page;
use super::source::label;
use super::words::Phrases;
use crate::Flavor;
use crate::paths::{inside, joined};

/// The name of an element: an HTML one, or one with a `-` that a site makes.
static ELEMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9-]*$").expect("a valid pattern"));

/// The settings of the checks, `None` for a check without.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Settings {
    /// The folder of the settings file, from the root of the repository.
    folder: String,
    /// The elements that raw HTML may have, in lower case.
    pub(super) elements: Option<BTreeSet<String>>,
    /// The headings each folder or page must have, by its path from `folder`.
    headings: Option<BTreeMap<String, Vec<Required>>>,
    /// The names with one spelling.
    pub(super) names: Option<Phrases>,
    /// The words no page may have.
    pub(super) words: Option<Phrases>,
    /// The folders whose pages do not link to each other, by their paths from `folder`.
    apart: Option<BTreeSet<String>>,
}

impl Settings {
    /// Return whether they hold what the check `id` needs, `true` for one that needs nothing.
    pub(super) fn has(&self, id: Id) -> bool {
        let given = [
            (Id::HtmlElement, self.elements.is_some()),
            (Id::PageHeadings, self.headings.is_some()),
            (Id::NameSpelling, self.names.is_some()),
            (Id::WordForbidden, self.words.is_some()),
            (Id::FolderLink, self.apart.is_some()),
        ];
        given
            .into_iter()
            .all(|(needing, given)| needing != id || given)
    }

    /// Return the headings the page at `path`, from the root of the repository, must have: those of
    /// the longest path that holds it.
    pub(super) fn headings_of(&self, path: &str) -> &[Required] {
        let headings = self.headings.as_ref();
        let own = inside(path, &self.folder)
            .zip(headings)
            .and_then(|(path, headings)| {
                let holding = headings
                    .iter()
                    .filter(|(place, _)| inside(path, place).is_some());
                holding.max_by_key(|(place, _)| place.len())
            });
        own.map_or(&[], |(_, required)| required)
    }

    /// Return the folder of those to keep apart that holds `path`, both from the root of the
    /// repository; the longest one when several do.
    pub(super) fn apart_of(&self, path: &str) -> Option<String> {
        let path = inside(path, &self.folder)?;
        let folders = self.apart.iter().flatten();
        let own = folders.filter(|folder| inside(path, folder).is_some());
        joined(&self.folder, own.max_by_key(|folder| folder.len())?)
    }
}

/// A heading a page must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Required {
    /// Its level, from 1.
    pub(super) level: usize,
    /// Its text, as a page shows it.
    pub(super) text: String,
    /// The same as the settings write it, with its `#`.
    typed: String,
}

impl fmt::Display for Required {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.typed)
    }
}

/// A setting that a check does not take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrongSetting {
    /// The place of the wrong value in the list given, counted from 0, `None` when the whole
    /// setting is wrong.
    index: Option<usize>,
    /// What is wrong, and what to write.
    message: String,
}

impl WrongSetting {
    /// Return the error of a setting wrong as a whole.
    fn whole(message: String) -> Self {
        Self {
            index: None,
            message,
        }
    }

    /// Return the place of the wrong value in the list given, counted from 0, `None` when the whole
    /// setting is wrong.
    #[must_use]
    pub fn index(&self) -> Option<usize> {
        self.index
    }
}

impl fmt::Display for WrongSetting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for WrongSetting {}

/// The settings of the checks that find nothing without them. Each one turns its check on, unless
/// [`Checks::disable`] names it.
impl Checks {
    /// Return the checks with `html-element` reporting every element of raw HTML but those of
    /// `names`.
    ///
    /// ```
    /// use markmot::{Checks, Flavor, check};
    ///
    /// let checks = Checks::default().allow_elements(&["br"])?;
    /// let found = check("a<br>b <u>c</u>\n", &checks, &Flavor::default());
    /// assert_eq!(found.len(), 1);
    /// assert_eq!(found[0].message, "the HTML element <u> is not allowed in the settings");
    /// # Ok::<(), markmot::WrongSetting>(())
    /// ```
    ///
    /// # Errors
    ///
    /// A text that is no name of an element, such as `<br>`.
    pub fn allow_elements(self, names: &[impl AsRef<str>]) -> Result<Self, WrongSetting> {
        let names = each(names, |name| {
            let known = ELEMENT.is_match(name);
            known.then(|| name.to_ascii_lowercase()).ok_or_else(|| {
                format!("\"{name}\" is no name of an element; write it alone, such as \"br\"")
            })
        })?;
        Ok(self.set(|settings| settings.elements = Some(names.into_iter().collect())))
    }

    /// Return the checks with `page-headings` reporting the pages of `place` that do not have the
    /// `headings`, in this order. `place` is a folder or a page, from the folder that
    /// [`Checks::in_folder`] gives. Only a [`Repository`](crate::Repository) checks them: a text
    /// alone has no place.
    ///
    /// # Errors
    ///
    /// A path that is absolute, that leaves the folder or that already has its headings, or a
    /// heading without its `#`.
    pub fn require_headings(
        self,
        place: &str,
        headings: &[impl AsRef<str>],
    ) -> Result<Self, WrongSetting> {
        let path = path_of(place).map_err(WrongSetting::whole)?;
        let headings = each(headings, |heading| {
            required(heading).ok_or_else(|| {
                format!("\"{heading}\" is no heading; write it with its #, such as \"## Prices\"")
            })
        })?;
        let known = self.settings.headings.as_ref();
        if known.is_some_and(|known| known.contains_key(&path)) {
            let message = format!("the headings of \"{place}\" are already set; write them once");
            return Err(WrongSetting::whole(message));
        }
        Ok(self.set(|settings| {
            let all = settings.headings.get_or_insert_default();
            all.insert(path, headings);
        }))
    }

    /// Return the checks with `name-spelling` reporting each of `names` written with other
    /// capitals.
    ///
    /// # Errors
    ///
    /// A name without a letter, or on several lines.
    pub fn spell_names(self, names: &[impl AsRef<str>]) -> Result<Self, WrongSetting> {
        let names = each(names, phrase)?;
        Ok(self.set(|settings| settings.names = Some(Phrases::of(names))))
    }

    /// Return the checks with `word-forbidden` reporting each of `words`, whatever its capitals.
    /// One may be several words.
    ///
    /// # Errors
    ///
    /// A word without a letter, or on several lines.
    pub fn forbid_words(self, words: &[impl AsRef<str>]) -> Result<Self, WrongSetting> {
        let words = each(words, phrase)?;
        Ok(self.set(|settings| settings.words = Some(Phrases::of(words))))
    }

    /// Return the checks with `folder-link` reporting each link from a page of one of `folders` to
    /// a page of another one. Each is a path from the folder that [`Checks::in_folder`] gives. Only
    /// a [`Repository`](crate::Repository) checks them: a text alone has no place.
    ///
    /// # Errors
    ///
    /// A single folder, or a path that is absolute or leaves the folder.
    pub fn keep_apart(self, folders: &[impl AsRef<str>]) -> Result<Self, WrongSetting> {
        let folders: BTreeSet<String> = each(folders, path_of)?.into_iter().collect();
        if folders.len() == 1 {
            let message = "folders needs two folders or more".to_owned();
            return Err(WrongSetting::whole(message));
        }
        Ok(self.set(|settings| settings.apart = Some(folders)))
    }

    /// Return the checks with their settings read in `folder`, a path from the root of the
    /// repository: the paths they hold start there. It is the root itself until this is called.
    #[must_use]
    pub fn in_folder(self, folder: &str) -> Self {
        if self.settings.folder == folder {
            return self;
        }
        self.set(|settings| folder.clone_into(&mut settings.folder))
    }

    /// Return the checks with their settings as `change` leaves them.
    fn set(mut self, change: impl FnOnce(&mut Settings)) -> Self {
        change(Arc::make_mut(&mut self.settings));
        self
    }
}

/// Return what `read` makes of each of `values`, or the error of the first one it does not take.
fn each<T>(
    values: &[impl AsRef<str>],
    read: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<T>, WrongSetting> {
    let values = values.iter().enumerate();
    let read = values.map(|(index, value)| {
        read(value.as_ref()).map_err(|message| WrongSetting {
            index: Some(index),
            message,
        })
    });
    read.collect()
}

/// Return the heading that `typed` is in a page, `None` when it is no heading, or one without text.
fn required(typed: &str) -> Option<Required> {
    let flavor = Flavor::default();
    let page = Page::of(typed, &flavor);
    let [heading] = &page.headings[..] else {
        return None;
    };
    let text = without_attributes(&heading.text).trim();
    let alone = !typed.contains('\n') && heading.top && !text.is_empty();
    alone.then(|| Required {
        level: heading.level,
        text: text.to_owned(),
        typed: typed.trim().to_owned(),
    })
}

/// Return `text` with one space between its words, or why it cannot be looked for.
fn phrase(text: &str) -> Result<String, String> {
    if text.contains('\n') || !text.contains(char::is_alphanumeric) {
        return Err(format!("\"{}\" is no word", text.escape_debug()));
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    Ok(words.join(" "))
}

/// Return the path `written` of a setting without its `.` and its `/` at the end, or why it is not
/// one.
fn path_of(written: &str) -> Result<String, String> {
    let parts = written.split('/').any(|part| part == "..");
    let path = joined("", written).filter(|_| !parts && !written.starts_with('/'));
    path.filter(|_| !written.is_empty() && !written.contains('\\'))
        .ok_or_else(|| {
            format!(
                "\"{written}\" is no path from the folder of the settings; write one such as \
                 \"docs/guide\", with / and without .."
            )
        })
}

/// Return whether two headings have the same text, whatever their capitals and their spaces.
pub(super) fn is_same_text(one: &str, other: &str) -> bool {
    label(one) == label(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_value_is_an_error_with_its_place() {
        let checks = Checks::default;
        for (error, index, message) in [
            (
                checks().allow_elements(&["br", "<b>"]).unwrap_err(),
                Some(1),
                "\"<b>\" is no name of an element; write it alone, such as \"br\"",
            ),
            (
                checks().require_headings("a", &["Prices"]).unwrap_err(),
                Some(0),
                "\"Prices\" is no heading; write it with its #, such as \"## Prices\"",
            ),
            (
                checks().spell_names(&["a", " "]).unwrap_err(),
                Some(1),
                "\" \" is no word",
            ),
            (
                checks().forbid_words(&["a\nb"]).unwrap_err(),
                Some(0),
                "\"a\\nb\" is no word",
            ),
            (
                checks().keep_apart(&["a/", "./a"]).unwrap_err(),
                None,
                "folders needs two folders or more",
            ),
            (
                checks()
                    .require_headings("docs", &["# A"])
                    .and_then(|checks| checks.require_headings("docs/", &["# B"]))
                    .unwrap_err(),
                None,
                "the headings of \"docs/\" are already set; write them once",
            ),
            (
                checks()
                    .require_headings("a", &["# A `b`", "# { #c }"])
                    .unwrap_err(),
                Some(1),
                "\"# { #c }\" is no heading; write it with its #, such as \"## Prices\"",
            ),
        ] {
            assert_eq!(
                (error.index(), error.to_string().as_str()),
                (index, message)
            );
        }
        for path in ["", "/a", "../a", "a/../b", "a\\b"] {
            let error = checks().require_headings(path, &["# A"]).unwrap_err();
            assert_eq!(error.index(), None, "{path}");
            assert!(error.to_string().contains("is no path"), "{path}: {error}");
        }
    }

    #[test]
    fn the_headings_of_a_page_are_those_of_the_nearest_place() {
        let checks = Checks::default()
            .require_headings(".", &["# All"])
            .and_then(|checks| checks.require_headings("guide/", &["# Guide"]))
            .and_then(|checks| checks.require_headings("guide/a.md", &[""; 0]))
            .unwrap()
            .in_folder("docs");
        let headings = |path: &str| {
            let required = checks.settings.headings_of(path);
            required.iter().map(Required::to_string).collect::<Vec<_>>()
        };
        assert_eq!(headings("docs/index.md"), ["# All"]);
        assert_eq!(headings("docs/guide/b.md"), ["# Guide"]);
        assert_eq!(headings("docs/guidelines.md"), ["# All"]);
        assert_eq!(headings("docs/guide/a.md"), [""; 0]);
        assert_eq!(headings("README.md"), [""; 0]);
    }
}
