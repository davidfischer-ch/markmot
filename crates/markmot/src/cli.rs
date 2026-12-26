//! The command `markmot`: what it takes, and what its exit code means.
//!
//! 0: every page is formatted, or left as written with a warning. 1: a page would change under
//! `--check` or `--diff`, the page of the standard input cannot be formatted, or a page changed on
//! disk meanwhile. 2: a file or a folder cannot be read or written, a setting or an argument is
//! wrong, or the command stopped on a panic.

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod attributes;
mod config;
mod fmt;
mod pages;
mod replace;

use std::ffi::OsString;
use std::panic::{self, AssertUnwindSafe};

use clap::{Parser, Subcommand};

use crate::refusal::panic_message;

/// The exit code of a run that did what it was asked.
const SUCCESS: u8 = 0;
/// The exit code of a page that would change, or that cannot be formatted.
const FAILURE: u8 = 1;
/// The exit code of a wrong file, setting or argument, and of a panic.
const USAGE: u8 = 2;

/// Format Markdown pages, and leave a page as written when its render would change.
#[derive(Debug, Parser)]
#[command(name = "markmot", bin_name = "markmot", version)]
struct Arguments {
    /// What to run.
    #[command(subcommand)]
    command: Command,
}

/// A subcommand.
#[derive(Debug, Subcommand)]
enum Command {
    /// Format pages in place, or a page from the standard input to the standard output.
    Fmt(fmt::Arguments),
}

/// Run the command line `arguments`, the name of the command first, and return its exit code. What
/// is wrong with it goes to the standard error, a panic included, unless the program is built with
/// `panic = "abort"`.
///
/// ```
/// assert_eq!(markmot::cli::run(["markmot", "fmt", "--check", "no-such-page.md"]), 2);
/// ```
pub fn run(arguments: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> u8 {
    guarded(|| run_unguarded(arguments))
}

/// Return the exit code `run` returns, or the one of a failure when it panics, the message of which
/// goes to the standard error.
fn guarded(run: impl FnOnce() -> u8) -> u8 {
    panic::catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|payload| {
        let message = panic_message(payload.as_ref());
        fmt::warn(&format!("stopped on a panic: {message}"));
        USAGE
    })
}

/// Run the command line `arguments` as `run` does, a panic let through.
fn run_unguarded(arguments: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> u8 {
    match Arguments::try_parse_from(arguments) {
        Ok(Arguments {
            command: Command::Fmt(arguments),
        }) => fmt::run(&arguments),
        Err(error) => {
            // Nothing is left to report on once the standard error is closed.
            let _ = error.print();
            // The help and the version, which are no error, are written this way too.
            if error.use_stderr() { USAGE } else { SUCCESS }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that hands its own arguments over may bear another name.
    #[test]
    fn the_command_is_named_markmot_whatever_its_first_argument() {
        let help = Arguments::try_parse_from(["python", "fmt", "--help"]).unwrap_err();
        assert!(help.to_string().contains("Usage: markmot fmt"), "{help}");
    }

    #[test]
    fn a_panic_is_an_exit_code() {
        assert_eq!(guarded(|| panic!("a promise broke")), USAGE);
        assert_eq!(guarded(|| FAILURE), FAILURE);
    }

    #[test]
    fn a_run_returns_its_exit_code() {
        for (arguments, code) in [
            (["markmot", "--version"], SUCCESS),
            (["markmot", "--help"], SUCCESS),
            (["markmot", "--wrong"], USAGE),
            (["markmot", "wrong"], USAGE),
        ] {
            assert_eq!(run(arguments), code, "{arguments:?}");
        }
    }
}
