//! Markmot formats Markdown, and leaves a page untouched when its render would change.
//!
//! [`format()`] returns the text written in the layout [`Settings`] set, once the page is found to
//! render the same before and after to CommonMark, GitHub and GitLab, its lists and nested blocks
//! where Python-Markdown, which MkDocs renders with, reads them too. Any other page is a
//! [`Refusal`]. The library reads no file: the [`Flavor`] of a page comes from the text of its
//! `mkdocs.yml`, a [`SiteConfig`] when that file inherits from another.
//!
//! ```
//! use markmot::{Flavor, Settings, format};
//!
//! let text = "- one\n- two\n  - nested\n";
//! let formatted = format(text, &Settings::default(), &Flavor::default()).unwrap();
//! assert_eq!(formatted, "* one\n* two\n    * nested\n");
//! ```

mod blocks;
mod flavor;
mod html;
mod jinja;
mod list;
mod refusal;
mod settings;
mod spaces;
mod table;
mod verify;
mod wrap;
mod yaml;

use std::panic::{self, AssertUnwindSafe};

pub use flavor::{Flavor, SiteConfig, SiteError};
pub use jinja::{Rejected, UnreadJinja};
pub use refusal::Refusal;
pub use settings::{Bullet, HeadingGap, LineWidth, SettingError, Settings};
pub use verify::{Difference, Renderer};

/// The passes past the first one a page takes at most to come out as a formatted page does.
const MORE_PASSES: usize = 3;

/// The mark some editors open a file on.
const BYTE_ORDER_MARK: char = '\u{feff}';

/// Return `text` formatted as `settings` set, read in `flavor`, its line endings those of its first
/// line and its byte order mark kept.
///
/// # Errors
///
/// A page whose Jinja cannot be read, one whose render would change, one holding a carriage return
/// alone or admonitions nested too deep, and one a panic stops, in the formatter or in a parser it
/// calls: the caller then keeps its text. A program built with `panic = "abort"` ends on that panic
/// instead.
pub fn format(text: &str, settings: &Settings, flavor: &Flavor) -> Result<String, Refusal> {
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

/// Return `text` formatted as [`format()`] does, a panic let through.
fn format_checked(text: &str, settings: &Settings, flavor: &Flavor) -> Result<String, Refusal> {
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
    let mut formatted = blocks::format_page(&body, settings, flavor).map_err(Refusal::Jinja)?;
    // A line the first pass moved may read as another block, which the next pass writes in turn: a
    // page formatted again stays as it is.
    for _ in 0..MORE_PASSES {
        let again = blocks::format_page(&formatted, settings, flavor).map_err(Refusal::Jinja)?;
        if again == formatted {
            break;
        }
        formatted = again;
    }
    if formatted != body {
        compare(&body, &formatted, flavor)?;
    }
    if carriage_returns {
        formatted = formatted.replace('\n', "\r\n");
    }
    Ok(mark.to_owned() + &formatted)
}

#[cfg(test)]
mod tests {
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
        let once = formatted("-\t&amp;</div>\n");
        assert_eq!(once, "* &amp;</div>\n");
        assert_eq!(formatted(&once), once);
    }

    #[test]
    fn a_refusal_names_the_line_the_renderer_and_the_node() {
        let refusal = format(
            "# A\n\n* b\n\n\t* c\n",
            &Settings::default(),
            &Flavor::default(),
        )
        .unwrap_err();
        assert_eq!(refusal.line(), Some(3), "{refusal}");
        assert!(refusal.to_string().contains("CommonMark: `"), "{refusal}");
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
