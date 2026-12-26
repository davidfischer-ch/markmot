//! What a user sets of the layout, with the defaults.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

/// The layout a page is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The width prose is filled to, and the one an aligned table fits in.
    pub line_width: LineWidth,
    /// The marker of an unordered list's items, at every level.
    pub bullet: Bullet,
    /// The blank lines above a heading of level 1 or 2; a deeper one takes one.
    pub blank_lines_before_heading: HeadingGap,
}

/// The characters a line of prose holds at most, or no limit, each line of a paragraph then staying
/// as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineWidth(Option<usize>);

impl LineWidth {
    /// No limit: no line of prose is broken or joined, and every table is aligned.
    pub const OFF: Self = Self(None);

    /// The narrowest width.
    pub const MINIMUM: usize = 20;

    /// Return the width of `columns` characters.
    ///
    /// # Errors
    ///
    /// Fewer than [`LineWidth::MINIMUM`].
    pub fn new(columns: usize) -> Result<Self, SettingError> {
        if columns < Self::MINIMUM {
            return Err(SettingError::new("line-width", &columns.to_string()));
        }
        Ok(Self(Some(columns)))
    }

    /// Return the width in characters, `None` without a limit.
    #[must_use]
    pub fn columns(self) -> Option<usize> {
        self.0
    }

    /// Return the width left behind a prefix of `length` characters.
    pub(crate) fn behind(self, length: usize) -> Self {
        Self(self.0.map(|columns| columns.saturating_sub(length)))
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
        let columns = text
            .parse()
            .map_err(|_| SettingError::new("line-width", text))?;
        Self::new(columns)
    }
}

/// The marker of an unordered list's items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
            .ok_or_else(|| SettingError::new("bullet", text))
    }
}

/// The blank lines above a heading of level 1 or 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
            .ok_or_else(|| SettingError::new("blank-lines-before-heading", text))
    }
}

/// A value a setting does not take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingError {
    /// The setting, as a configuration file names it.
    setting: &'static str,
    /// The value given.
    value: String,
}

impl SettingError {
    /// Return the error of `value` given to `setting`.
    fn new(setting: &'static str, value: &str) -> Self {
        Self {
            setting,
            value: value.to_owned(),
        }
    }
}

impl fmt::Display for SettingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { setting, value } = self;
        let takes = match *setting {
            "line-width" => format!("a number from {} up, or false", LineWidth::MINIMUM),
            "bullet" => "* or -".to_owned(),
            _ => "1 or 2".to_owned(),
        };
        write!(formatter, "{setting} takes {takes}, not {value}")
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
    }
}
