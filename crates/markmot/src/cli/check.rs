//! `markmot check`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};

use super::config::{Choices, Layouts};
use super::inputs::{self, Input};
use super::output::{Reader, counted, escaped, show, warn};
use super::{FAILURE, SUCCESS, USAGE};
use crate::Finding;
use crate::check::check_caught;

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
    let mut stopped = 0;
    let mut treat = |input: &Input| {
        let layout = &input.layout;
        match check_caught(&input.text, &layout.checks, &layout.flavor) {
            Ok(findings) => {
                found.insert(input.path.to_path_buf(), findings);
            }
            Err(message) => {
                let name = input.path.display();
                warn(&format!("{name}: stopped on a panic: {message}"));
                stopped += 1;
            }
        }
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
    let reader = show(&match arguments.format {
        Format::Text => lines(&found),
        Format::Json => json(&found),
    })?;
    let mistakes = found.values().map(Vec::len).sum();
    let failed = unread + stopped;
    if !standard_input && reader == Reader::Listening {
        let pages = counted(found.len(), "page");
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
            control if control.is_control() => {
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
