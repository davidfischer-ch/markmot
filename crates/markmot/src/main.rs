//! The command `markmot`.

use std::process::ExitCode;

fn main() -> ExitCode {
    markmot::cli::run(std::env::args_os()).into()
}
