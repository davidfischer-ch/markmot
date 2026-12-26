//! The checks: their names, their codes and what is said of each. The settings, `markmot explain`
//! and the test of `docs/check.md` read this table.

/// A check, as `markmot explain` describes it.
///
/// ```
/// use markmot::Check;
///
/// let check = Check::named("MD045").unwrap();
/// assert_eq!(check.name, "image-description");
/// ```
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Check {
    /// Its place in [`CHECKS`].
    pub(super) id: Id,
    /// Its name, as the settings and the comments of a page take it.
    pub name: &'static str,
    /// The code markdownlint and rumdl give the same mistake, `None` when they have no such check.
    pub code: Option<&'static str>,
    /// Whether it runs when no setting names it.
    pub by_default: ByDefault,
    /// What it finds, in one line.
    pub summary: &'static str,
    /// Why this is a mistake, and what the check leaves alone.
    pub reason: &'static str,
    /// A page with the mistake.
    pub bad: &'static str,
    /// The same page without it.
    pub good: &'static str,
}

impl Check {
    /// Return the check `name` names, by its name or by its code, `None` when there is none.
    #[must_use]
    pub fn named(name: &str) -> Option<&'static Self> {
        CHECKS.iter().find(|check| {
            check.name == name
                || check
                    .code
                    .is_some_and(|code| code.eq_ignore_ascii_case(name))
        })
    }
}

/// Whether a check runs when no setting names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ByDefault {
    /// It does.
    On,
    /// It does not.
    Off,
    /// It does on a page of a MkDocs site that does not use `pymdownx.magiclink`.
    OnMkDocs,
}

impl ByDefault {
    /// Return the word `markmot explain` and the documentation show: `on`, `off` or `MkDocs`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::OnMkDocs => "MkDocs",
        }
    }
}

/// A check, by its place in [`CHECKS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Id {
    /// A heading more than one level under the one above it.
    HeadingLevel,
    /// A second heading of level 1.
    OneTitle,
    /// A `#` with no space after it.
    HeadingSpace,
    /// `(text)[address]`.
    LinkReversed,
    /// A link to nothing.
    LinkEmpty,
    /// `[text][label]` with a label defined nowhere.
    ReferenceMissing,
    /// A link to an anchor the page does not have.
    LinkAnchor,
    /// A link to a file that does not exist.
    LinkFile,
    /// An entry of a table of contents that leads to another heading with the same text.
    AnchorShared,
    /// An address with a letter that imitates a Latin one.
    LookAlike,
    /// A page of the menu of a site that does not exist.
    NavPage,
    /// `[^label]` with a label defined nowhere.
    FootnoteMissing,
    /// A footnote without text.
    FootnoteEmpty,
    /// A row with more or fewer cells than its table.
    TableCells,
    /// A row a blank line parts from its table.
    TableRowApart,
    /// A code block never closed.
    FenceUnclosed,
    /// A code block a fence inside it closes.
    FenceNested,
    /// A comment never closed.
    CommentUnclosed,
    /// Markdown in raw HTML.
    HtmlMarkdown,
    /// An image without a description.
    ImageDescription,
    /// Emphasis with a space inside its markers.
    EmphasisSpaces,
    /// The marks of a merge conflict.
    MergeMarks,
    /// A text decoded wrongly.
    BrokenCharacters,
    /// An address that is no link.
    BareAddress,
    /// A comment naming no check.
    IgnoreUnknown,
    /// A code block without its language.
    CodeLanguage,
    /// A page that opens on something else than its title.
    FirstTitle,
    /// A paragraph in bold that stands for a heading.
    BoldTitle,
    /// Two headings with the same text.
    SameHeading,
}

impl Id {
    /// Return the check.
    pub(super) fn check(self) -> &'static Check {
        &TABLE[self as usize]
    }
}

/// The count of checks.
pub(super) const COUNT: usize = 29;

/// Every check, in the order `markmot explain` lists them.
pub static CHECKS: &[Check] = &TABLE;

/// The checks, by the places `Id` gives.
static TABLE: [Check; COUNT] = [
    Check {
        id: Id::HeadingLevel,
        name: "heading-level",
        code: Some("MD001"),
        by_default: ByDefault::On,
        summary: "A heading skips a level",
        reason: "The levels of the headings make the table of contents, and a screen reader uses \
                 them to move around the page. When a level is missing, a section seems lost. The \
                 first heading of a page can have any level.",
        bad: "# The boat\n\n### Tickets\n",
        good: "# The boat\n\n## Tickets\n",
    },
    Check {
        id: Id::OneTitle,
        name: "one-title",
        code: Some("MD025"),
        by_default: ByDefault::On,
        summary: "The page has a second heading of level 1",
        reason: "The heading of level 1 is the title of the page. With two of them, nothing shows \
                 which one names the page. A title in the front matter does not count, because \
                 MkDocs does not show it when the page has a heading of level 1. A heading with a \
                 version number is not reported: many changelogs have a heading of level 1 for \
                 each version.",
        bad: "# The boat\n\n# Tickets\n",
        good: "# The boat\n\n## Tickets\n",
    },
    Check {
        id: Id::HeadingSpace,
        name: "heading-space",
        code: Some("MD018"),
        by_default: ByDefault::On,
        summary: "A heading has no space after its #",
        reason: "GitHub and GitLab show the line as text, with its #. A line with a single # may \
                 be a tag such as #travel. It is reported only when it stands alone and a capital \
                 letter follows the #.",
        bad: "##Tickets\n\nBuy them on board.\n",
        good: "## Tickets\n\nBuy them on board.\n",
    },
    Check {
        id: Id::LinkReversed,
        name: "link-reversed",
        code: Some("MD011"),
        by_default: ByDefault::On,
        summary: "The brackets of a link are the wrong way round",
        reason: "The text of a link goes between square brackets, and its address between \
                 parentheses. The other way round, the page shows the brackets and there is no \
                 link.",
        bad: "Read (the timetable)[https://example.org/times].\n",
        good: "Read [the timetable](https://example.org/times).\n",
    },
    Check {
        id: Id::LinkEmpty,
        name: "link-empty",
        code: Some("MD042"),
        by_default: ByDefault::On,
        summary: "A link has no address",
        reason: "A click on this link leads nowhere. An address of # alone is not reported: it \
                 leads to the top of the page.",
        bad: "Read [the timetable]().\n",
        good: "Read [the timetable](https://example.org/times).\n",
    },
    Check {
        id: Id::ReferenceMissing,
        name: "reference-missing",
        code: Some("MD052"),
        by_default: ByDefault::On,
        summary: "A link uses a label the page does not define",
        reason: "In [text][label], the address is on another line, which starts with [label]:. \
                 Without that line, the page shows the brackets and there is no link. Nothing is \
                 reported on a MkDocs site that can define labels outside the page, with \
                 mkdocstrings, autorefs or the auto_append of pymdownx.snippets.",
        bad: "Read [the timetable][times].\n",
        good: "Read [the timetable][times].\n\n[times]: https://example.org/times\n",
    },
    Check {
        id: Id::LinkAnchor,
        name: "link-anchor",
        code: Some("MD051"),
        by_default: ByDefault::On,
        summary: "A link leads to an anchor the page does not have",
        reason: "A link such as [Tickets](#tickets) leads to a heading of the same page, and \
                 [Tickets](prices.md#tickets) to a heading of another page. When no heading gives \
                 that anchor, a link to the same page does nothing, and a link to another page \
                 opens it at the top. GitHub, GitLab and MkDocs write some anchors differently: a \
                 link is reported only when it is wrong for all of them. An anchor set by { #id }, \
                 id=\"\" or name=\"\" counts too.",
        bad: "# The boat\n\nSee [how to pay](#pay).\n\n## Payment\n",
        good: "# The boat\n\nSee [how to pay](#payment).\n\n## Payment\n",
    },
    Check {
        id: Id::LinkFile,
        name: "link-file",
        code: Some("MD057"),
        by_default: ByDefault::On,
        summary: "A link or an image leads to a file that does not exist",
        reason: "The reader sees an error page, or an empty place instead of the image. The \
                 address starts from the folder of the page. Capital letters count: on GitHub, \
                 readme.md does not lead to README.md. A file is not reported when git ignores it, \
                 when it is in a submodule, or when a plugin of the MkDocs site may make it. \
                 markmot does not check websites.",
        bad: "Read [the timetable](timetabel.md).\n",
        good: "Read [the timetable](timetable.md).\n",
    },
    Check {
        id: Id::AnchorShared,
        name: "anchor-shared",
        code: Some("MD080"),
        by_default: ByDefault::On,
        summary: "Two entries of a table of contents lead to the same heading",
        reason: "When two headings have the same text, the second one has a number in its anchor: \
                 #tickets-1 on GitHub and GitLab, #tickets_1 on MkDocs. A link to #tickets leads \
                 to the first one. It is reported only in a list that names the headings below it \
                 in the same order: elsewhere, nothing shows which heading is meant.",
        bad: "* [Boat](#boat)\n* [Tickets](#tickets)\n* [Train](#train)\n* [Tickets](#tickets)\n\n\
              ## Boat\n\n### Tickets\n\n## Train\n\n### Tickets\n",
        good: "* [Boat](#boat)\n* [Tickets](#tickets)\n* [Train](#train)\n\
               * [Train tickets](#train-tickets)\n\n\
               ## Boat\n\n### Tickets\n\n## Train\n\n### Train tickets\n",
    },
    Check {
        id: Id::LookAlike,
        name: "look-alike",
        code: Some("MD095"),
        by_default: ByDefault::On,
        summary: "An address has a letter that only looks like a Latin one",
        reason: "Some Cyrillic and Greek letters are drawn like Latin ones. An address with one of \
                 them leads nowhere, or to the website of somebody who wants to deceive the \
                 reader. A word is reported when all its other letters are Latin. An address \
                 written in Cyrillic or in Greek is not reported.",
        bad: "The timetable is on <https://ex\u{430}mple.org/times>.\n",
        good: "The timetable is on <https://example.org/times>.\n",
    },
    Check {
        id: Id::NavPage,
        name: "nav-page",
        code: Some("MD074"),
        by_default: ByDefault::On,
        summary: "The menu of a MkDocs site names a page that does not exist",
        reason: "The nav of mkdocs.yml lists the pages of the menu. When one of them is not in \
                 the folder of the pages, its entry leads to an error page. The check runs when \
                 you give markmot a folder that holds all the pages of the site. Nothing is \
                 reported when a plugin may make the page.",
        bad: "nav:\n  - Home: index.md\n  - Timetable: timetabel.md\n",
        good: "nav:\n  - Home: index.md\n  - Timetable: timetable.md\n",
    },
    Check {
        id: Id::FootnoteMissing,
        name: "footnote-missing",
        code: Some("MD066"),
        by_default: ByDefault::On,
        summary: "A footnote is used but not defined",
        reason: "The text of a footnote is on a line that starts with [^label]:. Without that \
                 line, the page shows [^label] as text.",
        bad: "The boat runs all year[^1].\n",
        good: "The boat runs all year[^1].\n\n[^1]: Except on 1 January.\n",
    },
    Check {
        id: Id::FootnoteEmpty,
        name: "footnote-empty",
        code: Some("MD068"),
        by_default: ByDefault::On,
        summary: "A footnote has no text",
        reason: "The reader follows the footnote and finds nothing.",
        bad: "The boat runs all year[^1].\n\n[^1]:\n",
        good: "The boat runs all year[^1].\n\n[^1]: Except on 1 January.\n",
    },
    Check {
        id: Id::TableCells,
        name: "table-cells",
        code: Some("MD056"),
        by_default: ByDefault::On,
        summary: "A table row has more or fewer cells than the header",
        reason: "The cells past the last column are not shown: their text is lost. A missing cell \
                 leaves a hole at the end of the row. When the line under the header has another \
                 number of cells, the whole table is shown as text. On GitHub and GitLab, a | \
                 inside code also starts a new cell, unless it is written \\|. A row with a \
                 single cell is not reported: it often serves as a title inside the table.",
        bad: "| Stop | Time |\n|------|------|\n| Harbour | 9:00 | daily |\n",
        good: "| Stop | Time |\n|------|------|\n| Harbour | 9:00 |\n",
    },
    Check {
        id: Id::TableRowApart,
        name: "table-row-apart",
        code: Some("MD075"),
        by_default: ByDefault::On,
        summary: "A blank line separates rows from their table",
        reason: "A blank line ends a table. The rows below it are shown as text, with their |.",
        bad: "| Stop | Time |\n|------|------|\n| Harbour | 9:00 |\n\n| Castle | 9:25 |\n",
        good: "| Stop | Time |\n|------|------|\n| Harbour | 9:00 |\n| Castle | 9:25 |\n",
    },
    Check {
        id: Id::FenceUnclosed,
        name: "fence-unclosed",
        code: None,
        by_default: ByDefault::On,
        summary: "A code block is never closed",
        reason: "Everything below the opening ``` is shown as code, up to the end of the page or \
                 of the list item. markmot checks nothing below this line: correct it, then run \
                 the command again.",
        bad: "Install it:\n\n```sh\nmake install\n\nThen start it.\n",
        good: "Install it:\n\n```sh\nmake install\n```\n\nThen start it.\n",
    },
    Check {
        id: Id::FenceNested,
        name: "fence-nested",
        code: Some("MD070"),
        by_default: ByDefault::On,
        summary: "A code block inside another one closes it",
        reason: "To show a code block inside a code block, the outer fence needs more backticks \
                 than the inner one. With the same number, the inner fence closes the outer \
                 block, and below it, text is shown as code and code as text. markmot checks \
                 nothing below this line: correct it, then run the command again.",
        bad: "```markdown\nRun this:\n\n```sh\nmake\n```\n\nThen wait.\n```\n",
        good: "````markdown\nRun this:\n\n```sh\nmake\n```\n\nThen wait.\n````\n",
    },
    Check {
        id: Id::CommentUnclosed,
        name: "comment-unclosed",
        code: Some("MD086"),
        by_default: ByDefault::On,
        summary: "A comment is never closed",
        reason: "Everything below <!-- is hidden, up to the end of the page. Inside a paragraph, \
                 the page shows <!-- as text.",
        bad: "The boat leaves at nine.\n\n<!-- To check\n\nBring a coat.\n",
        good: "The boat leaves at nine.\n\n<!-- To check -->\n\nBring a coat.\n",
    },
    Check {
        id: Id::HtmlMarkdown,
        name: "html-markdown",
        code: Some("MD091"),
        by_default: ByDefault::On,
        summary: "Markdown inside HTML is shown as typed",
        reason: "Markdown is not read inside an HTML block: the page shows the ** or the \
                 brackets. A blank line after the opening tag starts Markdown again on GitHub and \
                 GitLab. MkDocs needs the attribute markdown on the tag, and the extension \
                 md_in_html.",
        bad: "<div>\nThe boat leaves at **nine**.\n</div>\n",
        good: "<div markdown>\n\nThe boat leaves at **nine**.\n\n</div>\n",
    },
    Check {
        id: Id::ImageDescription,
        name: "image-description",
        code: Some("MD045"),
        by_default: ByDefault::On,
        summary: "An image has no description",
        reason: "A screen reader reads the description aloud, and the page shows it when the image \
                 cannot be loaded.",
        bad: "![](harbour.png)\n",
        good: "![The harbour at low tide](harbour.png)\n",
    },
    Check {
        id: Id::EmphasisSpaces,
        name: "emphasis-spaces",
        code: Some("MD037"),
        by_default: ByDefault::On,
        summary: "A space inside ** or __ stops the bold",
        reason: "The markers must touch the text. With a space between them, the page shows the \
                 markers. A single * or _ is not reported, because it is often no marker, as in \
                 *.txt.",
        bad: "The boat leaves at **nine **.\n",
        good: "The boat leaves at **nine**.\n",
    },
    Check {
        id: Id::MergeMarks,
        name: "merge-marks",
        code: Some("MD092"),
        by_default: ByDefault::On,
        summary: "The marks of a merge conflict are still in the page",
        reason: "Git writes these lines when two people change the same place. They stay until \
                 somebody chooses which version to keep.",
        bad: "<<<<<<< HEAD\nThe boat leaves at nine.\n=======\nThe boat leaves at ten.\n>>>>>>> summer\n",
        good: "The boat leaves at ten.\n",
    },
    Check {
        id: Id::BrokenCharacters,
        name: "broken-characters",
        code: Some("MD083"),
        by_default: ByDefault::On,
        summary: "Characters were damaged by a wrong encoding",
        reason: "A text saved in one encoding and opened in another loses its accents and its \
                 quotation marks: é becomes Ã©. The mark U+FFFD stands for a character that is \
                 lost.",
        bad: "The cafÃ© is on the upper deck.\n",
        good: "The café is on the upper deck.\n",
    },
    Check {
        id: Id::BareAddress,
        name: "bare-address",
        code: Some("MD034"),
        by_default: ByDefault::OnMkDocs,
        summary: "An address is not a link on MkDocs",
        reason: "GitHub and GitLab make a link of an address typed alone. MkDocs shows it as \
                 text, unless the site uses pymdownx.magiclink. The check runs on the pages of a \
                 MkDocs site without this extension. Enable it to run it everywhere.",
        bad: "The timetable is on https://example.org/times.\n",
        good: "The timetable is on <https://example.org/times>.\n",
    },
    Check {
        id: Id::IgnoreUnknown,
        name: "ignore-unknown",
        code: None,
        by_default: ByDefault::On,
        summary: "A markmot-ignore comment names no known check",
        reason: "The comment has no effect, and the mistake it was written for is still reported.",
        bad: "<!-- markmot-ignore image-descripton -->\n\nThe harbour at low tide.\n",
        good: "<!-- markmot-ignore image-description -->\n\n![](harbour.png)\n",
    },
    Check {
        id: Id::CodeLanguage,
        name: "code-language",
        code: Some("MD040"),
        by_default: ByDefault::Off,
        summary: "A code block does not name its language",
        reason: "The language after the ``` gives the code its colours. Write text when there is \
                 none.",
        bad: "```\nmake install\n```\n",
        good: "```sh\nmake install\n```\n",
    },
    Check {
        id: Id::FirstTitle,
        name: "first-title",
        code: Some("MD041"),
        by_default: ByDefault::Off,
        summary: "The page does not start with a heading of level 1",
        reason: "The title tells the reader where they are. A title in the front matter counts, \
                 and so does an <h1>.",
        bad: "The boat leaves at nine.\n",
        good: "# The boat\n\nIt leaves at nine.\n",
    },
    Check {
        id: Id::BoldTitle,
        name: "bold-title",
        code: Some("MD036"),
        by_default: ByDefault::Off,
        summary: "A line in bold or italics is used as a heading",
        reason: "Such a line is not in the table of contents, and no link can lead to it. A \
                 line that ends with a punctuation mark is not reported.",
        bad: "**Tickets**\n\nBuy them on board.\n",
        good: "## Tickets\n\nBuy them on board.\n",
    },
    Check {
        id: Id::SameHeading,
        name: "same-heading",
        code: Some("MD024"),
        by_default: ByDefault::Off,
        summary: "Two headings of a section have the same text",
        reason: "The reader cannot tell the two apart in the table of contents, and the anchor of \
                 the second one changes when the first is removed. The same heading under two \
                 different sections is not reported: a changelog repeats Added under each \
                 version.",
        bad: "# The boat\n\n## Tickets\n\n## Tickets\n",
        good: "# The boat\n\n## Tickets\n\n## Refunds\n",
    },
];
