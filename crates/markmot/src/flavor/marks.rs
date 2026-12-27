//! The marks of GitHub that the extensions of a MkDocs site read.

use super::entries;
use crate::yaml::Node;

/// The extensions whose marks are listed in `Marks`, those of Python-Markdown by their short name.
/// Any other one may read a mark.
const KNOWN: [&str; 55] = [
    "abbr",
    "admonition",
    "attr_list",
    "callouts",
    "codehilite",
    "def_list",
    "extra",
    "fenced_code",
    "footnotes",
    "github-callouts",
    "legacy_attrs",
    "legacy_em",
    "md_in_html",
    "mdx_breakless_lists",
    "mdx_truly_sane_lists",
    "meta",
    "nl2br",
    "pymdownx.arithmatex",
    "pymdownx.b64",
    "pymdownx.betterem",
    "pymdownx.blocks.admonition",
    "pymdownx.blocks.caption",
    "pymdownx.blocks.definition",
    "pymdownx.blocks.details",
    "pymdownx.blocks.html",
    "pymdownx.blocks.tab",
    "pymdownx.bracketspan",
    "pymdownx.caret",
    "pymdownx.critic",
    "pymdownx.details",
    "pymdownx.emoji",
    "pymdownx.escapeall",
    "pymdownx.extra",
    "pymdownx.fancylists",
    "pymdownx.highlight",
    "pymdownx.inlinehilite",
    "pymdownx.keys",
    "pymdownx.magiclink",
    "pymdownx.mark",
    "pymdownx.pathconverter",
    "pymdownx.progressbar",
    "pymdownx.quotes",
    "pymdownx.saneheaders",
    "pymdownx.smartsymbols",
    "pymdownx.snippets",
    "pymdownx.striphtml",
    "pymdownx.superfences",
    "pymdownx.tabbed",
    "pymdownx.tasklist",
    "pymdownx.tilde",
    "sane_lists",
    "smarty",
    "tables",
    "toc",
    "wikilinks",
];

/// The start of the full name of an extension of Python-Markdown.
const FULL: &str = "markdown.extensions.";

/// How the site reads the first line of a code block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fences {
    /// As `fenced_code` does: the fence at the start of the line, and a language after it.
    Plain,
    /// As `pymdownx.superfences` does: at any place, with options such as `title="a"`.
    Super {
        /// Whether the settings add fences, which may have options of their own.
        custom: bool,
    },
    /// Whatever follows the fence.
    Any,
}

/// Whether the extensions and the plugins of a site read each mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one answer for each mark, each read alone"
)]
pub(crate) struct Marks {
    /// `> [!NOTE]`.
    pub(crate) alerts: bool,
    /// `~~a~~`.
    pub(crate) strikes: bool,
    /// `- [ ]`.
    pub(crate) tasks: bool,
    /// `[^1]`.
    pub(crate) footnotes: bool,
    /// `1)`.
    pub(crate) parentheses: bool,
    /// The number a list starts at, or one that no extension can be advised for.
    pub(crate) numbers: bool,
    /// The `\` at the end of a line.
    pub(crate) breaks: bool,
    /// The end of a line, as a line break.
    pub(crate) lines: bool,
    /// A list with no blank line above it.
    pub(crate) joined_lists: bool,
    /// The first line of a code block.
    pub(crate) fences: Fences,
}

impl Marks {
    /// Return the marks read on a site of configuration `document`, `None` when it lists an
    /// extension that is not `KNOWN`. For a plugin that is not known, see `SiteFiles::makes_pages`.
    pub(super) fn of(document: &Node) -> Option<Self> {
        let extensions = entries(document, "markdown_extensions").ok()?;
        let extensions: Vec<(&str, &Node)> = extensions
            .iter()
            .map(|(name, settings)| (name.strip_prefix(FULL).unwrap_or(name), *settings))
            .collect();
        if extensions.iter().any(|(name, _)| !KNOWN.contains(name)) {
            return None;
        }
        let listed = |wanted: &[&str]| extensions.iter().any(|(name, _)| wanted.contains(name));
        // Whether the extension `name` has `key` in its settings, with another value than `false`.
        let sets = |wanted: &str, key: &str| {
            extensions
                .iter()
                .filter(|(name, _)| *name == wanted)
                .filter_map(|(_, settings)| settings.value().ok()?.get(key))
                .any(|value| value.value().ok().and_then(Node::as_boolean) != Some(false))
        };
        let superfences = ["pymdownx.superfences", "pymdownx.extra"];
        let changed = |key: &str| superfences.iter().any(|name| sets(name, key));
        let plugins = entries(document, "plugins").unwrap_or_default();
        Some(Self {
            alerts: listed(&["github-callouts"])
                || sets("pymdownx.quotes", "callouts")
                || plugins
                    .iter()
                    .any(|(name, _)| matches!(*name, "callouts" | "gh-admonitions")),
            strikes: listed(&["pymdownx.tilde"]),
            tasks: listed(&["pymdownx.tasklist"]),
            footnotes: listed(&["extra", "footnotes", "pymdownx.extra"]),
            parentheses: listed(&["pymdownx.fancylists"]),
            // `mdx_truly_sane_lists` does not, and `sane_lists` beside it changes how it reads a
            // list: there is no advice to give.
            numbers: listed(&["mdx_truly_sane_lists", "pymdownx.fancylists", "sane_lists"]),
            breaks: listed(&["pymdownx.escapeall"]),
            lines: listed(&["nl2br"]),
            joined_lists: listed(&["mdx_breakless_lists"]),
            fences: if !listed(&superfences) {
                Fences::Plain
            } else if changed("relaxed_headers") {
                Fences::Any
            } else {
                Fences::Super {
                    custom: changed("custom_fences"),
                }
            },
        })
    }
}
