//! `markmot fmt`.

use std::collections::HashSet;
use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;

use clap::Args;
use similar::TextDiff;

use super::config::{Choices, Layouts};
use super::pages;
use super::replace::{Outcome, replace};
use super::{FAILURE, SUCCESS, USAGE};
use crate::{Formatted, Refusal, format_page};

/// The path standing for the standard input.
const STANDARD_INPUT: &str = "-";

/// The arguments of `markmot fmt`.
#[derive(Args, Debug)]
pub(crate) struct Arguments {
    /// List the pages that would change, write nothing, and exit with 1 when there is one or when
    /// a page cannot be formatted.
    #[arg(long)]
    check: bool,
    /// Print what would change as a unified diff, write nothing, and exit as --check does.
    #[arg(long)]
    diff: bool,
    /// The settings given on the command line, which take precedence over a file's.
    #[command(flatten)]
    choices: Choices,
    /// The pages, and the folders whose .md and .markdown pages are formatted; - alone reads a page
    /// from the standard input and writes it to the standard output.
    #[arg(required = true, value_name = "PATH")]
    paths: Vec<PathBuf>,
}

/// What a run did, for its last line and its exit code.
#[derive(Debug, Default)]
struct Tally {
    /// The pages changed, or that would change.
    changed: usize,
    /// The pages left as written: their render would change, or their Jinja cannot be read.
    refused: usize,
    /// The pages another program changed while they were being formatted.
    overtaken: usize,
    /// The pages and the folders that could not be read or written, and the pages whose settings
    /// could not.
    failed: usize,
}

impl Tally {
    /// Return the exit code of the run, which wrote nothing when `dry`.
    fn exit_code(&self, dry: bool) -> u8 {
        if self.failed > 0 {
            USAGE
        } else if self.overtaken > 0 || (dry && self.changed + self.refused > 0) {
            FAILURE
        } else {
            SUCCESS
        }
    }

    /// Return the last line of the run, which wrote nothing when `dry`.
    fn summary(&self, dry: bool) -> String {
        let count = |count: usize| match count {
            1 => "1 page".to_owned(),
            _ => format!("{count} pages"),
        };
        let verb = if dry { "would change" } else { "changed" };
        let mut summary = format!("{} {verb}", count(self.changed));
        let left = self.refused + self.overtaken + self.failed;
        if left > 0 {
            summary = format!("{summary}, {} left as written", count(left));
        }
        summary
    }
}

/// Run `markmot fmt` and return its exit code.
pub(crate) fn run(arguments: &Arguments) -> u8 {
    let standard_input = arguments
        .paths
        .iter()
        .any(|path| path.as_os_str() == STANDARD_INPUT);
    let result = match (standard_input, arguments.paths.len()) {
        (true, 1) => format_standard_input(arguments),
        (true, _) => Err(format!("{STANDARD_INPUT} takes no other path beside it")),
        (false, _) => format_pages(arguments),
    };
    result.unwrap_or_else(|message| {
        warn(&message);
        USAGE
    })
}

/// Format the page of the standard input to the standard output, which stays empty when the page
/// cannot be formatted. Its settings and its flavor are those of a page of the current folder.
fn format_standard_input(arguments: &Arguments) -> Result<u8, String> {
    let name = "<stdin>";
    let text = pages::read_standard_input().map_err(|error| format!("{name}: {error}"))?;
    let folder = std::env::current_dir().map_err(|error| format!("current folder: {error}"))?;
    let folder =
        pages::folder_named(&folder).map_err(|error| format!("current folder: {error}"))?;
    let (settings, flavor) = Layouts::new(arguments.choices)
        .of(&folder, &folder)
        .map_err(|broken| broken.to_string())?;
    let formatted = match format_page(&text, &settings, &flavor) {
        Ok(formatted) => text_of(name, formatted),
        Err(refusal) => {
            warn(&describe(name, &refusal));
            return Ok(FAILURE);
        }
    };
    let changed = formatted != text;
    if arguments.diff {
        print(&diff(name, &text, &formatted))?;
    } else if !arguments.check {
        print(&formatted)?;
        return Ok(SUCCESS);
    }
    Ok(if changed { FAILURE } else { SUCCESS })
}

/// Format the pages under the paths of `arguments`. A page or a folder that cannot be read or
/// written, and a settings file that is wrong, once, are reported, and the other pages go on.
fn format_pages(arguments: &Arguments) -> Result<u8, String> {
    let dry = arguments.check || arguments.diff;
    let mut tally = Tally::default();
    let mut layouts = Layouts::new(arguments.choices);
    let mut reported = HashSet::new();
    for path in &arguments.paths {
        let found = pages::under(path);
        for (path, error) in &found.unread {
            warn(&format!("{}: {error}", path.display()));
            tally.failed += 1;
        }
        for page in found.pages {
            let name = page.display().to_string();
            let read = pages::read(&page).and_then(|text| {
                let folder = pages::folder_of(&page)?;
                Ok((text, folder, pages::folder_named(path)?))
            });
            let (text, folder, named) = match read {
                Ok(read) => read,
                Err(error) => {
                    warn(&format!("{name}: {error}"));
                    tally.failed += 1;
                    continue;
                }
            };
            let (settings, flavor) = match layouts.of(&folder, &named) {
                Ok(layout) => layout,
                Err(broken) => {
                    if !reported.contains(&broken) {
                        warn(&broken.to_string());
                        reported.insert(broken);
                    }
                    tally.failed += 1;
                    continue;
                }
            };
            let formatted = match format_page(&text, &settings, &flavor) {
                Ok(formatted) => text_of(&name, formatted),
                Err(refusal) => {
                    warn(&describe(&name, &refusal));
                    tally.refused += 1;
                    continue;
                }
            };
            if formatted == text {
                continue;
            }
            if !dry {
                match replace(&page, &text, &formatted) {
                    Ok(Outcome::Replaced) => {}
                    Ok(Outcome::Overtaken) => {
                        warn(&format!(
                            "{name}: changed while it was formatted; left as it is"
                        ));
                        tally.overtaken += 1;
                        continue;
                    }
                    Err(error) => {
                        warn(&format!("{name}: {error}"));
                        tally.failed += 1;
                        continue;
                    }
                }
            }
            tally.changed += 1;
            print(&if arguments.diff {
                diff(&name, &text, &formatted)
            } else {
                format!("{}\n", escaped(&name))
            })?;
        }
    }
    warn(&tally.summary(dry));
    Ok(tally.exit_code(dry))
}

/// Return the text of `formatted`, the page `name`, once a warning names the blocks it keeps as
/// written, when there are any: the line of the first one, and how many.
fn text_of(name: &str, formatted: Formatted) -> String {
    let count = formatted.kept.len();
    if let Some(first) = formatted.kept.first() {
        let line = first.start();
        let (blocks, them) = if count == 1 {
            ("1 block".to_owned(), "it")
        } else {
            (format!("{count} blocks"), "them")
        };
        warn(&format!(
            "{name}:{line}: {blocks} left as written: formatting {them} would change the render"
        ));
    }
    formatted.text
}

/// Return the warning of the page `name` left as written for `refusal`.
fn describe(name: &str, refusal: &Refusal) -> String {
    let line = refusal
        .line()
        .map_or_else(String::new, |line| format!(":{line}"));
    let mut causes = String::new();
    let mut cause = refusal.source();
    while let Some(error) = cause {
        causes = format!("{causes}: {error}");
        cause = error.source();
    }
    format!("{name}{line}: {refusal}{causes}; left as written")
}

/// Return the unified diff of the page `name`.
fn diff(name: &str, before: &str, after: &str) -> String {
    let name = &escaped(name);
    TextDiff::from_lines(before, after)
        .unified_diff()
        .header(name, name)
        .to_string()
}

/// Write `text` to the standard output. A reader that closed it, `head` for one, ends the run.
fn print(text: &str) -> Result<(), String> {
    let mut output = io::stdout().lock();
    output
        .write_all(text.as_bytes())
        .and_then(|()| output.flush())
        .map_err(|error| format!("standard output: {error}"))
}

/// Return `text`, a name or a message, its control characters escaped: a terminal would obey them.
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

/// Write `message` to the standard error, on a line of its own.
pub(super) fn warn(message: &str) {
    // Nothing is left to report on once the standard error is closed.
    let _ = writeln!(io::stderr(), "markmot: {}", escaped(message));
}
