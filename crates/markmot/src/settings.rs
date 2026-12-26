//! What a user sets of the layout, with the defaults.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

/// The layout a page is written in.
///
/// ```
/// use markmot::{Bullet, LineWidth, Settings};
///
/// let settings = Settings::default()
///     .with_line_width(LineWidth::new(80)?)
///     .with_bullet(Bullet::Dash);
/// assert_eq!(settings.line_width.columns(), Some(80));
/// # Ok::<(), markmot::SettingError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Settings {
    /// The width prose is filled to, and the one an aligned table fits in.
    pub line_width: LineWidth,
    /// The marker of an unordered list's items, at every level.
    pub bullet: Bullet,
    /// The blank lines above a heading of level 1 or 2; a deeper one takes one.
    pub blank_lines_before_heading: HeadingGap,
}

impl Settings {
    /// Return the settings with `line_width` in place of theirs.
    #[must_use]
    pub fn with_line_width(self, line_width: LineWidth) -> Self {
        Self { line_width, ..self }
    }

    /// Return the settings with `bullet` in place of theirs.
    #[must_use]
    pub fn with_bullet(self, bullet: Bullet) -> Self {
        Self { bullet, ..self }
    }

    /// Return the settings with `blank_lines_before_heading` in place of theirs.
    #[must_use]
    pub fn with_blank_lines_before_heading(self, blank_lines_before_heading: HeadingGap) -> Self {
        Self {
            blank_lines_before_heading,
            ..self
        }
    }
}

/// The characters a line of prose holds at most, or no limit, each line of a paragraph then staying
/// as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineWidth(Option<usize>);

impl LineWidth {
    /// No limit: no line of prose is broken or joined, and every table is aligned.
    pub const OFF: Self = Self(None);

    /// The narrowest width, and the least prose is filled to beside its indentation: with less, its
    /// lines stay as typed.
    pub const MINIMUM: usize = 20;

    /// The setting's name in a configuration file.
    const NAME: &str = "line-width";

    /// Return the width of `columns` characters.
    ///
    /// # Errors
    ///
    /// Fewer than [`LineWidth::MINIMUM`].
    pub fn new(columns: usize) -> Result<Self, SettingError> {
        if columns < Self::MINIMUM {
            return Err(Self::error(&columns.to_string()));
        }
        Ok(Self(Some(columns)))
    }

    /// Return the width in characters, `None` without a limit.
    #[must_use]
    pub fn columns(self) -> Option<usize> {
        self.0
    }

    /// Return the error of `value`, which is no width.
    fn error(value: &str) -> SettingError {
        let takes = format!("a number from {} up", Self::MINIMUM);
        SettingError {
            takes_none: true,
            ..SettingError::new(Self::NAME, takes, value)
        }
    }

    /// Return the width left behind a prefix of `length` characters.
    pub(crate) fn behind(self, length: usize) -> Self {
        Self(self.0.map(|columns| columns.saturating_sub(length)))
    }

    /// Return the width to fill prose to, its lines indented by `indent` characters, `None` for
    /// lines to be left as typed: no limit, or under `MINIMUM` characters beside the indentation.
    pub(crate) fn filled(self, indent: usize) -> Option<usize> {
        self.0
            .filter(|columns| columns.saturating_sub(indent) >= Self::MINIMUM)
    }
}

impl Default for LineWidth {
    fn default() -> Self {
        Self(Some(100))
    }
}

impl FromStr for LineWidth {
    type Err = SettingError;

    /// Return the width `text` gives: a number of characters, or `false` for no limit.
    fn from_str(text: &str) -> Result<Self, SettingError> {
        if text == "false" {
            return Ok(Self::OFF);
        }
        let columns = text.parse().map_err(|_| Self::error(text))?;
        Self::new(columns)
    }
}

/// The marker of an unordered list's items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Bullet {
    /// `*`.
    #[default]
    Star,
    /// `-`.
    Dash,
}

impl Bullet {
    /// Return the marker.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Star => "*",
            Self::Dash => "-",
        }
    }
}

impl FromStr for Bullet {
    type Err = SettingError;

    /// Return the bullet `text` is.
    fn from_str(text: &str) -> Result<Self, SettingError> {
        [Self::Star, Self::Dash]
            .into_iter()
            .find(|bullet| bullet.as_str() == text)
            .ok_or_else(|| SettingError::new("bullet", "* or -".to_owned(), text))
    }
}

/// The blank lines above a heading of level 1 or 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeadingGap {
    /// One, as above any other block.
    One,
    /// Two, which set the sections of a page apart.
    #[default]
    Two,
}

impl HeadingGap {
    /// Return the count of blank lines.
    #[must_use]
    pub fn lines(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }
}

impl FromStr for HeadingGap {
    type Err = SettingError;

    /// Return the gap of the count `text` gives.
    fn from_str(text: &str) -> Result<Self, SettingError> {
        [Self::One, Self::Two]
            .into_iter()
            .find(|gap| gap.lines().to_string() == text)
            .ok_or_else(|| {
                SettingError::new("blank-lines-before-heading", "1 or 2".to_owned(), text)
            })
    }
}

/// A value a setting does not take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingError {
    /// The setting, as a configuration file names it.
    setting: &'static str,
    /// What the setting takes.
    takes: String,
    /// Whether it takes `false` too, for none.
    takes_none: bool,
    /// The value given.
    value: String,
}

impl SettingError {
    /// Return the error of `value` given to `setting`, which `takes` others.
    fn new(setting: &'static str, takes: String, value: &str) -> Self {
        Self {
            setting,
            takes,
            takes_none: false,
            value: value.to_owned(),
        }
    }

    /// Return the name of the setting in a configuration file: `line-width`.
    #[must_use]
    pub fn setting(&self) -> &'static str {
        self.setting
    }

    /// Return the values the setting takes, as any caller writes them: `* or -`, `a number from 20
    /// up`.
    #[must_use]
    pub fn takes(&self) -> &str {
        &self.takes
    }

    /// Return whether the setting can be turned off beside: `false` in a configuration file,
    /// [`LineWidth::OFF`] in a program.
    #[must_use]
    pub fn takes_none(&self) -> bool {
        self.takes_none
    }

    /// Return the value given.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for SettingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            setting,
            takes,
            takes_none,
            value,
        } = self;
        let none = if *takes_none { ", or false" } else { "" };
        write!(formatter, "{setting} takes {takes}{none}, not {value}")
    }
}

impl Error for SettingError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_out_of_range_is_an_error_naming_what_the_setting_takes() {
        assert_eq!("20".parse::<LineWidth>().unwrap().columns(), Some(20));
        assert_eq!("false".parse::<LineWidth>().unwrap(), LineWidth::OFF);
        let message = |error: SettingError| error.to_string();
        assert_eq!(
            message("19".parse::<LineWidth>().unwrap_err()),
            "line-width takes a number from 20 up, or false, not 19"
        );
        assert_eq!(
            message("+".parse::<Bullet>().unwrap_err()),
            "bullet takes * or -, not +"
        );
        assert_eq!(
            message("0".parse::<HeadingGap>().unwrap_err()),
            "blank-lines-before-heading takes 1 or 2, not 0"
        );
        let error = "+".parse::<Bullet>().unwrap_err();
        assert_eq!(
            (error.setting(), error.takes(), error.value()),
            ("bullet", "* or -", "+")
        );
        assert!(!error.takes_none());
        let error = LineWidth::new(19).unwrap_err();
        assert_eq!(error.takes(), "a number from 20 up");
        assert!(error.takes_none());
    }
}
