//! `markmot check`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

use clap::{Args, ValueEnum};

use super::config::{self, Choices, Layouts};
use super::disk::Repositories;
use super::inputs::{self, Input};
use super::output::{Reader, counted, escaped, is_obeyed, show, warn};
use super::{FAILURE, SUCCESS, USAGE, pages};
use crate::{Finding, Flavor};

/// The arguments of `markmot check`.
#[derive(Args, Debug)]
pub(crate) struct Arguments {
    /// What to write: a line for each mistake, or one JSON array.
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Files to check, or folders with .md and .markdown files. Use - to read standard input.
    #[arg(required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,
}

/// The way the mistakes are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    /// One line for each.
    Text,
    /// One array of objects.
    Json,
}

/// Run `markmot check` and return its exit code.
pub(crate) fn run(arguments: &Arguments) -> u8 {
    check_pages(arguments).unwrap_or_else(|message| {
        warn(&message);
        USAGE
    })
}

/// Check the pages under the paths of `arguments`, or the one of the standard input.
fn check_pages(arguments: &Arguments) -> Result<u8, String> {
    let paths = &arguments.paths;
    let layouts = Layouts::new(Choices::default());
    let mut found: BTreeMap<PathBuf, Vec<Finding>> = BTreeMap::new();
    let mut checked = 0;
    let mut stopped = 0;
    let mut record = |path: PathBuf, findings: Result<Vec<Finding>, String>| match findings {
        Ok(findings) => {
            found.insert(path, findings);
        }
        Err(message) => {
            let name = path.display();
            warn(&format!("{name}: stopped on a panic: {message}"));
            stopped += 1;
        }
    };
    let mut around = Around::default();
    let mut treat = |input: &Input| {
        let findings = around.check(input);
        checked += usize::from(findings.is_ok());
        record(input.path.to_path_buf(), findings);
    };
    let standard_input = inputs::are_standard_input(paths)?;
    let unread = if standard_input {
        treat(&inputs::standard(layouts)?);
        0
    } else {
        inputs::each(paths, layouts, |input| {
            treat(input);
            Ok(())
        })?
    };
    let unread_menus = around.check_sites(record);
    let reader = show(&match arguments.format {
        Format::Text => lines(&found),
        Format::Json => json(&found),
    })?;
    let mistakes = found.values().map(Vec::len).sum();
    let failed = unread + unread_menus + stopped;
    if !standard_input && reader == Reader::Listening {
        let pages = counted(checked, "page");
        let mut summary = format!("{} in {pages}", counted(mistakes, "mistake"));
        if failed > 0 {
            summary = format!("{summary}, {} not checked", counted(failed, "path"));
        }
        warn(&summary);
    }
    Ok(match (failed, mistakes) {
        (0, 0) => SUCCESS,
        (0, _) => FAILURE,
        _ => USAGE,
    })
}

/// What a run reads around its pages.
#[derive(Default)]
struct Around {
    /// The repositories.
    repositories: Repositories,
    /// The sites whose pages are all in the run.
    sites: BTreeMap<config::Place, Site>,
}

/// A site whose menu is to be checked.
struct Site {
    /// The path to print for its `mkdocs.yml`.
    path: PathBuf,
    /// The root of its repository.
    root: PathBuf,
    /// The flavor of its pages.
    flavor: Flavor,
    /// The folder named on the command line, links followed.
    named: PathBuf,
}

impl Around {
    /// Return the mistakes of the page `input`, or the message of the panic that stops its check.
    fn check(&mut self, input: &Input) -> Result<Vec<Finding>, String> {
        let Input {
            path: _,
            text,
            layout,
            place,
        } = input;
        let Some(place) = place else {
            return self.repositories.check(None, text, layout);
        };
        if let Some(site) = &layout.site
            && place.named.is_dir()
            && site.pages.starts_with(&place.folder)
            && !self.sites.contains_key(site)
        {
            let shown = shown(&site.file, place);
            self.sites.insert(
                site.clone(),
                Site {
                    path: shown,
                    root: layout.root.clone(),
                    flavor: layout.flavor.clone(),
                    named: place.folder.clone(),
                },
            );
        }
        self.repositories.check(Some(&place.page), text, layout)
    }

    /// Give `record` the mistakes of the menu of each site that has some, with the path to print.
    /// Report each site whose settings or whose `mkdocs.yml` cannot be read, and return the count of
    /// these.
    fn check_sites(
        &mut self,
        mut record: impl FnMut(PathBuf, Result<Vec<Finding>, String>),
    ) -> usize {
        let mut layouts = Layouts::new(Choices::default());
        let mut failed = 0;
        for (place, site) in std::mem::take(&mut self.sites) {
            let layout = layouts.of(pages::folder_of(&place.file), &site.named);
            let read = layout
                .map_err(|broken| broken.to_string())
                .and_then(|layout| {
                    let text = pages::read(&place.file);
                    let text = text.map_err(|error| format!("{}: {error}", site.path.display()));
                    Ok((layout, text?))
                });
            let (layout, text) = match read {
                Ok(read) => read,
                Err(message) => {
                    warn(&message);
                    failed += 1;
                    continue;
                }
            };
            let repositories = &mut self.repositories;
            let findings = repositories.check_site(&site.root, &text, &layout.checks, &site.flavor);
            if findings.as_ref().map_or(true, |found| !found.is_empty()) {
                record(site.path, findings);
            }
        }
        failed
    }
}

/// Return the path to print for `file`, the `mkdocs.yml` of the page at `place`: from the path of
/// the command line when it holds that file, else from the current folder.
fn shown(file: &Path, place: &inputs::Place) -> PathBuf {
    if let Ok(path) = file.strip_prefix(&place.folder) {
        return place.named.join(path);
    }
    let current = env::current_dir().and_then(fs::canonicalize).ok();
    let path = current.and_then(|current| file.strip_prefix(current).ok().map(Path::to_path_buf));
    path.unwrap_or_else(|| pages::shown(file).into())
}

/// Return each of `found` with the path of its page.
fn each(found: &BTreeMap<PathBuf, Vec<Finding>>) -> impl Iterator<Item = (&Path, &Finding)> {
    found.iter().flat_map(|(path, findings)| {
        findings
            .iter()
            .map(move |finding| (path.as_path(), finding))
    })
}

/// Return a line for each of `found`.
fn lines(found: &BTreeMap<PathBuf, Vec<Finding>>) -> String {
    each(found)
        .map(|(path, finding)| line(path, finding) + "\n")
        .collect()
}

/// Return the line of `finding`, a mistake of the page at `path`.
pub(super) fn line(path: &Path, finding: &Finding) -> String {
    escaped(&format!("{}:{finding}", path.display()))
}

/// Return the JSON array of `found`, an object a line.
fn json(found: &BTreeMap<PathBuf, Vec<Finding>>) -> String {
    let objects: Vec<String> = each(found)
        .map(|(path, finding)| {
            let code = finding.check.code.map_or("null".to_owned(), json_string);
            format!(
                "\n  {{\"path\": {}, \"line\": {}, \"column\": {}, \"name\": {}, \"code\": {code}, \
                 \"message\": {}, \"fix\": {}}}",
                json_string(&path.display().to_string()),
                finding.line,
                finding.column,
                json_string(finding.check.name),
                json_string(&finding.message),
                json_string(&finding.fix),
            )
        })
        .collect();
    let end = if objects.is_empty() { "" } else { "\n" };
    format!("[{}{end}]\n", objects.join(","))
}

/// Return `text` as a JSON string, between its quotes.
fn json_string(text: &str) -> String {
    let mut written = String::with_capacity(text.len() + 2);
    written.push('"');
    for character in text.chars() {
        match character {
            '"' | '\\' => written.extend(['\\', character]),
            '\n' => written.push_str("\\n"),
            // A terminal would obey the ones past U+007E too.
            control if is_obeyed(control) => {
                write!(written, "\\u{:04x}", u32::from(control)).expect("a string takes any text");
            }
            _ => written.push(character),
        }
    }
    written.push('"');
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_string_escapes_what_json_reads() {
        assert_eq!(
            json_string("a \"b\" \\ é\n\t\u{9b}🎉"),
            r#""a \"b\" \\ é\n\u0009\u009b🎉""#
        );
    }
}
