//! The pages of `tests/fixtures/<kind>/<case>/`: `input.md` formats to `expected.md`, read in the
//! flavor of the case's `mkdocs.yml` when it holds one.
//!
//! Each case runs once with the defaults, and once with every other value of every setting, where
//! the page only has to render the same and to be stable.
//!
//! In `tests/fixtures/check/<case>/`, `expected.txt` holds the lines `markmot check input.md`
//! prints, `enable.txt` the checks it turns on, one a line, when there is one.
//!
//! `tests/fixtures/repository/<case>/` is a repository of its own: `expected.txt` holds the lines
//! `markmot check` prints for all its pages and for its `mkdocs.yml`.
//!
//! A case of either kind that holds a `markmot.toml` is checked by the command itself, run in its
//! folder: on `input.md`, or on every page of a repository.

#![expect(clippy::unwrap_used, reason = "a failed step of a test is a panic")]

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use libtest_mimic::{Arguments, Failed, Trial};
use markmot::{
    Bullet, Checks, Files, Flavor, HeadingGap, LineWidth, Refusal, Repository, Settings,
    SiteConfig, check, compare, format,
};
use similar::TextDiff;

/// The kind whose cases are checked, not formatted.
const CHECKED: &str = "check";
/// The kind whose cases are repositories.
const REPOSITORY: &str = "repository";
/// The file of a site.
const SITE: &str = "mkdocs.yml";

/// The file of the settings.
const SETTINGS: &str = "markmot.toml";

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut trials = Vec::new();
    for (kind, path, finds) in [
        (CHECKED, "input.md", finds_what_is_expected as Finds),
        (REPOSITORY, ".", finds_what_is_expected_in_a_repository),
    ] {
        for case in folders(&root.join(kind)) {
            let name = case.strip_prefix(&root).unwrap().display().to_string();
            trials.push(Trial::test(name, move || {
                if case.join(SETTINGS).exists() {
                    the_command_finds_what_is_expected(&case, path)
                } else {
                    finds(&case)
                }
            }));
        }
    }
    let formatted = folders(&root)
        .into_iter()
        .filter(|kind| !kind.ends_with(CHECKED) && !kind.ends_with(REPOSITORY));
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

/// The check of a case.
type Finds = fn(&Path) -> Result<(), Failed>;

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

/// Check that `markmot check` prints what a case expects for the page or the folder `path` of it,
/// with the settings of the case.
#[cfg(feature = "cli")]
fn the_command_finds_what_is_expected(case: &Path, path: &str) -> Result<(), Failed> {
    // A folder of its own: in this repository, it is one of tests, whose links may be wrong.
    let name = case.file_name().unwrap_or_default();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixtures");
    let folder = folder.join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(folder.join(".git"))?;
    copy(case, &folder)?;
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_markmot"));
    let output = command
        .args(["check", path])
        .current_dir(&folder)
        .output()?;
    let expected = fs::read_to_string(case.join("expected.txt"))?;
    // The paths are those of the system.
    let found = String::from_utf8(output.stdout)?;
    let found = found.replace(std::path::MAIN_SEPARATOR, "/");
    same_text(&expected, &found)?;
    let code = i32::from(!expected.is_empty());
    if output.status.code() == Some(code) {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).into_owned().into())
}

/// Copy what the folder `from` holds into the folder `to`.
#[cfg(feature = "cli")]
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let copied = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&copied)?;
            copy(&entry.path(), &copied)?;
        } else {
            fs::copy(entry.path(), copied)?;
        }
    }
    Ok(())
}

/// Only the command reads a settings file.
#[cfg(not(feature = "cli"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same type as with the command"
)]
fn the_command_finds_what_is_expected(_case: &Path, _path: &str) -> Result<(), Failed> {
    Ok(())
}

/// The files of a case that is a repository.
struct Case(PathBuf);

impl Files for Case {
    fn names(&mut self, folder: &str) -> Option<Vec<String>> {
        let entries = fs::read_dir(self.0.join(folder)).ok()?;
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        // No fixture can hold a folder of this name.
        let git = folder.is_empty().then(|| ".git".to_owned());
        Some(names.chain(git).collect())
    }

    fn text(&mut self, path: &str) -> Option<String> {
        fs::read_to_string(self.0.join(path)).ok()
    }

    fn flavor(&mut self, path: &str) -> Option<Flavor> {
        let Some(text) = self.text(SITE) else {
            return Some(Flavor::default());
        };
        let config = SiteConfig::parse(&text).ok()?;
        let flavor = config.flavor().ok()?;
        Some(if Path::new(path).starts_with(config.docs_dir()?) {
            flavor
        } else {
            flavor.outside_site()
        })
    }
}

impl Case {
    /// Add to `found` the pages in `folder` and in its folders.
    fn pages(&mut self, folder: &str, found: &mut Vec<String>) {
        for name in self.names(folder).unwrap_or_default() {
            let path = match folder {
                "" => name,
                _ => format!("{folder}/{name}"),
            };
            if Path::new(&path).extension().is_some_and(|end| end == "md") {
                found.push(path);
            } else {
                self.pages(&path, found);
            }
        }
    }
}

/// Check that what the checks find in the pages of the repository `case` is what it expects.
fn finds_what_is_expected_in_a_repository(case: &Path) -> Result<(), Failed> {
    let mut files = Case(case.to_path_buf());
    let mut paths = Vec::new();
    files.pages("", &mut paths);
    let checks = Checks::default().disable("image-description")?;
    let mut repository = Repository::new(Case(case.to_path_buf()));
    let mut lines = Vec::new();
    for path in paths {
        let text = files.text(&path).unwrap();
        let flavor = files.flavor(&path).unwrap();
        let found = repository.check(&path, &text, &checks, &flavor);
        lines.push((path, found));
    }
    if let Some(text) = files.text(SITE) {
        let found = repository.check_site(&text, &checks, &Flavor::from_mkdocs(&text)?);
        lines.push((SITE.to_owned(), found));
    }
    lines.sort_by(|(one, _), (other, _)| one.cmp(other));
    let lines: String = lines
        .iter()
        .flat_map(|(path, found)| found.iter().map(move |found| format!("{path}:{found}\n")))
        .collect();
    same_text(&fs::read_to_string(case.join("expected.txt"))?, &lines)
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
