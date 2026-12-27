//! Markmot formats Markdown without changing how it renders, and finds the mistakes of a page.
//!
//! [`format()`] takes a text and returns it formatted. It compares the text before and after, as
//! CommonMark, GitHub and GitLab read it. When it cannot format a text safely, it returns a
//! [`Refusal`].
//!
//! [`Settings`] holds the three settings of the style. [`Flavor`] describes the site the page
//! belongs to. Build a flavor from the text of a `mkdocs.yml`, or use the default one if there is
//! no such file. If the `mkdocs.yml` inherits from another file, use a [`SiteConfig`]. These
//! functions read no file.
//!
//! ```
//! use markmot::{Flavor, Settings, format};
//!
//! let text = "- one\n- two\n  - nested\n";
//! let formatted = format(text, &Settings::default(), &Flavor::default()).unwrap();
//! assert_eq!(formatted, "* one\n* two\n    * nested\n");
//! ```
//!
//! [`check()`] finds the mistakes of a text, such as an image without a description. [`Checks`]
//! holds the checks to run, and [`CHECKS`] describes them. [`Repository`] also checks the links
//! from one file to another: it reads them through the [`Files`] you give it.
//!
//! The command `markmot` comes with the feature `cli`, which is on by default. To use the library
//! alone, set `default-features = false`.

use std::ops::RangeInclusive;
use std::panic::{self, AssertUnwindSafe};

pub use check::{
    ByDefault, CHECKS, Check, Checks, Files, Finding, Repository, UnknownCheck, WrongSetting, check,
};
pub use flavor::{Extension, Flavor, SiteConfig, SiteError};
pub use jinja::{Delimiters, Rejected, UnreadJinja};
pub use refusal::Refusal;
pub use settings::{Bullet, HeadingGap, LineWidth, SettingError, Settings};
pub use verify::{Difference, Renderer};

mod blocks;
mod check;
#[cfg(feature = "cli")]
pub mod cli;
mod fallback;
mod flavor;
mod gitignore;
mod html;
mod jinja;
mod joined;
mod list;
mod paths;
mod refusal;
mod settings;
mod spaces;
mod table;
mod verify;
mod wrap;
mod yaml;

/// The times a text grows by at most once formatted, `GROWTH_ALLOWANCE` bytes aside.
const MAX_GROWTH: usize = 10;
/// The bytes a text grows by whatever its length, which the layout of a short one needs.
const GROWTH_ALLOWANCE: usize = 64 << 10;

/// The mark some editors open a file on.
const BYTE_ORDER_MARK: char = '\u{feff}';

/// A page formatted.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Formatted {
    /// Its text.
    pub text: String,
    /// The lines, counted from 1 in the page given, of each block kept as written because it would
    /// render otherwise, in order. The blocks beside one are kept as well.
    pub kept: Vec<RangeInclusive<usize>>,
}

/// Return `text` formatted as `settings` set, read in `flavor`, its line endings those of its first
/// line and its byte order mark kept. A block that would render otherwise is kept as written, with
/// the blocks beside it: [`format_page`] names them.
///
/// # Errors
///
/// A page whose Jinja cannot be read, one whose render would change however many of its blocks are
/// kept, one whose text changes again each time it is formatted, one holding a carriage return
/// alone or admonitions nested too deep, one that would be over ten times as long and 64 kB more,
/// and one a panic stops, in the formatter or in a parser it calls: the caller then keeps its text.
/// A program built with `panic = "abort"` ends on that panic instead.
pub fn format(text: &str, settings: &Settings, flavor: &Flavor) -> Result<String, Refusal> {
    format_page(text, settings, flavor).map(|page| page.text)
}

/// Return `text` formatted as [`format()`] does, with the lines of the blocks kept as written.
///
/// # Errors
///
/// Those of [`format()`].
pub fn format_page(text: &str, settings: &Settings, flavor: &Flavor) -> Result<Formatted, Refusal> {
    panic::catch_unwind(AssertUnwindSafe(|| format_checked(text, settings, flavor)))
        .unwrap_or_else(|payload| Err(Refusal::from_panic(payload.as_ref())))
}

/// Return whether `before` and `after` render alike to every [`Renderer`], read in `flavor`.
///
/// # Errors
///
/// The first difference, as a [`Refusal::Render`], or admonitions nested too deep to be compared.
pub fn compare(before: &str, after: &str, flavor: &Flavor) -> Result<(), Refusal> {
    verify::compare(before, after, flavor.jinja.as_ref(), flavor.containers)
}

/// Return `text` formatted as [`format_page`] does, a panic let through.
fn format_checked(text: &str, settings: &Settings, flavor: &Flavor) -> Result<Formatted, Refusal> {
    let body = text.strip_prefix(BYTE_ORDER_MARK);
    let mark = body.map_or("", |_| "\u{feff}");
    let body = body.unwrap_or(text);
    let first_line = body.split_inclusive('\n').next().unwrap_or("");
    let carriage_returns = first_line.ends_with("\r\n");
    // One line ending throughout: a tag spanning lines compares as its exact text.
    let body = body.replace("\r\n", "\n");
    if let Some(offset) = body.find('\r') {
        return Err(Refusal::CarriageReturn {
            line: body[..offset].matches('\n').count() + 1,
        });
    }
    let mut formatted = fallback::format(&body, settings, flavor)?;
    formatted.text = restored(&formatted.text, mark, carriage_returns, text.len())?;
    Ok(formatted)
}

/// Return `text`, formatted from one of `typed` bytes, behind `mark`, its lines ending on a
/// carriage return too when `carriage_returns`; a refusal when that is too long.
fn restored(
    text: &str,
    mark: &str,
    carriage_returns: bool,
    typed: usize,
) -> Result<String, Refusal> {
    let ending = if carriage_returns { "\r\n" } else { "\n" };
    let restored = mark.to_owned() + &text.replace('\n', ending);
    if outgrows(restored.len(), typed) {
        return Err(Refusal::Length);
    }
    Ok(restored)
}

/// Return whether a text of `after` bytes, `before` as typed, is too long to be written or checked:
/// the memory both take stays within a few times that of the text typed.
pub(crate) fn outgrows(after: usize, before: usize) -> bool {
    after > before.saturating_mul(MAX_GROWTH) + GROWTH_ALLOWANCE
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    /// Return `text` formatted with the defaults.
    fn formatted(text: &str) -> String {
        format(text, &Settings::default(), &Flavor::default()).unwrap()
    }

    #[test]
    fn a_page_keeps_its_line_endings_and_its_byte_order_mark() {
        assert_eq!(formatted("a\r\nb\r\n\r\n- c\r\n"), "a b\r\n\r\n* c\r\n");
        assert_eq!(formatted("\u{feff}# A\nb\n"), "\u{feff}# A\n\nb\n");
        assert_eq!(
            formatted("a {{ b(\r\n  1) }}\r\nc\r\n"),
            "a {{ b(\r\n  1) }}\r\nc\r\n"
        );
    }

    /// Return the refusal of `text`, formatted with the defaults.
    fn refusal(text: &str) -> Refusal {
        format(text, &Settings::default(), &Flavor::default()).unwrap_err()
    }

    #[test]
    fn a_page_holding_a_carriage_return_alone_is_refused() {
        for text in ["a\r\n\r\nb\r\r\nc   d\r\n", "a\n\nb\rc   d\n"] {
            let refusal = refusal(text);
            assert_eq!(refusal.line(), Some(3), "{text:?}");
            assert!(refusal.to_string().contains("carriage return"), "{refusal}");
        }
        assert!(compare("a\r\r\nb\r\n", "a b\r\n", &Flavor::default()).is_err());
        assert!(compare("a\r\nb\r\n", "a b\n", &Flavor::default()).is_ok());
    }

    #[test]
    fn a_page_nested_past_the_bound_is_refused_its_line_named() {
        let nested = |levels: usize| {
            let titles = (0..levels).map(|level| format!("{}!!! note\n", "    ".repeat(level)));
            format!(
                "{}{}a   b\n",
                titles.collect::<String>(),
                "    ".repeat(levels)
            )
        };
        assert!(format(&nested(32), &Settings::default(), &Flavor::default()).is_ok());
        let refusal = refusal(&format!("a   b\n\n{}", nested(40)));
        assert_eq!(refusal.line(), Some(35));
        assert!(refusal.to_string().contains("nested past 32"), "{refusal}");
    }

    #[test]
    fn a_page_formatted_again_stays_as_it_is() {
        let once = formatted("- a\n - ---\t\n");
        assert_eq!(once, "* a\n- ---\n");
        assert_eq!(formatted(&once), once);
    }

    #[test]
    fn a_refusal_names_the_line_the_renderer_and_the_node() {
        let refusal = format(
            &"> a\n<br>\n# B\n".repeat(400),
            &Settings::default(),
            &Flavor::default(),
        )
        .unwrap_err();
        assert_eq!(refusal.line(), Some(2), "{refusal}");
        assert_eq!(refusal.to_string(), "formatting would change its render");
        let cause = refusal.source().unwrap().to_string();
        assert!(cause.starts_with("CommonMark: `"), "{cause}");
    }

    /// Return thirty-one admonitions, one in the other, over `words` words on a line.
    fn deep_prose(words: usize) -> String {
        let titles = (0..31).map(|level| format!("{}!!! note\n\n", "    ".repeat(level)));
        let prose = format!("{}{}\n", "    ".repeat(31), "a ".repeat(words).trim_end());
        titles.collect::<String>() + &prose
    }

    /// Filled, each word would take a line of its own behind its indentation.
    #[test]
    fn prose_with_no_room_left_stays_as_typed() {
        let text = deep_prose(10_000);
        assert_eq!(formatted(&text), text);
        let html = text.replace(" a a", "<br>a a");
        assert!(formatted(&html).len() < 2 * html.len());
    }

    #[test]
    fn the_line_endings_count_in_the_length_of_a_text() {
        let text = "a\n".repeat(GROWTH_ALLOWANCE / 2);
        assert_eq!(restored(&text, "", false, 0).unwrap(), text);
        assert!(matches!(restored(&text, "", true, 0), Err(Refusal::Length)));
        assert!(restored(&text, "\u{feff}", false, 0).is_err());
        assert_eq!(
            restored("a\n", "\u{feff}", true, 2).unwrap(),
            "\u{feff}a\r\n"
        );
    }

    #[test]
    fn a_block_kept_as_written_is_named_by_its_lines() {
        let kept = " * b\n  ***\n";
        let page = format!("\u{feff}a   b\r\n\r\nc\r\n\r\n{kept}\r\nd\r\n");
        let page = format_page(&page, &Settings::default(), &Flavor::default()).unwrap();
        assert!(page.kept.iter().eq([&(5..=5)]), "{:?}", page.kept);
        assert!(page.text.starts_with("\u{feff}a b\r\n"));
    }

    #[test]
    fn a_text_grown_past_the_bound_is_refused() {
        assert!(!outgrows(MAX_GROWTH * 1_000 + GROWTH_ALLOWANCE, 1_000));
        assert!(outgrows(MAX_GROWTH * 1_000 + GROWTH_ALLOWANCE + 1, 1_000));
        assert!(Refusal::Length.source().is_none() && Refusal::Length.line().is_none());
    }

    #[test]
    fn a_caller_chooses_what_becomes_of_jinja_the_lexer_rejects() {
        let text = "# A {#a}\n\nb   c\n";
        let settings = Settings::default();
        assert_eq!(formatted(text), "# A {#a}\n\nb c\n");
        let refusing = Flavor::default().unread_jinja(UnreadJinja::Refuse);
        let refusal = format(text, &settings, &refusing).unwrap_err();
        assert!(matches!(refusal, Refusal::Jinja(_)), "{refusal}");
        let site = Flavor::from_mkdocs("plugins: [macros]\n").unwrap();
        assert!(format(text, &settings, &site).is_err());
        let reading = site.unread_jinja(UnreadJinja::Text);
        assert!(format(text, &settings, &reading).is_ok());
    }

    #[test]
    fn a_panic_is_a_refusal() {
        let caught = panic::catch_unwind(|| panic!("a promise broke")).unwrap_err();
        let refusal = Refusal::from_panic(caught.as_ref());
        assert_eq!(refusal.line(), None);
        assert!(
            refusal.to_string().ends_with("a promise broke"),
            "{refusal}"
        );
    }
}
