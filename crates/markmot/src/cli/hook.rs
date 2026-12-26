//! `markmot hook`: format the page an AI agent has just edited, and report its mistakes to
//! the agent.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::check::line;
use super::config::{Choices, Layout, Layouts};
use super::disk::Repositories;
use super::fmt::{describe, overtaken};
use super::output::{counted, cut, escaped, warn};
use super::replace::{Outcome, replace_resolved};
use super::{FAILURE, pages};
use crate::{Finding, Refusal, format_page};
use call::Call;

mod call;

/// The mistakes an agent is given at most. One line gives the count of the others.
const SHOWN: usize = 20;
/// What the agent reads above the mistakes.
const CORRECT: &str =
    "Correct the mistakes in the text you have just written, and leave the others:";
/// What the agent reads below the mistakes when one of them is a link to a missing file: it often
/// writes a link before the page the link leads to.
const TO_CREATE: &str = "If you are about to create a missing file, keep its link.";
/// What the agent reads above the errors.
const FAILED: &str = "markmot could not format or check a page. If your edit is the cause, \
                      correct it. If not, report this error to the user:";
/// The characters of a line at most: some of it is the text of the page.
const LONGEST: usize = 300;
/// The characters of the correction of a mistake at most, the end of its line.
const LONGEST_FIX: usize = 150;
/// How many times a page that another program changes meanwhile is formatted.
const ATTEMPTS: usize = 2;

/// What is left to report on the pages of a call.
#[derive(Debug, Default)]
struct Report {
    /// The mistakes the author of the text can correct, a line for each.
    mistakes: Vec<Mistake>,
    /// The pages that have some.
    pages: Vec<PathBuf>,
    /// The pages that could not be read or written, and the settings that are wrong, a line for
    /// each.
    errors: Vec<String>,
    /// The pages treated, links followed.
    seen: Vec<PathBuf>,
}

/// A mistake as the agent reads it.
#[derive(Debug)]
struct Mistake {
    /// Its line.
    line: String,
    /// Whether it is a link to a missing file.
    is_missing_file: bool,
}

impl Report {
    /// Add `error`, once: a wrong setting is the error of each page that uses it.
    fn add_error(&mut self, error: &str) {
        let error = cut(&escaped(error), LONGEST);
        if !self.errors.contains(&error) {
            self.errors.push(error);
        }
    }

    /// Return what the agent reads, `None` when there is nothing to report.
    fn message(&self) -> Option<String> {
        let mut lines = Vec::new();
        let shown = &self.mistakes[..self.mistakes.len().min(SHOWN)];
        if !self.mistakes.is_empty() {
            lines.push(CORRECT.to_owned());
            lines.extend(shown.iter().map(|mistake| mistake.line.clone()));
        }
        let others = self.mistakes.len().saturating_sub(SHOWN);
        if others > 0 {
            let paths: Vec<String> = self.pages.iter().map(|page| quoted(page)).collect();
            lines.push(format!(
                "{} not shown. This command prints them all: markmot check {}",
                counted(others, "more mistake"),
                paths.join(" ")
            ));
        }
        if shown.iter().any(|mistake| mistake.is_missing_file) {
            lines.push(TO_CREATE.to_owned());
        }
        if !self.errors.is_empty() {
            lines.push(FAILED.to_owned());
            lines.extend(self.errors.iter().cloned());
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// Run `markmot hook` and return the exit code the agent's tool reads.
pub(crate) fn run() -> u8 {
    let call = pages::read_standard_input()
        .map_err(|error| error.to_string())
        .and_then(|text| Call::read(&text));
    let call = match call {
        Ok(call) => call,
        Err(message) => {
            let message = format!("the JSON of the hook cannot be read: {message}");
            warn(&cut(&message, LONGEST));
            return FAILURE;
        }
    };
    let mut report = Report::default();
    let roots = roots(&call.folders);
    let mut repositories = Repositories::default();
    for path in call.pages.iter().filter(|path| pages::is_page(path)) {
        if let Err(error) = treat(path, &roots, &mut repositories, &mut report) {
            report.add_error(&error);
        }
    }
    call.tool.answer(&report)
}

/// Return the root of each project of `folders`, links followed: the repository that holds the
/// folder, or the folder itself outside a repository. A folder that does not exist has none.
fn roots(folders: &[PathBuf]) -> Vec<PathBuf> {
    folders
        .iter()
        .filter_map(|folder| fs::canonicalize(folder).ok())
        .map(|folder| {
            pages::repository_of(&folder)
                .unwrap_or(&folder)
                .to_path_buf()
        })
        .collect()
}

/// Return the one of `roots` that holds `page`, both without a link, unless the page is in a folder
/// that `markmot fmt` skips.
fn root_of<'a>(page: &Path, roots: &'a [PathBuf]) -> Option<&'a PathBuf> {
    roots.iter().find(|root| {
        page.strip_prefix(root)
            .is_ok_and(|inside| !pages::folder_of(inside).iter().any(pages::is_skipped))
    })
}

/// Format the page at `path`, then add its mistakes to `report`. A page outside `roots`, one that is
/// already in `report`, or one that does not exist any more, is left alone.
fn treat(
    path: &Path,
    roots: &[PathBuf],
    repositories: &mut Repositories,
    report: &mut Report,
) -> Result<(), String> {
    let name = &path.display().to_string();
    let page = match fs::canonicalize(path) {
        Ok(page) => page,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{name}: {error}")),
    };
    if roots.is_empty() {
        return Err(format!("{name}: no folder of its project exists"));
    }
    // The link `a.md` can lead to a file that is no page.
    if !pages::is_page(&page) || report.seen.contains(&page) {
        return Ok(());
    }
    let Some(root) = root_of(&page, roots) else {
        return Ok(());
    };
    report.seen.push(page.clone());
    let folder = pages::folder_of(&page);
    let layout = Layouts::in_folder(Some(root.clone()), Choices::default())
        .of(folder, folder)
        .map_err(|broken| broken.to_string())?;
    let formatted = format(&page, name, &layout, replace_resolved)?;
    if let Some(error) = &formatted.error {
        report.add_error(error);
    }
    let findings = repositories
        .check(Some(&page), &formatted.text, &layout)
        .map_err(|message| format!("{name}: stopped on a panic: {message}"))?;
    let refused = formatted.refusal.filter(is_correctable);
    let refused = refused.map(|refusal| Mistake {
        line: cut(&escaped(&describe(name, &refusal)), LONGEST),
        is_missing_file: false,
    });
    let before = report.mistakes.len();
    report.mistakes.extend(refused);
    report
        .mistakes
        .extend(findings.iter().map(|finding| Mistake {
            line: short_line(path, finding),
            is_missing_file: finding.check.name == "link-file",
        }));
    if report.mistakes.len() > before {
        report.pages.push(path.to_path_buf());
    }
    Ok(())
}

/// What a page holds once it is formatted, or left as written.
#[derive(Debug)]
struct Page {
    /// Its text.
    text: String,
    /// Why it is left as written, if the formatter left it.
    refusal: Option<Refusal>,
    /// Why it could not be written, if the write failed.
    error: Option<String>,
}

/// Format the page at `page`, a path without a link, with the settings of `layout`, and return what
/// it holds. `write` replaces its text. When another program changes the page meanwhile, format it
/// again, `ATTEMPTS` times in all. An error names the page `name`.
fn format(
    page: &Path,
    name: &str,
    layout: &Layout,
    mut write: impl FnMut(&Path, &str, &str) -> io::Result<Outcome>,
) -> Result<Page, String> {
    for _ in 0..ATTEMPTS {
        let text = pages::read(page).map_err(|error| format!("{name}: {error}"))?;
        let (mut refusal, mut error) = (None, None);
        match format_page(&text, &layout.settings, &layout.flavor) {
            Ok(formatted) if formatted.text == text => {}
            Ok(formatted) => match write(page, &text, &formatted.text) {
                Ok(Outcome::Replaced) => {
                    let text = formatted.text;
                    return Ok(Page {
                        text,
                        refusal,
                        error,
                    });
                }
                Ok(Outcome::Overtaken) => continue,
                Err(failure) => error = Some(format!("{name}: {failure}")),
            },
            Err(reason) => refusal = Some(reason),
        }
        return Ok(Page {
            text,
            refusal,
            error,
        });
    }
    Err(overtaken(name))
}

/// Return the line of `finding`, a mistake of the page at `path`, of `LONGEST` characters at most:
/// both what is wrong and the correction at its end are cut.
fn short_line(path: &Path, finding: &Finding) -> String {
    let line = line(path, finding);
    let fix = escaped(&format!("; fix: {}", finding.fix));
    if line.chars().count() <= LONGEST {
        return line;
    }
    let mistake = line.strip_suffix(&fix).unwrap_or(&line);
    let fix = cut(&fix, LONGEST_FIX);
    cut(mistake, LONGEST - fix.chars().count()) + &fix
}

/// Return whether the author of a page left as written for `refusal` can correct the page. The
/// other refusals are limits of the formatter.
fn is_correctable(refusal: &Refusal) -> bool {
    match refusal {
        Refusal::Jinja(_) | Refusal::CarriageReturn { .. } => true,
        Refusal::Render(_)
        | Refusal::Nesting { .. }
        | Refusal::Length
        | Refusal::Unsettled { .. }
        | Refusal::Panic(_) => false,
    }
}

/// Return `path` as one word of a command line: between quotes when a shell would read one of its
/// characters.
fn quoted(path: &Path) -> String {
    let text = escaped(&path.display().to_string());
    // A backslash is none of the plain ones: Git Bash drops it outside quotes.
    let plain = |character: char| character.is_alphanumeric() || "/:._-+,@".contains(character);
    if text.chars().all(plain) {
        text
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return what `format` returns for a new page, which another program changes right before each
    /// of its first `changes` writes, and the text the page then holds.
    #[expect(clippy::disallowed_methods, reason = "the tests write their own pages")]
    fn format_while_changed(changes: usize) -> (Result<Page, String>, String) {
        let file = format!("markmot-{}-hook-{changes}.md", std::process::id());
        let page = fs::canonicalize(std::env::temp_dir()).unwrap().join(file);
        fs::write(&page, "a   b\n").unwrap();
        let folder = pages::folder_of(&page);
        let layout = Layouts::in_folder(None, Choices::default())
            .of(folder, folder)
            .unwrap();
        let mut count = 0;
        let formatted = format(&page, "a.md", &layout, |path, before, after| {
            count += 1;
            if count <= changes {
                fs::write(path, format!("c   {count}\n")).unwrap();
            }
            replace_resolved(path, before, after)
        });
        let text = fs::read_to_string(&page).unwrap();
        fs::remove_file(&page).unwrap();
        (formatted, text)
    }

    #[test]
    fn a_page_changed_meanwhile_is_formatted_once_more_then_reported() {
        let (formatted, text) = format_while_changed(1);
        assert_eq!(
            (formatted.unwrap().text, text),
            ("c 1\n".to_owned(), "c 1\n".to_owned())
        );
        let (formatted, text) = format_while_changed(2);
        let error = formatted.unwrap_err();
        assert_eq!(error, "a.md: changed while it was formatted; left as it is");
        assert_eq!(text, "c   2\n");
    }

    #[test]
    fn a_path_is_one_word_of_a_command_line() {
        for (path, expected) in [
            ("docs/é.md", "docs/é.md"),
            ("my docs/a.md", "'my docs/a.md'"),
            ("$(a).md", "'$(a).md'"),
            (r"C:\docs\a.md", r"'C:\docs\a.md'"),
            ("l'été.md", r"'l'\''été.md'"),
        ] {
            assert_eq!(quoted(Path::new(path)), expected);
        }
    }
}
