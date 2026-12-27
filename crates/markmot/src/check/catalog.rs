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
    /// The settings of both pages below, as `markmot.toml` holds them, `None` for a check that
    /// needs none.
    pub settings: Option<&'static str>,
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
    /// It does once its table is in the settings: see [`Check::settings`].
    WithSettings,
}

impl ByDefault {
    /// Return the word `markmot explain` and the documentation show: `on`, `off`, `MkDocs` or
    /// `settings`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::OnMkDocs => "MkDocs",
            Self::WithSettings => "settings",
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
    /// A list or a table that touches the block above it, on MkDocs.
    BlankLineMissing,
    /// A list that MkDocs numbers from 1.
    ListNumber,
    /// Marks shown as text.
    MarksShown,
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
    /// A heading that ends with a full stop, a comma or a colon.
    HeadingPunctuation,
    /// A heading with nothing under it.
    SectionEmpty,
    /// A heading all in bold.
    HeadingBold,
    /// A link whose text is « here ».
    LinkText,
    /// The definition of a link or of a footnote that nothing uses.
    DefinitionUnused,
    /// Footnotes defined in another order than the text uses them.
    FootnoteOrder,
    /// A table of contents that misses a heading.
    ContentsOutdated,
    /// A page with too much bold.
    BoldAmount,
    /// A character that nobody sees.
    InvisibleCharacters,
    /// An element of raw HTML that is not allowed.
    HtmlElement,
    /// A required heading that is missing.
    PageHeadings,
    /// A name written with other capitals than in the settings.
    NameSpelling,
    /// A forbidden word.
    WordForbidden,
    /// A link between two folders that must stay apart.
    FolderLink,
}

impl Id {
    /// Return the check.
    pub(super) fn check(self) -> &'static Check {
        &TABLE[self as usize]
    }
}

/// The count of checks.
pub(super) const COUNT: usize = 46;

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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
                 GitLab. MkDocs reads the Markdown up to the end tag only with the attribute \
                 markdown on the tag, and the extension md_in_html.",
        settings: None,
        bad: "<div>\nThe boat leaves at **nine**.\n</div>\n",
        good: "<div markdown>\n\nThe boat leaves at **nine**.\n\n</div>\n",
    },
    Check {
        id: Id::BlankLineMissing,
        name: "blank-line-missing",
        code: None,
        by_default: ByDefault::On,
        summary: "MkDocs needs a blank line above a list or a table",
        reason: "GitHub and GitLab read a list right under a paragraph. MkDocs reads more of the \
                 paragraph, and shows the dashes in its text. markmot fmt adds the blank line \
                 above a list of two items or more, or of one item after a colon. It never adds \
                 one above a table, nor under a code block. Only the pages of a MkDocs site are \
                 checked.",
        settings: None,
        bad: "The boat stops here\n- at the mill\n- at the castle\n",
        good: "The boat stops here\n\n- at the mill\n- at the castle\n",
    },
    Check {
        id: Id::ListNumber,
        name: "list-number",
        code: None,
        by_default: ByDefault::On,
        summary: "A list starts at 2 or more, and MkDocs numbers it from 1",
        reason: "A block that is not indented ends the list above it. GitHub and GitLab start the \
                 next list at the number the page writes, and MkDocs starts it at 1 again. A \
                 paragraph indented by four spaces is part of the item, and there is one list. \
                 The extension sane_lists keeps the numbers of all the lists. Only the pages of a \
                 MkDocs site are checked, and not those of a site with sane_lists, \
                 pymdownx.fancylists or mdx_truly_sane_lists.",
        settings: None,
        bad: "1. Buy a ticket.\n\nThe boat leaves at nine.\n\n2. Wait at the harbour.\n",
        good: "1. Buy a ticket.\n\n    The boat leaves at nine.\n\n2. Wait at the harbour.\n",
    },
    Check {
        id: Id::MarksShown,
        name: "marks-shown",
        code: None,
        by_default: ByDefault::On,
        summary: "Marks such as `[!NOTE]` or `~~` are shown as text",
        reason: "MkDocs reads these marks only with an extension: > [!NOTE], ~~text~~, - [ ], \
                 [^1], 1), a \\ at the end of a line and some code blocks. Nothing is reported \
                 when mkdocs.yml has the extension, nor when it has an extension, a plugin or a \
                 hook that markmot does not know. GitHub and GitLab do not read !!! note. It is \
                 reported in the pages at the root of a repository, and in a README, but not in \
                 a folder named docs, doc, documentation, content or pages.",
        settings: None,
        bad: "> [!NOTE]\n> The boat leaves at nine.\n",
        good: "> **Note:** The boat leaves at nine.\n",
    },
    Check {
        id: Id::ImageDescription,
        name: "image-description",
        code: Some("MD045"),
        by_default: ByDefault::On,
        summary: "An image has no description",
        reason: "A screen reader reads the description aloud, and the page shows it when the image \
                 cannot be loaded.",
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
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
        settings: None,
        bad: "# The boat\n\n## Tickets\n\n## Tickets\n",
        good: "# The boat\n\n## Tickets\n\n## Refunds\n",
    },
    Check {
        id: Id::HeadingPunctuation,
        name: "heading-punctuation",
        code: Some("MD026"),
        by_default: ByDefault::Off,
        summary: "A heading ends with a full stop, a comma or a colon",
        reason: "A heading is a title, not a sentence, and the mark is also shown in the table of \
                 contents. A question mark and an exclamation mark are not reported. Neither is a \
                 full stop after a number, nor one after a word that may be an abbreviation: a \
                 word of four letters or less, such as etc., or one that the text of the page \
                 never has without a full stop.",
        settings: None,
        bad: "## Tickets:\n\nBuy them on board.\n",
        good: "## Tickets\n\nBuy them on board.\n",
    },
    Check {
        id: Id::SectionEmpty,
        name: "section-empty",
        code: Some("MD082"),
        by_default: ByDefault::Off,
        summary: "A section has no content",
        reason: "The reader follows the heading and finds nothing. A section is reported when \
                 the next heading has the same level or a higher one. A heading of a lower level \
                 counts as content, and so do a comment and a tag. These are not reported: the \
                 title that opens the page, the last section, a heading with a link, a heading \
                 with a version number.",
        settings: None,
        bad: "# The boat\n\n## Tickets\n\n## Refunds\n\nWrite to the harbour.\n",
        good: "# The boat\n\n## Refunds\n\nWrite to the harbour.\n",
    },
    Check {
        id: Id::HeadingBold,
        name: "heading-bold",
        code: Some("MD093"),
        by_default: ByDefault::Off,
        summary: "A whole heading is in bold",
        reason: "A heading already stands out, and the site chooses its look. A heading with only \
                 some words in bold is not reported. Neither is one in italics, which may be the \
                 title of a book.",
        settings: None,
        bad: "## **Tickets**\n\nBuy them on board.\n",
        good: "## Tickets\n\nBuy them on board.\n",
    },
    Check {
        id: Id::LinkText,
        name: "link-text",
        code: Some("MD059"),
        by_default: ByDefault::Off,
        summary: "The text of a link does not show where it leads",
        reason: "A screen reader can read the links alone, one after the other. A link named here \
                 then says nothing. markmot knows such texts in English and in French: here, \
                 click here, link, read more, ici, cliquez ici, lien. In another language, \
                 nothing is reported.",
        settings: None,
        bad: "The timetable is [here](times.md).\n",
        good: "Read [the timetable](times.md).\n",
    },
    Check {
        id: Id::DefinitionUnused,
        name: "definition-unused",
        code: Some("MD053"),
        by_default: ByDefault::Off,
        summary: "The definition of a link or a footnote is never used",
        reason: "The page does not show it. Often its link was deleted or its label is \
                 misspelled, and GitHub then hides the text of the footnote. A definition used as \
                 a comment, such as [//]: # (a note), is not reported.",
        settings: None,
        bad: "The boat runs all year.\n\n[times]: https://example.org/times\n",
        good: "The boat runs all year: see [the timetable][times].\n\n\
               [times]: https://example.org/times\n",
    },
    Check {
        id: Id::FootnoteOrder,
        name: "footnote-order",
        code: Some("MD067"),
        by_default: ByDefault::Off,
        summary: "The footnotes are not defined in the order of their use",
        reason: "MkDocs numbers the footnotes in the order of their definitions: the text then \
                 shows 2 before 1. GitHub numbers them in the order in which the text uses them.",
        settings: None,
        bad: "The boat runs all year[^year] at nine[^nine].\n\n[^nine]: At ten on Sunday.\n\
              [^year]: Except on 1 January.\n",
        good: "The boat runs all year[^year] at nine[^nine].\n\n[^year]: Except on 1 January.\n\
               [^nine]: At ten on Sunday.\n",
    },
    Check {
        id: Id::ContentsOutdated,
        name: "contents-outdated",
        code: Some("MD073"),
        by_default: ByDefault::Off,
        summary: "A table of contents does not have all the headings",
        reason: "The reader does not learn that the section exists. A list is read as a table of \
                 contents when it has three entries or more, each one a link to a heading below \
                 it, in the order of the page, and most of them have the text of their heading. A \
                 heading is missing when the list has other headings of the same level in the \
                 same section, and no link beside the list leads to it. Nothing is reported when many \
                 headings are missing: the list is then a choice. A heading marked with \
                 <!-- omit in toc --> is left out.",
        settings: None,
        bad: "* [Times](#times)\n* [Tickets](#tickets)\n* [Harbours](#harbours)\n\n\
              ## Times\n\n## Tickets\n\n## Refunds\n\n## Harbours\n",
        good: "* [Times](#times)\n* [Tickets](#tickets)\n* [Refunds](#refunds)\n\
               * [Harbours](#harbours)\n\n\
               ## Times\n\n## Tickets\n\n## Refunds\n\n## Harbours\n",
    },
    Check {
        id: Id::BoldAmount,
        name: "bold-amount",
        code: Some("MD081"),
        by_default: ByDefault::Off,
        summary: "The page has too much bold",
        reason: "When a lot of text is in bold, nothing stands out. A page is reported when it \
                 has 300 letters or more, and more than one letter in four is in bold. Only the \
                 paragraphs and the lists count, not the headings, the tables or the code.",
        settings: None,
        bad: "**The boat leaves from the old harbour at nine** every day, except on 1 January. \
              **Buy the ticket on board, or at the office** next to the lighthouse. The crossing \
              takes an hour and a half. **Bring a warm coat, because the wind is cold**, even \
              in summer. Dogs travel free on the lower deck. The last boat back leaves the island \
              at six, and **it does not wait for anybody**. Look at the board on the pier before \
              you go.\n",
        good: "The boat leaves from the old harbour **at nine** every day, except on 1 January. \
               Buy the ticket on board, or at the office next to the lighthouse. The crossing \
               takes an hour and a half. Bring a warm coat, because the wind is cold, even in \
               summer. Dogs travel free on the lower deck. The last boat back leaves the island \
               at six, and **it does not wait for anybody**. Look at the board on the pier before \
               you go.\n",
    },
    Check {
        id: Id::InvisibleCharacters,
        name: "invisible-characters",
        code: Some("MD084"),
        by_default: ByDefault::Off,
        summary: "The page has a character that nobody sees",
        reason: "Such a character often comes with a text copied from a website. A search then \
                 does not find the word, and a command does not work once copied. These are the \
                 zero width characters, the direction marks and the soft hyphen. They are not \
                 reported where an emoji or a script needs them, such as Arabic, Hindi or Thai.",
        settings: None,
        bad: "The boat leaves from the har\u{200b}bour.\n",
        good: "The boat leaves from the harbour.\n",
    },
    Check {
        id: Id::HtmlElement,
        name: "html-element",
        code: Some("MD033"),
        by_default: ByDefault::WithSettings,
        summary: "The page has an HTML element that is not allowed",
        reason: "Some elements have a form in Markdown, and some websites remove others. \
                 The settings list those that the pages may have. A name between < and > that is \
                 no element, such as <file>, is reported too: the page does not show it.",
        settings: Some("[check.html-element]\nallow = [\"br\", \"details\", \"summary\"]\n"),
        bad: "The boat leaves at <b>nine</b>.\n",
        good: "The boat leaves at **nine**.\n",
    },
    Check {
        id: Id::PageHeadings,
        name: "page-headings",
        code: Some("MD043"),
        by_default: ByDefault::WithSettings,
        summary: "The page does not have the required headings",
        reason: "Pages of the same kind are easier to read when they have the same sections in \
                 the same order. The settings list the headings of a folder or of a page. The \
                 page can have others.",
        settings: Some("[check.page-headings.paths]\n\"docs\" = [\"## Times\", \"## Tickets\"]\n"),
        bad: "# The boat\n\n## Times\n\nEvery day at nine.\n",
        good: "# The boat\n\n## Times\n\nEvery day at nine.\n\n## Tickets\n\nBuy them on board.\n",
    },
    Check {
        id: Id::NameSpelling,
        name: "name-spelling",
        code: Some("MD044"),
        by_default: ByDefault::WithSettings,
        summary: "A name is written with the wrong capitals",
        reason: "A name written in one way is easier to search and to recognize. The settings \
                 list the names. A name is not reported in code, in an address, in the name of a \
                 file, alone between quotation marks, or as a part of a longer word.",
        settings: Some("[check.name-spelling]\nnames = [\"GitHub\", \"MkDocs\"]\n"),
        bad: "The site is made with Mkdocs, and github publishes it.\n",
        good: "The site is made with MkDocs, and GitHub publishes it.\n",
    },
    Check {
        id: Id::WordForbidden,
        name: "word-forbidden",
        code: Some("MD061"),
        by_default: ByDefault::WithSettings,
        summary: "The page has a forbidden word",
        reason: "The settings list the words or the groups of words to avoid. Capitals do not \
                 count. Each form is a word of its own: simple does not forbid simply. A word is \
                 not reported in code, in an address, in the name of a file, alone between \
                 quotation marks, or as a part of a longer word.",
        settings: Some("[check.word-forbidden]\nwords = [\"simply\", \"of course\"]\n"),
        bad: "Simply buy the ticket on board.\n",
        good: "Buy the ticket on board.\n",
    },
    Check {
        id: Id::FolderLink,
        name: "folder-link",
        code: Some("MD102"),
        by_default: ByDefault::WithSettings,
        summary: "A link leads to a folder that must stay apart",
        reason: "Some folders are for different readers, such as two languages. A link from one \
                 to the other sends the reader to a page that is not for them. The settings list \
                 the folders whose pages must not link to each other.",
        settings: Some("[check.folder-link]\nfolders = [\"docs\", \"internal\"]\n"),
        bad: "Read [the prices](../internal/prices.md).\n",
        good: "Read [the timetable](timetable.md).\n",
    },
];
