//! How the site a page belongs to reads it.

use std::error::Error;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};

use files::SiteFiles;
pub(crate) use marks::{Fences, Marks};

use crate::jinja::{Delimiters, Dialect, UnreadJinja};
use crate::refusal::panic_message;
use crate::yaml::{self, Node};

mod files;
mod marks;

/// The key of a `mkdocs.yml` naming the file it inherits from.
const INHERIT: &str = "INHERIT";
/// The key naming the folder of the pages.
const DOCS_DIR: &str = "docs_dir";

/// The containers whose extension a site enables. A title whose extension is off opens a
/// paragraph, and its body is indented code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Containers {
    /// Whether `admonition` reads `!!!`.
    pub(crate) admonition: bool,
    /// Whether `pymdownx.details` reads `???`.
    pub(crate) details: bool,
    /// Whether `pymdownx.tabbed` reads `===`.
    pub(crate) tabbed: bool,
}

impl Containers {
    /// Every container read, as on a page no `mkdocs.yml` governs.
    pub(crate) const ALL: Self = Self {
        admonition: true,
        details: true,
        tabbed: true,
    };
    /// No container read.
    pub(crate) const NONE: Self = Self {
        admonition: false,
        details: false,
        tabbed: false,
    };

    /// Return whether the container `title` opens is read as one, its spaces and `>` aside.
    pub(crate) fn reads(self, title: &str) -> bool {
        let title = title.trim_start_matches([' ', '>']);
        (title.starts_with("!!!") && self.admonition)
            || (title.starts_with("???") && self.details)
            || (title.starts_with("===") && self.tabbed)
    }
}

impl Default for Containers {
    fn default() -> Self {
        Self::ALL
    }
}

/// An extension of Python-Markdown that changes how a page is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Extension {
    /// `admonition`: the containers opening on `!!!`.
    Admonition,
    /// `pymdownx.details`: the containers opening on `???`.
    Details,
    /// `md_in_html`: the Markdown of an element carrying `markdown`.
    MdInHtml,
    /// `pymdownx.tabbed`: the content tabs opening on `===`.
    Tabbed,
}

/// The names of the file of a site, the first one found in a folder.
pub(crate) const SITE_FILES: [&str; 2] = ["mkdocs.yml", "mkdocs.yaml"];

/// What the checks read of a MkDocs site, beside its layout.
#[derive(Clone, Debug)]
pub(crate) struct Site {
    /// Whether `pymdownx.magiclink` makes a link of a bare address.
    pub(crate) magiclink: bool,
    /// Whether a page may use a link or a footnote defined outside it: by `mkdocstrings` or
    /// `autorefs`, or in a file `pymdownx.snippets` appends to every page.
    pub(crate) defines_elsewhere: bool,
    /// Whether the site sets how `toc` makes an anchor of a heading.
    pub(crate) own_anchors: bool,
    /// The marks it reads, `None` when an extension markmot does not know may read them.
    marks: Option<Marks>,
    /// Where its pages are, and which files its build may make.
    pub(crate) files: SiteFiles,
}

impl Site {
    /// Return the marks the site reads, `None` when an extension, a plugin or a hook that markmot
    /// does not know may read them.
    pub(crate) fn marks(&self) -> Option<Marks> {
        self.marks.filter(|_| !self.files.makes_pages())
    }
}

/// How a site reads its lists, which the extension `mdx_truly_sane_lists` can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lists {
    /// Whether four spaces nest a list or a block in an item.
    pub(crate) nest_at_four: bool,
    /// Whether a blank line between two items parts their list.
    pub(crate) part_at_blanks: bool,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            nest_at_four: true,
            part_at_blanks: false,
        }
    }
}

impl Lists {
    /// Return how the extension reads them with `settings`. By default, it nests at two spaces and
    /// parts the lists.
    fn truly_sane(settings: &Node) -> Self {
        let indent = option(settings, "nested_indent");
        let sane = option(settings, "truly_sane").and_then(Node::as_boolean);
        Self {
            nest_at_four: matches!(indent, Some(Node::Number(number)) if number == "4"),
            part_at_blanks: sane != Some(false),
        }
    }
}

/// How a project's site reads its pages: the Jinja of mkdocs-macros, `md_in_html` and the
/// containers its `mkdocs.yml` enables.
///
/// ```
/// use markmot::{Delimiters, Extension, Flavor};
///
/// let mut delimiters = Delimiters::default();
/// delimiters.variable = ["[[", "]]"];
/// let flavor = Flavor::plain()
///     .with(Extension::Admonition)
///     .with_jinja(delimiters)?;
/// # let _ = flavor;
/// # Ok::<(), markmot::SiteError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Flavor {
    /// The Jinja of mkdocs-macros, `None` without that plugin.
    pub(crate) jinja: Option<Dialect>,
    /// Whether `md_in_html` reads Markdown in raw HTML.
    pub(crate) md_in_html: bool,
    /// The containers its extensions enable.
    pub(crate) containers: Containers,
    /// How its lists are read.
    pub(crate) lists: Lists,
    /// Whether a line of a quote that starts with capitals and a colon opens a callout, as the
    /// extension `callouts` reads `> NOTE: a`. This cannot be told for a page of no site.
    pub(crate) callouts: bool,
    /// The MkDocs site the page is part of, `None` for a page of no site.
    pub(crate) site: Option<Site>,
    /// The files of a site that may insert the page in one of its own: the page is then beside that
    /// site, not in it.
    included_by: Option<SiteFiles>,
    /// Whether a plugin or a hook of the site the page is beside may make a page of it.
    may_be_copied: bool,
}

impl Default for Flavor {
    /// The flavor of a page no `mkdocs.yml` governs: mkdocs-macros with its default delimiters, a
    /// tag its lexer rejects being text, `md_in_html` and every container.
    fn default() -> Self {
        Self {
            jinja: Some(Dialect::default()),
            md_in_html: true,
            containers: Containers::ALL,
            lists: Lists::default(),
            callouts: true,
            site: None,
            included_by: None,
            may_be_copied: false,
        }
        .unread_jinja(UnreadJinja::Text)
    }
}

impl Flavor {
    /// Return the flavor of plain Markdown: no Jinja and no [`Extension`].
    #[must_use]
    pub fn plain() -> Self {
        Self {
            jinja: None,
            md_in_html: false,
            containers: Containers::NONE,
            lists: Lists::default(),
            callouts: true,
            site: None,
            included_by: None,
            may_be_copied: false,
        }
    }

    /// Return the flavor with `extension` read too.
    #[must_use]
    pub fn with(mut self, extension: Extension) -> Self {
        let read = match extension {
            Extension::Admonition => &mut self.containers.admonition,
            Extension::Details => &mut self.containers.details,
            Extension::MdInHtml => &mut self.md_in_html,
            Extension::Tabbed => &mut self.containers.tabbed,
        };
        *read = true;
        self
    }

    /// Return the flavor with the Jinja between `delimiters` read, in place of any it had: a page
    /// whose Jinja the lexer rejects is refused, unless [`Flavor::unread_jinja`] sets otherwise.
    ///
    /// # Errors
    ///
    /// Delimiters no lexer can distinguish, an empty one among them.
    pub fn with_jinja(mut self, delimiters: Delimiters) -> Result<Self, SiteError> {
        self.jinja = Some(Dialect::new(delimiters)?);
        Ok(self)
    }

    /// Return the flavor with `unread` made of a page whose Jinja the lexer rejects. A flavor
    /// without Jinja stays as it is.
    #[must_use]
    pub fn unread_jinja(mut self, unread: UnreadJinja) -> Self {
        if let Some(dialect) = &mut self.jinja {
            dialect.unread = unread;
        }
        self
    }

    /// Return the flavor of a page the site does not show, such as the `README.md` beside its
    /// `mkdocs.yml`: read in the same way, and checked as a page of GitHub or GitLab.
    #[must_use]
    pub fn outside_site(mut self) -> Self {
        let files = self.site.take().map(|site| site.files);
        self.callouts = true;
        self.may_be_copied |= files.as_ref().is_some_and(SiteFiles::makes_pages);
        self.included_by = files.filter(|files| files.includes).or(self.included_by);
        self
    }

    /// Return the folder of the pages of a site that may insert the page in one of its own, from
    /// the root of the repository.
    pub(crate) fn included_from(&self) -> Option<String> {
        self.included_by.as_ref()?.docs()
    }

    /// Return whether a site beside the page may show it, inside one of its own or as one of them.
    pub(crate) fn may_be_on_a_site(&self) -> bool {
        self.included_by.is_some() || self.may_be_copied
    }

    /// Return the flavor of a site whose `mkdocs.yml` is in `folder`, a path from the root of the
    /// repository with `/` between its parts; without it, that file is at the root. The checks of
    /// the links to a file read it: see [`Repository`](crate::Repository).
    #[must_use]
    pub fn in_folder(mut self, folder: &str) -> Self {
        let own = self.site.as_mut().map(|site| &mut site.files);
        for files in own.into_iter().chain(&mut self.included_by) {
            files.set_folder(folder);
        }
        self
    }

    /// Return the flavor of a site that is part of another one, which may make pages or change
    /// those there are.
    #[cfg(feature = "cli")]
    pub(crate) fn inside_another_site(mut self) -> Self {
        if let Some(site) = &mut self.site {
            site.files.set_makes_pages();
        }
        self
    }

    /// Return the flavor the text of a `mkdocs.yml` sets, as [`SiteConfig::flavor`] does.
    ///
    /// # Errors
    ///
    /// Those of [`SiteConfig::parse`] and [`SiteConfig::flavor`].
    pub fn from_mkdocs(text: &str) -> Result<Self, SiteError> {
        SiteConfig::parse(text)?.flavor()
    }
}

/// A `mkdocs.yml` as it is written, before the file it inherits from is read.
#[derive(Clone, Debug)]
pub struct SiteConfig {
    /// Its document, a mapping or null.
    document: Node,
}

impl SiteConfig {
    /// Return the configuration `text` holds.
    ///
    /// # Errors
    ///
    /// A text that is no YAML, one whose aliases or nesting pass a bound, one that holds no
    /// mapping, and one a panic stops the parser on.
    pub fn parse(text: &str) -> Result<Self, SiteError> {
        let document = caught(|| {
            yaml::load(text).map_err(|error| SiteError::Yaml {
                line: error.line,
                message: error.message,
            })
        })?;
        if !matches!(document, Node::Mapping(_) | Node::Null) {
            return Err(SiteError::Shape {
                key: "the file",
                takes: "keys and their values",
            });
        }
        Ok(Self { document })
    }

    /// Return the path `INHERIT` gives, from the folder of the file: the file [`SiteConfig::over`]
    /// takes; `None` without one.
    ///
    /// # Errors
    ///
    /// An `INHERIT` that is no text, or an environment variable without a default.
    pub fn parent(&self) -> Result<Option<&str>, SiteError> {
        let Some(path) = self.document.get(INHERIT) else {
            return Ok(None);
        };
        value(path, INHERIT)?
            .as_text()
            .map(Some)
            .ok_or(SiteError::Shape {
                key: INHERIT,
                takes: "the path of a file",
            })
    }

    /// Return the folder of the pages, from the folder of the file: `docs` unless `docs_dir` sets
    /// another one, `None` when that one cannot be told, as for an environment variable without a
    /// default.
    #[must_use]
    pub fn docs_dir(&self) -> Option<&str> {
        let folder = value_of(&self.document, DOCS_DIR).ok()?;
        if *folder == Node::Null {
            return Some("docs");
        }
        folder.as_text()
    }

    /// Return the configuration over `parent`, the one it inherits from, as MkDocs merges the two:
    /// mappings key by key, any other value whole. `INHERIT` is then the one of `parent`.
    #[must_use]
    pub fn over(self, parent: Self) -> Self {
        let mut document = self.document;
        if let Node::Mapping(entries) = &mut document {
            entries.remove(&Node::Text(INHERIT.to_owned()));
        }
        Self {
            document: merged(parent.document, document),
        }
    }

    /// Return the flavor of the pages of the site: its `macros` plugin unless it is disabled, a
    /// page whose Jinja the lexer rejects being refused, and the extensions `markdown_extensions`
    /// holds.
    /// The aggregate extensions (`extra`, `pymdownx.extra`) hold `md_in_html` and no container.
    ///
    /// No environment variable is read: an `!ENV` stands for its default. The Jinja is read where
    /// the environment alone sets whether a page is rendered.
    ///
    /// # Errors
    ///
    /// A key whose value is not of the shape MkDocs takes, a name or a delimiter that is an
    /// environment variable without a default, Jinja delimiters no lexer can distinguish, and an
    /// `INHERIT` left: what the file inherits is not known.
    pub fn flavor(&self) -> Result<Flavor, SiteError> {
        caught(|| self.read_flavor())
    }

    /// Return the flavor as `flavor` does, a panic let through.
    fn read_flavor(&self) -> Result<Flavor, SiteError> {
        if self.parent()?.is_some() {
            return Err(SiteError::Inherits);
        }
        let plugins = entries(&self.document, "plugins")?;
        let macros = plugins
            .iter()
            .find(|(name, settings)| *name == "macros" && !is_disabled(settings));
        let extensions = entries(&self.document, "markdown_extensions")?;
        let listed = |wanted: &[&str]| extensions.iter().any(|(name, _)| wanted.contains(name));
        // Whether the settings of one of the extensions `wanted` hold `key`, whatever its value.
        let sets = |wanted: &[&str], key: &str| {
            extensions
                .iter()
                .filter(|(name, _)| wanted.contains(name))
                .filter_map(|(_, settings)| settings.value().ok())
                .any(|settings| settings.get(key).is_some())
        };
        let runs = |wanted: &[&str]| {
            plugins
                .iter()
                .any(|(name, settings)| wanted.contains(name) && !is_disabled(settings))
        };
        let truly_sane = extensions
            .iter()
            .find(|(name, _)| *name == "mdx_truly_sane_lists")
            .map(|(_, settings)| *settings);
        Ok(Flavor {
            jinja: macros
                .map(|(_, config)| Dialect::from_config(config))
                .transpose()?,
            md_in_html: listed(&[
                "md_in_html",
                "markdown.extensions.md_in_html",
                "extra",
                "markdown.extensions.extra",
                "pymdownx.extra",
            ]),
            containers: Containers {
                admonition: listed(&["admonition", "markdown.extensions.admonition"]),
                details: listed(&["pymdownx.details"]),
                tabbed: listed(&["pymdownx.tabbed"]),
            },
            lists: truly_sane.map_or_else(Lists::default, Lists::truly_sane),
            callouts: listed(&["callouts"]),
            site: Some(Site {
                magiclink: listed(&["pymdownx.magiclink"]),
                defines_elsewhere: runs(&["autorefs", "mkdocstrings"])
                    || sets(&["pymdownx.snippets"], "auto_append"),
                own_anchors: ["slugify", "separator"]
                    .iter()
                    .any(|key| sets(&["toc", "markdown.extensions.toc"], key)),
                marks: Marks::of(&self.document),
                files: SiteFiles::of(&self.document, self.docs_dir()),
            }),
            included_by: None,
            may_be_copied: false,
        })
    }
}

/// Return the value of `key` in the `settings` of an extension, `None` when it has none or when it
/// cannot be told.
fn option<'a>(settings: &'a Node, key: &'static str) -> Option<&'a Node> {
    value(value(settings, key).ok()?.get(key)?, key).ok()
}

/// Return `child` over `parent`: two mappings merged key by key, any other pair as `child`; a child
/// that is empty leaves `parent` as it is.
fn merged(parent: Node, child: Node) -> Node {
    match (parent, child) {
        (Node::Mapping(mut under), Node::Mapping(over)) => {
            for (key, value) in over {
                let value = match under.remove(&key) {
                    Some(inherited @ Node::Mapping(_)) if matches!(value, Node::Mapping(_)) => {
                        merged(inherited, value)
                    }
                    _ => value,
                };
                under.insert(key, value);
            }
            Node::Mapping(under)
        }
        (parent, Node::Null) => parent,
        (_, child) => child,
    }
}

/// Return whether `settings`, those of a plugin, leave it out: MkDocs runs a plugin whose `enabled`
/// is not `false`. One the environment sets, without a default, may run.
fn is_disabled(settings: &Node) -> bool {
    settings
        .value()
        .ok()
        .and_then(|settings| settings.get("enabled")?.value().ok()?.as_boolean())
        .is_some_and(|enabled| !enabled)
}

/// Return `node`, the value of `key` or an entry of it, or its default when it is an environment
/// variable.
pub(crate) fn value<'a>(node: &'a Node, key: &'static str) -> Result<&'a Node, SiteError> {
    node.value().map_err(|name| SiteError::Variable {
        key,
        name: name.to_owned(),
    })
}

/// Return the value `mapping` gives `key`, null when it leaves it out.
pub(crate) fn value_of<'a>(mapping: &'a Node, key: &'static str) -> Result<&'a Node, SiteError> {
    /// The value of a key left out.
    static NULL: Node = Node::Null;
    value(mapping.get(key).unwrap_or(&NULL), key)
}

/// Return the names the value `document` gives `key` lists, with their settings: a sequence of
/// names and of mappings from a name, or one mapping; none for an empty one.
fn entries<'a>(
    document: &'a Node,
    key: &'static str,
) -> Result<Vec<(&'a str, &'a Node)>, SiteError> {
    let wrong = || SiteError::Shape {
        key,
        takes: "a list of names, each alone or with its settings",
    };
    let named = |(name, settings): (&'a Node, &'a Node)| {
        let name = value(name, key)?.as_text().ok_or_else(wrong)?;
        Ok((name, settings))
    };
    let mut found = Vec::new();
    match value_of(document, key)? {
        Node::Null => {}
        Node::Mapping(entries) => {
            found = entries
                .iter()
                .map(named)
                .collect::<Result<_, SiteError>>()?;
        }
        Node::Sequence(entries) => {
            for entry in entries {
                match value(entry, key)? {
                    Node::Text(name) => found.push((name.as_str(), &Node::Null)),
                    Node::Mapping(entries) => {
                        for entry in entries {
                            found.push(named(entry)?);
                        }
                    }
                    Node::Null
                    | Node::Boolean(_)
                    | Node::Number(_)
                    | Node::Sequence(_)
                    | Node::Variable { .. } => return Err(wrong()),
                }
            }
        }
        Node::Boolean(_) | Node::Number(_) | Node::Text(_) | Node::Variable { .. } => {
            return Err(wrong());
        }
    }
    Ok(found)
}

/// Return what `read` returns, a panic of it an error.
fn caught<T>(read: impl FnOnce() -> Result<T, SiteError>) -> Result<T, SiteError> {
    panic::catch_unwind(AssertUnwindSafe(read))
        .unwrap_or_else(|payload| Err(SiteError::Panic(panic_message(payload.as_ref()))))
}

/// Why a `mkdocs.yml` cannot be used. No message quotes a line of it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SiteError {
    /// It is no YAML, or its aliases or its nesting pass a bound.
    #[non_exhaustive]
    Yaml {
        /// The line, counted from 1.
        line: usize,
        /// What is wrong there.
        message: String,
    },
    /// A value is of another shape than the one its key takes.
    #[non_exhaustive]
    Shape {
        /// The key.
        key: &'static str,
        /// What it takes.
        takes: &'static str,
    },
    /// A value the flavor depends on is an environment variable without a default.
    #[non_exhaustive]
    Variable {
        /// The key.
        key: &'static str,
        /// The name of the variable.
        name: String,
    },
    /// The delimiters set for mkdocs-macros cannot be distinguished.
    Delimiters,
    /// It inherits from a file [`SiteConfig::over`] was not given.
    Inherits,
    /// A panic stopped its reading, with this message.
    Panic(String),
}

impl SiteError {
    /// Return the line of the file the error names, counted from 1, if it names one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Yaml { line, .. } => Some(*line),
            Self::Shape { .. }
            | Self::Variable { .. }
            | Self::Delimiters
            | Self::Inherits
            | Self::Panic(_) => None,
        }
    }
}

impl fmt::Display for SiteError {
    /// Write what is wrong, without the line.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Yaml { message, .. } => formatter.write_str(message),
            Self::Shape { key, takes } => write!(formatter, "{key} takes {takes}"),
            Self::Variable { key, name } => write!(
                formatter,
                "{key}: the environment variable {name} has no default"
            ),
            Self::Delimiters => {
                formatter.write_str("the delimiters of mkdocs-macros cannot be distinguished")
            }
            Self::Inherits => write!(formatter, "{INHERIT} names another file, which is not read"),
            Self::Panic(message) => write!(formatter, "its reading stopped on a panic: {message}"),
        }
    }
}

impl Error for SiteError {}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;
    use crate::{jinja, verify};

    /// The source of a `mkdocs.yml` whose aliases expand to a million nodes.
    fn alias_bomb() -> String {
        let mut text = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..6 {
            let row = vec![format!("*a{}", level - 1); 10].join(", ");
            writeln!(text, "a{level}: &a{level} [{row}]").unwrap();
        }
        text + "markdown_extensions: *a5\n"
    }

    #[test]
    fn a_mkdocs_yml_whose_aliases_expand_past_the_bound_is_refused() {
        let error = Flavor::from_mkdocs(&alias_bomb()).unwrap_err();
        assert!(error.to_string().contains("alias"), "{error}");
        assert_eq!(error.line(), Some(5));
        assert!(Flavor::from_mkdocs("a: &a [x]\nb: *a\n").is_ok());
    }

    #[test]
    fn a_front_matter_whose_aliases_expand_past_the_bound_reads_as_none() {
        let page = format!(
            "---\n{}render_macros: false\n---\n\nText {{{{ x }}}}\n",
            alias_bomb()
        );
        assert_eq!(
            jinja::tags(&page, Some(&Dialect::default())).unwrap(),
            ["{{ x }}"]
        );
    }

    #[test]
    fn the_containers_are_those_markdown_extensions_lists() {
        let config = "markdown_extensions:\n  - admonition\n  - pymdownx.tabbed:\n      \
                      alternate_style: true\n  - pymdownx.extra\n";
        let containers = Flavor::from_mkdocs(config).unwrap().containers;
        assert!(containers.admonition && containers.tabbed && !containers.details);
        assert!(containers.reads("> === \"A\"") && !containers.reads("??? note"));
        assert_eq!(Flavor::default().containers, Containers::ALL);
    }

    #[test]
    fn an_aggregate_extension_reads_markdown_in_html() {
        for name in ["extra", "markdown.extensions.extra", "pymdownx.extra"] {
            let config = format!("markdown_extensions: [{name}]\n");
            assert!(Flavor::from_mkdocs(&config).unwrap().md_in_html, "{name}");
        }
        let without = Flavor::from_mkdocs("markdown_extensions: [admonition]\n").unwrap();
        assert!(!without.md_in_html);
    }

    #[test]
    fn the_extensions_may_be_a_mapping() {
        let config = "markdown_extensions:\n  admonition:\n  pymdownx.details: {}\n";
        let containers = Flavor::from_mkdocs(config).unwrap().containers;
        assert!(containers.admonition && containers.details && !containers.tabbed);
        for empty in ["", "markdown_extensions:\n", "plugins: []\n"] {
            let flavor = Flavor::from_mkdocs(empty).unwrap();
            assert!(flavor.jinja.is_none() && !flavor.md_in_html, "{empty}");
        }
    }

    #[test]
    fn a_value_of_another_shape_is_an_error_naming_its_key() {
        for (config, key) in [
            ("plugins: macros\n", "plugins"),
            ("plugins: [[macros]]\n", "plugins"),
            ("plugins: [{macros: 1}]\n", "macros"),
            (
                "plugins: [{macros: {render_by_default: 1}}]\n",
                "render_by_default",
            ),
            (
                "plugins: [{macros: {j2_block_start_string: 1}}]\n",
                "j2_block_start_string",
            ),
            ("markdown_extensions: [1]\n", "markdown_extensions"),
            ("INHERIT: [a]\n", "INHERIT"),
            ("just text\n", "the file"),
        ] {
            let error = Flavor::from_mkdocs(config).unwrap_err().to_string();
            assert!(
                error.starts_with(&format!("{key} takes ")),
                "{config}: {error}"
            );
        }
        let same = "plugins: [{macros: {j2_variable_start_string: '{%'}}]\n";
        assert_eq!(
            Flavor::from_mkdocs(same).unwrap_err(),
            SiteError::Delimiters
        );
    }

    #[test]
    fn the_default_of_an_environment_variable_counts() {
        let config = "plugins: [!ENV [NAME, macros]]\nmarkdown_extensions: !ENV [LIST, [extra]]\n";
        let flavor = Flavor::from_mkdocs(config).unwrap();
        assert!(flavor.md_in_html && flavor.jinja.is_some());
        let config = "plugins: [{macros: {j2_variable_start_string: !ENV [OPEN, '[[']}}]\n";
        let flavor = Flavor::from_mkdocs(config).unwrap();
        assert_eq!(
            jinja::tags("a [[ b }}\n", flavor.jinja.as_ref()).unwrap(),
            ["[[ b }}"]
        );
    }

    /// The pages rendered depend on the environment of the build: none is formatted as if its
    /// Jinja were text.
    #[test]
    fn the_jinja_is_read_where_the_environment_sets_the_rendering() {
        for settings in [
            "render_by_default: !ENV RENDER",
            "render_by_default: !ENV [RENDER, false]",
            "{render_by_default: false, force_render_paths: !ENV PATHS}",
        ] {
            let config = format!("plugins:\n  - macros:\n      {settings}\n");
            let flavor = Flavor::from_mkdocs(&config).unwrap();
            assert_eq!(
                jinja::tags("a {{ b }}\n", flavor.jinja.as_ref()).unwrap(),
                ["{{ b }}"],
                "{settings}"
            );
        }
    }

    #[test]
    fn a_plugin_disabled_reads_no_jinja() {
        let reads = |settings: &str| {
            let config = format!("plugins:\n  - macros: {settings}\n");
            Flavor::from_mkdocs(&config).unwrap().jinja.is_some()
        };
        assert!(!reads("{enabled: false, j2_variable_start_string: '{%'}"));
        assert!(!reads("{enabled: !ENV [CI, false]}"));
        for settings in [
            "{enabled: true}",
            "{enabled: !ENV [CI, true]}",
            "{enabled: !ENV CI}",
        ] {
            assert!(reads(settings), "{settings}");
        }
    }

    #[test]
    fn a_byte_order_mark_hides_no_key() {
        let flavor = Flavor::from_mkdocs("\u{feff}plugins: [macros]\n").unwrap();
        assert!(flavor.jinja.is_some());
    }

    #[test]
    fn an_environment_variable_without_a_default_is_an_error_naming_it() {
        for (config, key) in [
            ("plugins: [!ENV ONE]\n", "plugins"),
            ("plugins: !ENV ONE\n", "plugins"),
            ("plugins: [{macros: !ENV ONE}]\n", "macros"),
            (
                "plugins: [{macros: {j2_block_start_string: !ENV [ONE]}}]\n",
                "j2_block_start_string",
            ),
            ("markdown_extensions: [!ENV ONE]\n", "markdown_extensions"),
            ("INHERIT: !ENV ONE\n", "INHERIT"),
        ] {
            assert_eq!(
                Flavor::from_mkdocs(config).unwrap_err().to_string(),
                format!("{key}: the environment variable ONE has no default"),
                "{config}"
            );
        }
    }

    #[test]
    fn a_flavor_is_built_without_a_mkdocs_yml() {
        let flavor = Flavor::plain();
        assert!(flavor.jinja.is_none() && !flavor.md_in_html);
        assert_eq!(flavor.containers, Containers::NONE);
        let with = |variable| Delimiters {
            variable,
            ..Delimiters::default()
        };
        let flavor = flavor
            .with(Extension::Admonition)
            .with(Extension::Details)
            .with(Extension::Tabbed)
            .with(Extension::MdInHtml)
            .with_jinja(with(["[[", "]]"]))
            .unwrap();
        assert!(flavor.md_in_html && flavor.containers == Containers::ALL);
        assert_eq!(
            jinja::tags("a [[ b ]] {{ c }}\n", flavor.jinja.as_ref()).unwrap(),
            ["[[ b ]]"]
        );
        for wrong in [["{%", "%}"], ["", "]]"], ["[[", ""]] {
            let error = Flavor::plain().with_jinja(with(wrong)).unwrap_err();
            assert_eq!(error, SiteError::Delimiters, "{wrong:?}");
        }
    }

    #[test]
    fn a_site_gives_what_the_checks_read_of_it() {
        let site = |config: &str| Flavor::from_mkdocs(config).unwrap().site.unwrap();
        let plain = site("markdown_extensions: [toc, pymdownx.snippets]\nplugins: [search]\n");
        assert!(!plain.magiclink && !plain.defines_elsewhere && !plain.own_anchors);
        assert!(site("markdown_extensions: [pymdownx.magiclink]\n").magiclink);
        assert!(site("plugins: [{mkdocstrings: {}}]\n").defines_elsewhere);
        assert!(!site("plugins: [{autorefs: {enabled: false}}]\n").defines_elsewhere);
        let appended = "markdown_extensions: [{pymdownx.snippets: {auto_append: [a.md]}}]\n";
        assert!(site(appended).defines_elsewhere);
        let slugs = "markdown_extensions:\n  - toc:\n      slugify: !!python/name:a.b\n";
        assert!(site(slugs).own_anchors);
        assert!(site("markdown_extensions: [{toc: {separator: _}}]\n").own_anchors);
        assert!(Flavor::default().site.is_none() && Flavor::plain().site.is_none());
        let beside = Flavor::from_mkdocs("plugins: []\n").unwrap().outside_site();
        assert!(beside.site.is_none());
    }

    #[test]
    fn the_folder_of_the_pages_is_docs_unless_it_is_set() {
        let folder = |config: &str| {
            let config = SiteConfig::parse(config).unwrap();
            config.docs_dir().map(str::to_owned)
        };
        assert_eq!(folder("site_name: a\n").as_deref(), Some("docs"));
        assert_eq!(
            folder("docs_dir: src/pages\n").as_deref(),
            Some("src/pages")
        );
        assert_eq!(folder("docs_dir: !ENV PAGES\n"), None);
    }

    #[test]
    fn a_panic_is_an_error() {
        let error = caught::<()>(|| panic!("a promise broke")).unwrap_err();
        assert!(error.to_string().ends_with("a promise broke"), "{error}");
        assert_eq!(error.line(), None);
    }

    #[test]
    fn a_configuration_merges_over_the_one_it_inherits_from() {
        let config = |text: &str| SiteConfig::parse(text).unwrap();
        let child = config("INHERIT: base.yml\nplugins: {macros: {render_by_default: true}}\n");
        assert_eq!(child.parent().unwrap(), Some("base.yml"));
        assert_eq!(child.flavor().unwrap_err(), SiteError::Inherits);
        let base = config(
            "plugins: {macros: {j2_variable_start_string: '[['}}\nmarkdown_extensions: [extra]\n",
        );
        let merged = child.over(base);
        assert_eq!(merged.parent().unwrap(), None);
        let flavor = merged.flavor().unwrap();
        assert!(flavor.md_in_html);
        assert_eq!(
            jinja::tags("a [[ b }} {{ c }}\n", flavor.jinja.as_ref()).unwrap(),
            ["[[ b }}"]
        );
    }

    #[test]
    fn a_container_whose_extension_is_off_is_compared_as_code() {
        let (before, after) = ("=== \"A\"\n\n    - x\n", "=== \"A\"\n\n    * x\n");
        assert!(verify::compare(before, after, None, Containers::ALL).is_ok());
        assert!(verify::compare(before, after, None, Containers::NONE).is_err());
    }
}
