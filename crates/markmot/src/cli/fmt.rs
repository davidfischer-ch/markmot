//! `markmot fmt`.

use std::error::Error;
use std::path::PathBuf;

use clap::Args;
use similar::TextDiff;

use super::config::{Choices, Layouts};
use super::inputs::{self, Input};
use super::output::{counted, escaped, print, warn};
use super::replace::{Outcome, replace};
use super::{FAILURE, SUCCESS, USAGE};
use crate::{Formatted, Refusal, format_page};

/// The arguments of `markmot fmt`.
#[derive(Args, Debug)]
pub(crate) struct Arguments {
    /// List the pages that would change, without writing them. Exit with 1 if there are any, or if a
    /// page cannot be formatted.
    #[arg(long)]
    check: bool,
    /// Show what would change, without writing it. Exit with 1 as --check does.
    #[arg(long)]
    diff: bool,
    /// The settings given on the command line, which take precedence over a file's.
    #[command(flatten)]
    choices: Choices,
    /// Files to format, or folders with .md and .markdown files. Use - to read standard input and
    /// write standard output.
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
        let verb = if dry { "would change" } else { "changed" };
        let mut summary = format!("{} {verb}", counted(self.changed, "page"));
        let left = self.refused + self.overtaken + self.failed;
        if left > 0 {
            summary = format!("{summary}, {} left as written", counted(left, "page"));
        }
        summary
    }
}

/// Run `markmot fmt` and return its exit code.
pub(crate) fn run(arguments: &Arguments) -> u8 {
    let result = inputs::are_standard_input(&arguments.paths).and_then(|standard_input| {
        if standard_input {
            format_standard_input(arguments)
        } else {
            format_pages(arguments)
        }
    });
    result.unwrap_or_else(|message| {
        warn(&message);
        USAGE
    })
}

/// Format the page of the standard input to the standard output, which stays empty when the page
/// cannot be formatted.
fn format_standard_input(arguments: &Arguments) -> Result<u8, String> {
    let Input {
        path, text, layout, ..
    } = inputs::standard(Layouts::new(arguments.choices))?;
    let name = &path.display().to_string();
    let formatted = match format_page(&text, &layout.settings, &layout.flavor) {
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

/// Format the pages under the paths of `arguments`.
fn format_pages(arguments: &Arguments) -> Result<u8, String> {
    let dry = arguments.check || arguments.diff;
    let mut tally = Tally::default();
    let layouts = Layouts::new(arguments.choices);
    let unread = inputs::each(&arguments.paths, layouts, |input| {
        format_one(input, arguments, &mut tally)
    })?;
    tally.failed += unread;
    warn(&tally.summary(dry));
    Ok(tally.exit_code(dry))
}

/// Format the page `input` as `arguments` say, and count it in `tally`. One that cannot be
/// formatted or written is reported.
fn format_one(input: &Input, arguments: &Arguments, tally: &mut Tally) -> Result<(), String> {
    let Input {
        path, text, layout, ..
    } = input;
    let name = &path.display().to_string();
    let formatted = match format_page(text, &layout.settings, &layout.flavor) {
        Ok(formatted) => text_of(name, formatted),
        Err(refusal) => {
            warn(&describe(name, &refusal));
            tally.refused += 1;
            return Ok(());
        }
    };
    if formatted == *text {
        return Ok(());
    }
    if !arguments.check && !arguments.diff {
        match replace(path, text, &formatted) {
            Ok(Outcome::Replaced) => {}
            Ok(Outcome::Overtaken) => {
                warn(&overtaken(name));
                tally.overtaken += 1;
                return Ok(());
            }
            Err(error) => {
                warn(&format!("{name}: {error}"));
                tally.failed += 1;
                return Ok(());
            }
        }
    }
    tally.changed += 1;
    print(&if arguments.diff {
        diff(name, text, &formatted)
    } else {
        format!("{}\n", escaped(name))
    })
}

/// Return the text of `formatted`, the page `name`, once a warning names the blocks it keeps as
/// written, when there are any.
fn text_of(name: &str, formatted: Formatted) -> String {
    if let Some(warning) = kept(name, &formatted) {
        warn(&warning);
    }
    formatted.text
}

/// Return the warning of the blocks `formatted`, the page `name`, keeps as written, `None` when
/// there are none: the line of the first one, and how many.
pub(super) fn kept(name: &str, formatted: &Formatted) -> Option<String> {
    let count = formatted.kept.len();
    let line = formatted.kept.first()?.start();
    let (blocks, them) = if count == 1 {
        ("1 block".to_owned(), "it")
    } else {
        (format!("{count} blocks"), "them")
    };
    Some(format!(
        "{name}:{line}: {blocks} left as written: formatting {them} would change the render"
    ))
}

/// Return the warning of the page `name` that another program changed.
pub(super) fn overtaken(name: &str) -> String {
    format!("{name}: changed while it was formatted; left as it is")
}

/// Return the warning of the page `name` left as written for `refusal`.
pub(super) fn describe(name: &str, refusal: &Refusal) -> String {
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
