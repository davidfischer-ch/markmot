//! Why a page is left as it is.

use std::any::Any;
use std::error::Error;
use std::fmt;

use crate::blocks::MAX_NESTING;
use crate::jinja::Rejected;
use crate::verify::Difference;

/// Why a page is left as it is.
///
/// Its message is its own alone: that of the [`source`](Error::source) gives what was found.
#[derive(Debug)]
#[non_exhaustive]
pub enum Refusal {
    /// Its Jinja cannot be read.
    Jinja(Rejected),
    /// Formatting would change what it renders.
    Render(Difference),
    /// A carriage return no line feed follows ends one of its lines, this one: CommonMark reads it
    /// as a line ending, and most editors do not show it.
    #[non_exhaustive]
    CarriageReturn {
        /// The line, counted from 1.
        line: usize,
    },
    /// Its admonitions nest past the 32 levels the check reads.
    #[non_exhaustive]
    Nesting {
        /// The line of the first one past them, counted from 1.
        line: usize,
    },
    /// Its text would be over ten times as long once formatted.
    Length,
    /// Its text changes again each time it is formatted.
    #[non_exhaustive]
    Unsettled {
        /// Why the text formatted cannot be formatted in turn, when it is refused, its line one of
        /// that text.
        cause: Option<Box<Self>>,
    },
    /// A panic stopped the formatter or a parser it calls, with this message.
    Panic(String),
}

impl Refusal {
    /// Return the refusal of a page whose formatting ended on a panic of `payload`.
    pub(crate) fn from_panic(payload: &(dyn Any + Send)) -> Self {
        Self::Panic(panic_message(payload))
    }

    /// Return the line of the page the refusal names, counted from 1, if it names one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Jinja(rejected) => rejected.line,
            Self::Render(difference) => Some(difference.line),
            Self::CarriageReturn { line } | Self::Nesting { line } => Some(*line),
            Self::Length | Self::Unsettled { .. } | Self::Panic(_) => None,
        }
    }
}

impl From<Rejected> for Refusal {
    fn from(rejected: Rejected) -> Self {
        Self::Jinja(rejected)
    }
}

/// Return the message of a panic of `payload`.
pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("no message")
        .to_owned()
}

impl fmt::Display for Refusal {
    /// Write the reason, without the line nor what the source holds.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Jinja(_) => formatter.write_str("its Jinja cannot be read"),
            Self::Render(_) => formatter.write_str("formatting would change its render"),
            Self::CarriageReturn { .. } => {
                formatter.write_str("a carriage return without a line feed ends a line")
            }
            Self::Nesting { .. } => {
                write!(formatter, "admonitions nested past {MAX_NESTING} levels")
            }
            Self::Length => {
                formatter.write_str("formatting would make its text over ten times as long")
            }
            Self::Unsettled { .. } => {
                formatter.write_str("its text changes again each time it is formatted")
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
            Self::Unsettled { cause } => cause.as_deref().map(|cause| cause as _),
            Self::CarriageReturn { .. } | Self::Nesting { .. } | Self::Length | Self::Panic(_) => {
                None
            }
        }
    }
}
