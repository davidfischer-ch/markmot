//! The command `markmot`: what it takes, and what its exit code means.
//!
//! 0: every page is formatted, or left as written with a warning, or no page has a mistake. 1: a
//! page would change under `--check` or `--diff`, the page of the standard input cannot be
//! formatted, a page changed on disk meanwhile, or a page has a mistake. 2: a file or a folder
//! cannot be read or written, a setting or an argument is wrong, or the command stopped on a panic.
//! `markmot hook` has its own exit codes, which the agent's tool reads, and `markmot server` those
//! of the Language Server Protocol.

use std::ffi::OsString;
use std::panic::{self, AssertUnwindSafe};

use clap::{Parser, Subcommand};

use crate::refusal::panic_message;
#[cfg(test)]
pub(crate) use config::checks_in;

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod attributes;
mod check;
mod config;
mod disk;
mod explain;
mod fmt;
mod hook;
mod inputs;
mod output;
mod pages;
mod replace;
mod server;

/// The exit code of a run that did what it was asked.
const SUCCESS: u8 = 0;
/// The exit code of a page that would change, that cannot be formatted, or that has a mistake.
const FAILURE: u8 = 1;
/// The exit code of a wrong file, setting or argument, and of a panic.
const USAGE: u8 = 2;

/// Format Markdown files without changing how they render, and report their mistakes.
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
    /// Format files and folders.
    Fmt(fmt::Arguments),
    /// Report the mistakes of files and folders, without changing them.
    Check(check::Arguments),
    /// Explain a check, with an example.
    Explain(explain::Arguments),
    /// Format the page an AI agent has just edited, and report its mistakes to the agent. The agent's
    /// tool runs this command, and sends JSON on the standard input.
    Hook,
    /// Format and check the pages open in an editor. The editor runs this command, and exchanges
    /// messages with it on the standard input and output.
    Server {
        /// Nothing: several editors add this argument by themselves.
        #[arg(long, hide = true)]
        stdio: bool,
    },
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
        output::warn(&format!("stopped on a panic: {message}"));
        USAGE
    })
}

/// Run the command line `arguments` as `run` does, a panic let through.
fn run_unguarded(arguments: impl IntoIterator<Item = impl Into<OsString> + Clone>) -> u8 {
    match Arguments::try_parse_from(arguments) {
        Ok(Arguments { command }) => match command {
            Command::Fmt(arguments) => fmt::run(&arguments),
            Command::Check(arguments) => check::run(&arguments),
            Command::Explain(arguments) => explain::run(&arguments),
            Command::Hook => hook::run(),
            Command::Server { stdio: _ } => server::run(),
        },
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
