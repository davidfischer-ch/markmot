//! `markmot explain`.

use std::fmt::Write as _;

use clap::Args;

use super::output::{show, warn};
use super::{SUCCESS, USAGE};
use crate::{ByDefault, CHECKS, Check, UnknownCheck};

/// The arguments of `markmot explain`.
#[derive(Args, Debug)]
pub(crate) struct Arguments {
    /// The name of a check or its code, such as image-description or MD045. Without it, list the
    /// checks.
    #[arg(value_name = "NAME", value_parser = named)]
    check: Option<&'static Check>,
}

/// Return the check `name` names.
fn named(name: &str) -> Result<&'static Check, UnknownCheck> {
    Check::named(name).ok_or_else(|| UnknownCheck::of(name))
}

/// Run `markmot explain` and return its exit code.
pub(crate) fn run(arguments: &Arguments) -> u8 {
    let text = arguments.check.map_or_else(list, description);
    match show(&text) {
        Ok(_) => SUCCESS,
        Err(message) => {
            warn(&message);
            USAGE
        }
    }
}

/// Return a line for each check: its name, its code, whether it runs by default, its summary.
fn list() -> String {
    let width = |texts: &mut dyn Iterator<Item = &str>| texts.map(str::len).max().unwrap_or(0);
    let names = width(&mut CHECKS.iter().map(|check| check.name));
    let defaults = width(&mut CHECKS.iter().map(|check| check.by_default.as_str()));
    let mut lines = String::new();
    for check in CHECKS {
        let code = check.code.unwrap_or("-");
        let default = check.by_default.as_str();
        let (name, summary) = (check.name, check.summary);
        writeln!(
            lines,
            "{name:names$}  {code:5}  {default:defaults$}  {summary}"
        )
        .expect("a string takes any text");
    }
    lines
}

/// Return what is said of `check`: its reason, and both examples indented.
fn description(check: &Check) -> String {
    let code = check
        .code
        .map_or_else(String::new, |code| format!(" ({code})"));
    let default = match check.by_default {
        ByDefault::On => "It is on by default.",
        ByDefault::Off => "It is off by default.",
        ByDefault::OnMkDocs => {
            "It is on by default on the pages of a MkDocs site without pymdownx.magiclink."
        }
        ByDefault::WithSettings => "It runs once markmot.toml has its settings.",
    };
    let indented = |page: &str| -> String {
        page.lines()
            .map(|line| match line {
                "" => "\n".to_owned(),
                line => format!("    {line}\n"),
            })
            .collect()
    };
    let settings = check.settings.map_or_else(String::new, |settings| {
        format!(
            "The settings of this example, in markmot.toml:\n\n{}\n",
            indented(settings)
        )
    });
    format!(
        "{}{code}: {}. {default}\n\n{}\n\n{settings}With the mistake:\n\n{}\nCorrected:\n\n{}",
        check.name,
        check.summary,
        check.reason,
        indented(check.bad),
        indented(check.good),
    )
}
