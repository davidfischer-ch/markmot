//! The command line: what it takes, and what its exit code means.
//!
//! 0: every page is formatted, or left as written with a warning. 1: a page would change under
//! `--check` or `--diff`, the page of the standard input cannot be formatted, or a page changed on
//! disk meanwhile. 2: a file or a folder cannot be read or written, or a setting or an argument is
//! wrong.

mod config;
mod fmt;
mod pages;
mod replace;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Format Markdown pages, and leave a page as written when its render would change.
#[derive(Debug, Parser)]
#[command(version)]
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

/// Run the command line of the process and return its exit code.
pub(crate) fn run() -> ExitCode {
    match Arguments::parse().command {
        Command::Fmt(arguments) => fmt::run(&arguments),
    }
}
