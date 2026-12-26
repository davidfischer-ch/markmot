//! The pages of `tests/fixtures/<kind>/<case>/`: `input.md` formats to `expected.md`, read in the
//! flavor of the case's `mkdocs.yml` when it holds one.
//!
//! Each case runs once with the defaults, and once with every other value of every setting, where
//! the page only has to render the same and to be stable.
//!
//! In `tests/fixtures/check/<case>/`, `expected.txt` holds the lines `markmot check input.md`
//! prints, `enable.txt` the checks it turns on, one a line, when there is one.

#![expect(clippy::unwrap_used, reason = "a failed step of a test is a panic")]

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use libtest_mimic::{Arguments, Failed, Trial};
use markmot::{
    Bullet, Checks, Flavor, HeadingGap, LineWidth, Refusal, Settings, check, compare, format,
};
use similar::TextDiff;

/// The kind whose cases are checked, not formatted.
const CHECKED: &str = "check";

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut trials = Vec::new();
    for case in folders(&root.join(CHECKED)) {
        let name = case.strip_prefix(&root).unwrap().display().to_string();
        trials.push(Trial::test(name, move || finds_what_is_expected(&case)));
    }
    let formatted = folders(&root)
        .into_iter()
        .filter(|kind| !kind.ends_with(CHECKED));
    for case in formatted.flat_map(|kind| folders(&kind)) {
        let name = case.strip_prefix(&root).unwrap().display().to_string();
        let page = case.clone();
        trials.push(Trial::test(format!("defaults::{name}"), move || {
            formats_as_expected(&page)
        }));
        for (setting, settings) in variants() {
            let page = case.clone();
            trials.push(Trial::test(format!("{setting}::{name}"), move || {
                renders_the_same_and_is_stable(&page, &settings)
            }));
        }
    }
    libtest_mimic::run(&Arguments::from_args(), trials).exit();
}

/// Return the settings the cases run with beside the defaults, each under its name.
fn variants() -> Vec<(String, Settings)> {
    let defaults = Settings::default();
    let mut variants: Vec<(String, Settings)> = [20, 40, 72, 80, 120]
        .into_iter()
        .map(|columns| {
            let line_width = LineWidth::new(columns).unwrap();
            let settings = defaults.with_line_width(line_width);
            (format!("width-{columns}"), settings)
        })
        .collect();
    let typed = defaults.with_line_width(LineWidth::OFF);
    let dash = defaults.with_bullet(Bullet::Dash);
    let one = defaults.with_blank_lines_before_heading(HeadingGap::One);
    let none_default = typed
        .with_bullet(Bullet::Dash)
        .with_blank_lines_before_heading(HeadingGap::One);
    variants.extend([
        ("width-false".to_owned(), typed),
        ("bullet-dash".to_owned(), dash),
        ("heading-one".to_owned(), one),
        ("no-default".to_owned(), none_default),
    ]);
    variants
}

/// Return the folders directly under `path`, sorted.
fn folders(path: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = fs::read_dir(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders
}

/// Return the flavor of a case: the one its own `mkdocs.yml` sets, else the default.
fn flavor(case: &Path) -> Result<Flavor, Failed> {
    match fs::read_to_string(case.join("mkdocs.yml")) {
        Ok(text) => Ok(Flavor::from_mkdocs(&text)?),
        Err(_) => Ok(Flavor::default()),
    }
}

/// Return `text` formatted, or as it is when its Jinja cannot be read; any other refusal fails.
fn formatted(text: &str, settings: &Settings, flavor: &Flavor) -> Result<String, Failed> {
    match format(text, settings, flavor) {
        Ok(formatted) => Ok(formatted),
        Err(Refusal::Jinja(_)) => Ok(text.to_owned()),
        Err(refusal) => Err(described(&refusal).into()),
    }
}

/// Check that what the checks find in a case's input is what it expects.
fn finds_what_is_expected(case: &Path) -> Result<(), Failed> {
    let input = fs::read_to_string(case.join("input.md"))?;
    let expected = fs::read_to_string(case.join("expected.txt"))?;
    let enabled = fs::read_to_string(case.join("enable.txt")).unwrap_or_default();
    let mut checks = Checks::default();
    for name in enabled.lines() {
        checks = checks.enable(name)?;
    }
    let found = check(&input, &checks, &flavor(case)?);
    let lines: Vec<String> = found
        .iter()
        .map(|finding| format!("input.md:{finding}\n"))
        .collect();
    same_text(&expected, &lines.concat())
}

/// Check that a case's input formats to its expected page, which stays as it is formatted again.
fn formats_as_expected(case: &Path) -> Result<(), Failed> {
    let flavor = flavor(case)?;
    let input = fs::read_to_string(case.join("input.md"))?;
    let expected = fs::read_to_string(case.join("expected.md"))?;
    let settings = Settings::default();
    same_text(&expected, &formatted(&input, &settings, &flavor)?)?;
    same_render(&input, &expected, &flavor)?;
    same_text(&expected, &formatted(&expected, &settings, &flavor)?)
}

/// Check that a case's input renders the same formatted with `settings`, and that a second pass
/// changes nothing.
fn renders_the_same_and_is_stable(case: &Path, settings: &Settings) -> Result<(), Failed> {
    let flavor = flavor(case)?;
    let input = fs::read_to_string(case.join("input.md"))?;
    let first = formatted(&input, settings, &flavor)?;
    same_render(&input, &first, &flavor)?;
    same_text(&first, &formatted(&first, settings, &flavor)?)
}

/// Check that two texts render the same.
fn same_render(before: &str, after: &str, flavor: &Flavor) -> Result<(), Failed> {
    compare(before, after, flavor).map_err(|found| described(&found).into())
}

/// Return the line and the message of `refusal`, its cause included.
fn described(refusal: &Refusal) -> String {
    let cause = refusal.source().map(ToString::to_string);
    format!("line {:?}: {refusal}: {cause:?}", refusal.line())
}

/// Check that two texts are the same, their unified diff the failure.
fn same_text(expected: &str, actual: &str) -> Result<(), Failed> {
    if expected == actual {
        return Ok(());
    }
    let diff = TextDiff::from_lines(expected, actual);
    Err(format!("expected (-) against actual (+):\n{}", diff.unified_diff()).into())
}
