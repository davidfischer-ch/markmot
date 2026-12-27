//! The mistakes of a page: what is most likely not what its author meant.
//!
//! A check reports nothing when it is not sure. Nothing is reported in code, in the front matter
//! nor in a Jinja tag.

use std::error::Error;
use std::fmt;
#[cfg(feature = "cli")]
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

pub use catalog::{ByDefault, CHECKS, Check};
pub use repository::{Files, Repository};
pub use settings::WrongSetting;

use crate::Flavor;
use catalog::{COUNT, Id};
use page::Page;
use settings::Settings;

mod anchors;
mod blocks;
mod catalog;
mod contents;
mod files;
mod folders;
mod headings;
mod ignore;
mod links;
mod look_alike;
mod mkdocs;
mod nav;
mod page;
mod repository;
mod settings;
mod source;
mod text;
mod unused;
mod words;

/// A mistake found in a page.
///
/// Its text is the one `markmot check` prints after the path of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Finding {
    /// The line, counted from 1.
    pub line: usize,
    /// The column, counted in characters from 1.
    pub column: usize,
    /// The check that found it, which gives its name and its code.
    pub check: &'static Check,
    /// What is wrong.
    pub message: String,
    /// What to do about it.
    pub fix: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            line,
            column,
            check,
            message,
            fix,
        } = self;
        let name = check.name;
        write!(formatter, "{line}:{column}: {name}: {message}; fix: {fix}")
    }
}

/// The checks to run: those that run by default, but for the ones turned on or off.
///
/// ```
/// use markmot::{Checks, Flavor, check};
///
/// let checks = Checks::default()
///     .enable("code-language")?
///     .disable("MD045")?;
/// let found = check("![](a.png)\n\n```\nb\n```\n", &checks, &Flavor::default());
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].check.name, "code-language");
/// # Ok::<(), markmot::UnknownCheck>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checks {
    /// Whether each check runs, `None` for one left as it is by default.
    chosen: [Option<bool>; COUNT],
    /// The settings of the checks that need some.
    settings: Arc<Settings>,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            chosen: [None; COUNT],
            settings: Arc::default(),
        }
    }
}

impl Checks {
    /// Return the checks with the one `name` names, by its name or its code, turned on. One that
    /// needs settings finds nothing without them: see [`ByDefault::WithSettings`].
    ///
    /// # Errors
    ///
    /// A name no check has.
    pub fn enable(self, name: &str) -> Result<Self, UnknownCheck> {
        self.with(name, true)
    }

    /// Return the checks with the one `name` names, by its name or its code, turned off.
    ///
    /// # Errors
    ///
    /// A name no check has.
    pub fn disable(self, name: &str) -> Result<Self, UnknownCheck> {
        self.with(name, false)
    }

    /// Return the checks with the one `name` names turned on when `on`, off otherwise.
    fn with(mut self, name: &str, on: bool) -> Result<Self, UnknownCheck> {
        let check = Check::named(name).ok_or_else(|| UnknownCheck::of(name))?;
        self.chosen[check.id as usize] = Some(on);
        Ok(self)
    }

    /// Return whether the check `id` runs on a page read in `flavor`.
    fn runs(&self, id: Id, flavor: &Flavor) -> bool {
        let chosen = self.chosen[id as usize].unwrap_or_else(|| match id.check().by_default {
            ByDefault::On | ByDefault::WithSettings => true,
            ByDefault::Off => false,
            ByDefault::OnMkDocs => flavor.site.as_ref().is_some_and(|site| !site.magiclink),
        });
        chosen && self.settings.has(id)
    }

    /// Return whether `check` has the settings it needs, `true` for one that needs none.
    #[cfg(feature = "cli")]
    pub(crate) fn has_settings_of(&self, check: &Check) -> bool {
        self.settings.has(check.id)
    }
}

/// A name no check has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownCheck {
    /// The name given.
    name: String,
}

impl UnknownCheck {
    /// Return the error of `name`.
    pub(crate) fn of(name: &str) -> Self {
        Self {
            name: name.to_owned(),
        }
    }

    /// Return the name given.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for UnknownCheck {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "no check is named {}", self.name)
    }
}

impl Error for UnknownCheck {}

/// Return what `checks` find in the page `text`, read in `flavor`, in the order of its lines. No
/// file is read: a [`Repository`] checks the links to other files too.
///
/// ```
/// use markmot::{Checks, Flavor, check};
///
/// let found = check("# A\n\n![](a.png)\n", &Checks::default(), &Flavor::default());
/// assert_eq!((found[0].line, found[0].column), (3, 1));
/// assert_eq!(found[0].message, "the image has no description");
/// ```
#[must_use]
pub fn check(text: &str, checks: &Checks, flavor: &Flavor) -> Vec<Finding> {
    findings(text, checks, flavor, |_, _| {})
}

/// Return what `check` returns, with what `around` reports of the page.
fn findings(
    text: &str,
    checks: &Checks,
    flavor: &Flavor,
    around: impl FnOnce(&Page, &mut Report),
) -> Vec<Finding> {
    let page = Page::of(text, flavor);
    let misread = blocks::misread(&page);
    let mut report = Report {
        page: &page,
        checks,
        found: Vec::new(),
        end: misread.as_ref().map_or(usize::MAX, |spot| spot.offset),
    };
    if let Some(spot) = misread {
        report.add(spot.id, spot.offset, spot.message, spot.fix);
    }
    blocks::check(&page, &mut report);
    mkdocs::check(&page, &mut report);
    headings::check(&page, &mut report);
    links::check(&page, &mut report);
    look_alike::check(&page, &mut report);
    words::check(&page, &mut report);
    if report.reads_whole_page() {
        contents::check(&page, &mut report);
        unused::check(&page, &mut report);
    }
    around(&page, &mut report);
    text::check(&page, &mut report);
    for wrong in &page.ignored.wrong {
        report.add(
            Id::IgnoreUnknown,
            wrong.offset,
            wrong.message.as_str(),
            wrong.fix,
        );
    }
    report.findings()
}

/// Return what `check`, one of the functions above, returns, or the message of the panic that stops
/// it.
#[cfg(feature = "cli")]
pub(crate) fn caught(check: impl FnOnce() -> Vec<Finding>) -> Result<Vec<Finding>, String> {
    panic::catch_unwind(AssertUnwindSafe(check))
        .map_err(|payload| crate::refusal::panic_message(payload.as_ref()))
}

/// A mistake found, before its line and its column are counted.
struct Spot {
    /// Its place in the page.
    offset: usize,
    /// The check that found it.
    id: Id,
    /// What is wrong.
    message: String,
    /// What to do about it.
    fix: String,
}

/// What the checks of a page have found so far.
struct Report<'a> {
    /// The page.
    page: &'a Page<'a>,
    /// The checks to run.
    checks: &'a Checks,
    /// What they found.
    found: Vec<Spot>,
    /// Where the page starts to be read the wrong way round: nothing is reported past it.
    end: usize,
}

impl Report<'_> {
    /// Return whether the page is read as it was meant up to its end.
    fn reads_whole_page(&self) -> bool {
        self.end == usize::MAX
    }

    /// Add what the check `id` found at `offset`, unless it does not run there.
    fn add(&mut self, id: Id, offset: usize, message: impl Into<String>, fix: impl Into<String>) {
        if offset <= self.end && self.checks.runs(id, self.page.flavor) {
            self.found.push(Spot {
                offset,
                id,
                message: message.into(),
                fix: fix.into(),
            });
        }
    }

    /// Return the findings in the order of the page, but those its comments leave out.
    fn findings(mut self) -> Vec<Finding> {
        self.found.sort_by_key(|spot| (spot.offset, spot.id));
        let source = &self.page.source;
        // The last place counted, and its column: a line that holds many is counted once.
        let (mut line, mut at, mut column) = (usize::MAX, 0, 1);
        let mut findings = Vec::with_capacity(self.found.len());
        for spot in self.found {
            let own = source.line_of(spot.offset);
            if own != line {
                (line, at, column) = (own, source.lines[own].start, 1);
            }
            column += source.typed[at..spot.offset].chars().count();
            at = spot.offset;
            if self.page.ignored.leaves_out(spot.id, own) {
                continue;
            }
            findings.push(Finding {
                line: line + 1,
                column,
                check: spot.id.check(),
                message: spot.message,
                fix: spot.fix,
            });
        }
        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files of a site of two pages.
    struct Timetable;

    impl Files for Timetable {
        fn names(&mut self, folder: &str) -> Option<Vec<String>> {
            let names: &[&str] = match folder {
                "" => &["docs", "internal", "mkdocs.yml"],
                "docs" => &["index.md", "timetable.md"],
                "internal" => &["prices.md"],
                _ => return None,
            };
            Some(names.iter().map(|&name| name.to_owned()).collect())
        }

        fn text(&mut self, _path: &str) -> Option<String> {
            None
        }

        fn flavor(&mut self, _path: &str) -> Option<Flavor> {
            None
        }
    }

    /// Return the names of the checks that find something in `text`, a page of a MkDocs site or its
    /// `mkdocs.yml`, every check on.
    fn found(text: &str) -> Vec<&'static str> {
        found_with(&Checks::default(), text)
    }

    /// Return what `found` does, `checks` holding the settings.
    fn found_with(checks: &Checks, text: &str) -> Vec<&'static str> {
        let checks = CHECKS.iter().fold(checks.clone(), |checks, check| {
            checks.enable(check.name).unwrap()
        });
        let flavor = Flavor::from_mkdocs("markdown_extensions: [md_in_html]\n").unwrap();
        let mut repository = Repository::new(Timetable);
        let findings = if text.starts_with("nav:") {
            repository.check_site(text, &checks, &flavor)
        } else {
            repository.check("docs/index.md", text, &checks, &flavor)
        };
        findings.iter().map(|finding| finding.check.name).collect()
    }

    #[test]
    fn each_check_is_at_the_place_its_identifier_gives() {
        for (index, check) in CHECKS.iter().enumerate() {
            assert_eq!(check.id as usize, index, "{}", check.name);
        }
    }

    #[test]
    fn each_check_finds_its_bad_example_and_nothing_in_the_good_one() {
        for check in CHECKS.iter().filter(|check| check.settings.is_none()) {
            assert!(found(check.bad).contains(&check.name), "{}", check.name);
            assert!(!found(check.good).contains(&check.name), "{}", check.name);
        }
    }

    #[cfg(feature = "cli")]
    #[test]
    fn each_check_with_settings_finds_its_bad_example_once_it_has_them() {
        for check in CHECKS {
            let needs = check.by_default == ByDefault::WithSettings;
            assert_eq!(check.settings.is_some(), needs, "{}", check.name);
            let Some(settings) = check.settings else {
                continue;
            };
            let checks = crate::cli::checks_in(settings);
            let finds = |checks: &Checks, text| found_with(checks, text).contains(&check.name);
            assert!(finds(&checks, check.bad), "{}", check.name);
            assert!(!finds(&checks, check.good), "{}", check.name);
            assert!(!finds(&Checks::default(), check.bad), "{}", check.name);
        }
    }

    #[test]
    fn a_check_is_named_by_its_name_or_its_code() {
        for check in CHECKS {
            assert_eq!(Check::named(check.name), Some(check));
            if let Some(code) = check.code {
                assert_eq!(Check::named(&code.to_ascii_lowercase()), Some(check));
            }
        }
        assert_eq!(Check::named(""), None);
        let error = Checks::default().enable("MD0451").unwrap_err();
        assert_eq!(error.name(), "MD0451");
        assert_eq!(error.to_string(), "no check is named MD0451");
    }

    #[test]
    fn a_finding_is_shown_as_the_command_prints_it() {
        let found = check("é ![](a.png)\n", &Checks::default(), &Flavor::default());
        assert_eq!(
            found[0].to_string(),
            "1:3: image-description: the image has no description; fix: write between the brackets \
             what it shows"
        );
    }

    /// The place of a finding does not depend on the ends of the lines, the byte order mark or the
    /// characters before it.
    #[test]
    fn a_place_is_counted_in_lines_and_characters() {
        for (text, place) in [
            ("a\r\n\r\n![](a.png)\r\n", (3, 1)),
            ("a\r\r![](a.png)\r", (3, 1)),
            ("\u{feff}![](a.png)", (1, 1)),
            ("---\ntitle: a\n---\n\n* é 🎉 ![](a.png)\n", (5, 7)),
            ("!!! note\n\n    > é ![](a.png)\n", (3, 9)),
            ("\0\0\0![](a.png)\n", (1, 4)),
            ("{{ 'é' }} ![](a.png)\n", (1, 11)),
        ] {
            let found = check(text, &Checks::default(), &Flavor::default());
            let last = found.last().map(|found| (found.line, found.column));
            assert_eq!(last, Some(place), "{text:?}");
        }
    }
}
