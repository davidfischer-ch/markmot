//! The Python module `markmot._markmot`, whose names the package `markmot` exports.

use std::error::Error;
use std::ffi::OsString;
use std::str::FromStr;

use markmot::{Bullet, Flavor, HeadingGap, LineWidth, Refusal, SettingError, Settings, SiteError};
use pyo3::exceptions::{PyTypeError, PyUnicodeEncodeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyInt, PyString};

pyo3::create_exception!(
    markmot,
    RefusedError,
    PyValueError,
    "A text to be kept as typed: formatting it would change its render, or it cannot be read.\n\n\
     `line` is the line at fault, counted from 1, or None when it is not known."
);

/// What a text UTF-8 cannot hold is refused for.
const SURROGATE: &str = "a surrogate alone, which is no character";

/// Why a text is not formatted.
enum Failure {
    /// The text is to be kept as typed.
    Refused(Refusal),
    /// The `mkdocs.yml` given cannot be used.
    Site(SiteError),
}

impl Failure {
    /// Return the exception it raises.
    fn raised(&self, py: Python<'_>) -> PyErr {
        match self {
            Self::Refused(refusal) => {
                let mut message = refusal.to_string();
                let mut cause = refusal.source();
                while let Some(error) = cause {
                    message = format!("{message}: {error}");
                    cause = error.source();
                }
                refused(py, &message, refusal.line())
            }
            Self::Site(error) => wrong_site(py, &error.to_string(), error.line()),
        }
    }
}

/// Return the `RefusedError` of `message`, which names `line`.
fn refused(py: Python<'_>, message: &str, line: Option<usize>) -> PyErr {
    let refusal = RefusedError::new_err(message.to_owned());
    match refusal.value(py).setattr("line", line) {
        Ok(()) => refusal,
        Err(error) => error,
    }
}

/// Return the `ValueError` of a wrong `mkdocs.yml`: `message` is the reason, `line` the place.
fn wrong_site(_: Python<'_>, message: &str, line: Option<usize>) -> PyErr {
    let line = line.map_or_else(String::new, |line| format!(", line {line}"));
    PyValueError::new_err(format!("mkdocs{line}: {message}"))
}

/// Return what `text` holds, or the exception `raised` makes of the line of its first surrogate.
fn read<'a>(
    text: &'a Bound<'_, PyString>,
    raised: fn(Python<'_>, &str, Option<usize>) -> PyErr,
) -> PyResult<&'a str> {
    let py = text.py();
    text.to_str().or_else(|error| {
        if !error.is_instance_of::<PyUnicodeEncodeError>(py) {
            return Err(error);
        }
        let start = error.value(py).getattr("start")?;
        // Of `str` itself: a subclass may count otherwise.
        let strings = py.get_type::<PyString>();
        let above: usize = strings
            .call_method1("count", (text, "\n", 0, start))?
            .extract()?;
        let raised = raised(py, SURROGATE, Some(above + 1));
        raised.set_cause(py, Some(error));
        Err(raised)
    })
}

/// Return the setting `text`, read from `value`, gives to the argument `name`. A value of another
/// type gives no text, a `TypeError`. `quote` stands around the values the setting takes, as Python
/// writes them.
fn setting<T: FromStr<Err = SettingError>>(
    name: &str,
    value: &Bound<'_, PyAny>,
    text: Option<&str>,
    quote: &str,
) -> PyResult<T> {
    text.unwrap_or_default()
        .parse()
        .map_err(|error: SettingError| {
            let values = error.takes().split(" or ");
            let takes: Vec<String> = values
                .map(|taken| format!("{quote}{taken}{quote}"))
                .collect();
            let takes = takes.join(" or ");
            let none = if error.takes_none() { ", or None" } else { "" };
            match value.repr() {
                Ok(value) => {
                    let message = format!("{name} takes {takes}{none}, not {value}");
                    if text.is_some() {
                        PyValueError::new_err(message)
                    } else {
                        PyTypeError::new_err(message)
                    }
                }
                Err(error) => error,
            }
        })
}

/// Return the digits of `value`, those of its number for a member of an enumeration, `None` when it
/// is no number. A `bool` gives its name.
fn digits(value: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
    let Ok(number) = value.cast::<PyInt>() else {
        return Ok(None);
    };
    if number.is_instance_of::<PyBool>() {
        return number.repr()?.extract().map(Some);
    }
    let integers = value.py().get_type::<PyInt>();
    integers
        .call_method1("__repr__", (number,))?
        .extract()
        .map(Some)
}

/// Return the width `value` gives, no limit for `None`.
fn line_width(value: &Bound<'_, PyAny>) -> PyResult<LineWidth> {
    if value.is_none() {
        return Ok(LineWidth::OFF);
    }
    setting("line_width", value, digits(value)?.as_deref(), "")
}

/// Return the marker `value` gives.
fn bullet(value: &Bound<'_, PyAny>) -> PyResult<Bullet> {
    let marker = value.cast::<PyString>().ok();
    let marker = marker.map(|marker| marker.to_string_lossy());
    setting("bullet", value, marker.as_deref(), "'")
}

/// Return the blank lines `value` gives.
fn heading_gap(value: &Bound<'_, PyAny>) -> PyResult<HeadingGap> {
    let name = "blank_lines_before_heading";
    setting(name, value, digits(value)?.as_deref(), "")
}

/// Return `value`, given to an argument which `takes` a `str`, or the `TypeError` naming its type:
/// it may be long.
fn string<'py>(value: &Bound<'py, PyAny>, takes: &str) -> PyResult<Bound<'py, PyString>> {
    value.cast::<PyString>().cloned().or_else(|_| {
        let name = value.get_type().name()?;
        Err(PyTypeError::new_err(format!("{takes}, not {name}")))
    })
}

/// Return the page `value` gives.
fn page<'py>(value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyString>> {
    string(value, "text takes a str")
}

/// Return the text of a `mkdocs.yml` `value` gives, none for `None`.
fn site<'py>(value: &Bound<'py, PyAny>) -> PyResult<Option<Bound<'py, PyString>>> {
    if value.is_none() {
        return Ok(None);
    }
    string(value, "mkdocs takes a str, or None").map(Some)
}

/// Return `text`, a Markdown page, laid out anew: it renders the same as before.
///
/// * `line_width`: the characters a line of prose holds at most, from 20 up, or None to keep the
///   lines of each paragraph as typed.
/// * `bullet`: the marker of unordered lists, `*` or `-`.
/// * `blank_lines_before_heading`: the blank lines above a heading of level 1 or 2, 1 or 2.
/// * `mkdocs`: the text of a `mkdocs.yml`, whose extensions and Jinja delimiters are then those
///   of the page. No file is read: the text of one that inherits from another is an error.
///
/// Raise `RefusedError`, a `ValueError`, for a text to be kept as typed, and `ValueError` for a
/// setting that is wrong. The other threads run while the text is formatted.
#[expect(
    clippy::needless_pass_by_value,
    reason = "pyo3 gives a value `from_py_with` returns"
)]
#[pyfunction]
#[pyo3(
    signature = (
        text,
        *,
        line_width = LineWidth::default(),
        bullet = Bullet::default(),
        blank_lines_before_heading = HeadingGap::default(),
        mkdocs = None,
    ),
    text_signature = "(text, *, line_width=100, bullet='*', blank_lines_before_heading=2, \
                      mkdocs=None)"
)]
fn format(
    #[pyo3(from_py_with = page)] text: Bound<'_, PyString>,
    #[pyo3(from_py_with = line_width)] line_width: LineWidth,
    #[pyo3(from_py_with = bullet)] bullet: Bullet,
    #[pyo3(from_py_with = heading_gap)] blank_lines_before_heading: HeadingGap,
    #[pyo3(from_py_with = site)] mkdocs: Option<Bound<'_, PyString>>,
) -> PyResult<String> {
    let py = text.py();
    let page = read(&text, refused)?;
    let site = mkdocs
        .as_ref()
        .map(|site| read(site, wrong_site))
        .transpose()?;
    let settings = Settings::default()
        .with_line_width(line_width)
        .with_bullet(bullet)
        .with_blank_lines_before_heading(blank_lines_before_heading);
    py.detach(|| {
        let flavor = site
            .map_or_else(|| Ok(Flavor::default()), Flavor::from_mkdocs)
            .map_err(Failure::Site)?;
        markmot::format(page, &settings, &flavor).map_err(Failure::Refused)
    })
    .map_err(|failure| failure.raised(py))
}

/// Run the command `markmot` on the arguments of the process, and return its exit code.
#[pyfunction]
fn run_command(py: Python<'_>) -> PyResult<u8> {
    let arguments: Vec<OsString> = py.import("sys")?.getattr("argv")?.extract()?;
    // Python's own handler waits for the return to its code: without it, an interrupt ends the run
    // at once. Any other one is the caller's.
    let signal = py.import("signal")?;
    let interrupt = signal.getattr("SIGINT")?;
    let handler = signal.call_method1("getsignal", (&interrupt,))?;
    if handler.is(signal.getattr("default_int_handler")?) {
        signal.call_method1("signal", (interrupt, signal.getattr("SIG_DFL")?))?;
    }
    Ok(markmot::cli::run(arguments))
}

/// The compiled part of the package `markmot`.
#[pymodule]
mod _markmot {
    use pyo3::prelude::*;

    #[pymodule_export]
    use super::{RefusedError, format, run_command};

    /// Add what no function holds: the version, and the line of an error made without one.
    #[pymodule_init]
    fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
        let py = module.py();
        py.get_type::<RefusedError>().setattr("line", py.None())?;
        module.add("__version__", env!("CARGO_PKG_VERSION"))
    }
}
