//! How the site a page belongs to reads it.

use std::error::Error;
use std::fmt;

use yaml_rust2::Yaml;

use crate::jinja::{Dialect, UnreadJinja};
use crate::yaml;

/// The key of a `mkdocs.yml` naming the file it inherits from.
const INHERIT: &str = "INHERIT";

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
    #[cfg(test)]
    const NONE: Self = Self {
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

/// How a project's site reads its pages: the Jinja of mkdocs-macros, `md_in_html` and the
/// containers its `mkdocs.yml` enables.
#[derive(Clone, Debug)]
pub struct Flavor {
    /// The Jinja of mkdocs-macros, `None` without that plugin.
    pub(crate) jinja: Option<Dialect>,
    /// Whether `md_in_html` reads Markdown in raw HTML.
    pub(crate) md_in_html: bool,
    /// The containers its extensions enable.
    pub(crate) containers: Containers,
}

impl Default for Flavor {
    /// The flavor of a page no `mkdocs.yml` governs: mkdocs-macros with its default delimiters, a
    /// tag its lexer rejects being text, `md_in_html` and every container.
    fn default() -> Self {
        Self {
            jinja: Some(Dialect::default()),
            md_in_html: true,
            containers: Containers::ALL,
        }
        .unread_jinja(UnreadJinja::Text)
    }
}

impl Flavor {
    /// Return the flavor with `unread` made of a page whose Jinja the lexer rejects. A flavor
    /// without Jinja stays as it is.
    #[must_use]
    pub fn unread_jinja(mut self, unread: UnreadJinja) -> Self {
        if let Some(dialect) = &mut self.jinja {
            dialect.unread = unread;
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
    document: Yaml,
}

impl SiteConfig {
    /// Return the configuration `text` holds.
    ///
    /// # Errors
    ///
    /// A text that is no YAML, one whose aliases or nesting pass a bound, and one that holds no
    /// mapping.
    pub fn parse(text: &str) -> Result<Self, SiteError> {
        let document = yaml::load(text).map_err(|error| SiteError::Yaml {
            line: error.line,
            message: error.message,
        })?;
        if !matches!(document, Yaml::Hash(_) | Yaml::Null) {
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
    /// An `INHERIT` that is no string.
    pub fn parent(&self) -> Result<Option<&str>, SiteError> {
        let path = &self.document[INHERIT];
        if path.is_badvalue() {
            return Ok(None);
        }
        path.as_str().map(Some).ok_or(SiteError::Shape {
            key: INHERIT,
            takes: "the path of a file",
        })
    }

    /// Return the configuration over `parent`, the one it inherits from, as MkDocs merges the two:
    /// mappings key by key, any other value whole. `INHERIT` is then the one of `parent`.
    #[must_use]
    pub fn over(self, parent: Self) -> Self {
        let mut document = self.document;
        if let Yaml::Hash(entries) = &mut document {
            entries.remove(&Yaml::String(INHERIT.to_owned()));
        }
        Self {
            document: merged(parent.document, document),
        }
    }

    /// Return the flavor the configuration sets: its `macros` plugin, a page whose Jinja the lexer
    /// rejects being refused, and the extensions `markdown_extensions` holds. The aggregate
    /// extensions (`extra`, `pymdownx.extra`) hold `md_in_html` and no container.
    ///
    /// # Errors
    ///
    /// A key whose value is not of the shape MkDocs takes, Jinja delimiters no lexer can tell
    /// apart, and an `INHERIT` left: what the file inherits is not known.
    pub fn flavor(&self) -> Result<Flavor, SiteError> {
        if self.parent()?.is_some() {
            return Err(SiteError::Inherits);
        }
        let plugins = entries(&self.document["plugins"], "plugins")?;
        let macros = plugins.iter().find(|(name, _)| *name == "macros");
        let extensions = entries(&self.document["markdown_extensions"], "markdown_extensions")?;
        let listed = |wanted: &[&str]| extensions.iter().any(|(name, _)| wanted.contains(name));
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
        })
    }
}

/// Return `child` over `parent`: two mappings merged key by key, any other pair as `child`; a child
/// that is empty leaves `parent` as it is.
fn merged(parent: Yaml, child: Yaml) -> Yaml {
    match (parent, child) {
        (Yaml::Hash(mut under), Yaml::Hash(over)) => {
            for (key, value) in over {
                let value = match under.remove(&key) {
                    Some(inherited @ Yaml::Hash(_)) if matches!(value, Yaml::Hash(_)) => {
                        merged(inherited, value)
                    }
                    _ => value,
                };
                under.insert(key, value);
            }
            Yaml::Hash(under)
        }
        (parent, Yaml::Null) => parent,
        (_, child) => child,
    }
}

/// Return the names `value`, held by `key`, lists with their settings: a sequence of names and of
/// mappings from a name, or one mapping; none for an empty one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "yaml-rust2's `Yaml`, read for the shapes MkDocs takes"
)]
fn entries<'a>(value: &'a Yaml, key: &'static str) -> Result<Vec<(&'a str, &'a Yaml)>, SiteError> {
    let wrong = SiteError::Shape {
        key,
        takes: "a list of names, each alone or with its settings",
    };
    let named = |(name, settings): (&'a Yaml, &'a Yaml)| Some((name.as_str()?, settings));
    let found: Option<Vec<_>> = match value {
        Yaml::Null | Yaml::BadValue => Some(Vec::new()),
        Yaml::Hash(entries) => entries.iter().map(named).collect(),
        Yaml::Array(entries) => {
            let mut found = Vec::new();
            for entry in entries {
                match entry {
                    Yaml::String(name) => found.push((name.as_str(), &Yaml::Null)),
                    Yaml::Hash(entries) => match entries.iter().map(named).collect() {
                        Some(named) => found.extend::<Vec<_>>(named),
                        None => return Err(wrong),
                    },
                    _ => return Err(wrong),
                }
            }
            Some(found)
        }
        _ => None,
    };
    found.ok_or(wrong)
}

/// Why a `mkdocs.yml` cannot be used. No message quotes a line of it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SiteError {
    /// It is no YAML, or its aliases or its nesting pass a bound.
    Yaml {
        /// The line, counted from 1.
        line: usize,
        /// What is wrong there.
        message: String,
    },
    /// A value is of another shape than the one its key takes.
    Shape {
        /// The key.
        key: &'static str,
        /// What it takes.
        takes: &'static str,
    },
    /// The delimiters set for mkdocs-macros cannot be told apart.
    Delimiters,
    /// It inherits from a file [`SiteConfig::over`] was not given.
    Inherits,
}

impl SiteError {
    /// Return the line of the file the error names, counted from 1, if it names one.
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Yaml { line, .. } => Some(*line),
            Self::Shape { .. } | Self::Delimiters | Self::Inherits => None,
        }
    }
}

impl fmt::Display for SiteError {
    /// Write what is wrong, without the line.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Yaml { message, .. } => formatter.write_str(message),
            Self::Shape { key, takes } => write!(formatter, "{key} takes {takes}"),
            Self::Delimiters => {
                formatter.write_str("the delimiters of mkdocs-macros cannot be told apart")
            }
            Self::Inherits => write!(formatter, "{INHERIT} names another file, which is not read"),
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
