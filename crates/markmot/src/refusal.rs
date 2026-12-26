//! Why a page is left as it is.

use std::any::Any;
use std::error::Error;
use std::fmt;

use crate::blocks::MAX_NESTING;
use crate::jinja::Rejected;
use crate::verify::Difference;

/// Why a page is left as it is.
#[derive(Debug)]
#[non_exhaustive]
pub enum Refusal {
    /// Its Jinja cannot be read.
    Jinja(Rejected),
    /// Formatting would change what it renders.
    Render(Difference),
    /// A carriage return no line feed follows ends one of its lines, this one: CommonMark reads it
    /// as a line ending, and most editors do not show it.
    CarriageReturn {
        /// The line, counted from 1.
        line: usize,
    },
    /// Its admonitions nest past the 32 levels the check reads.
    Nesting {
        /// The line of the first one past them, counted from 1.
        line: usize,
    },
    /// A panic stopped the formatter or a parser it calls, with this message.
    Panic(String),
}

impl Refusal {
    /// Return the refusal of a page whose formatting ended on a panic of `payload`.
    pub(crate) fn from_panic(payload: &(dyn Any + Send)) -> Self {
        let message = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("no message");
        Self::Panic(message.to_owned())
    }

    /// Return the line of the page the refusal names, counted from 1, if it names one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Jinja(rejected) => rejected.line,
            Self::Render(difference) => Some(difference.line),
            Self::CarriageReturn { line } | Self::Nesting { line } => Some(*line),
            Self::Panic(_) => None,
        }
    }
}

impl fmt::Display for Refusal {
    /// Write the reason, without the line.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Jinja(rejected) => write!(formatter, "Jinja: {}", rejected.message),
            Self::Render(difference) => {
                write!(
                    formatter,
                    "formatting would change its render ({difference})"
                )
            }
            Self::CarriageReturn { .. } => {
                formatter.write_str("a carriage return without a line feed ends a line")
            }
            Self::Nesting { .. } => {
                write!(formatter, "admonitions nested past {MAX_NESTING} levels")
            }
            Self::Panic(message) => {
                write!(formatter, "the formatter stopped on a panic: {message}")
            }
        }
    }
}

impl Error for Refusal {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Jinja(rejected) => Some(rejected),
            Self::Render(difference) => Some(difference),
            Self::CarriageReturn { .. } | Self::Nesting { .. } | Self::Panic(_) => None,
        }
    }
}
