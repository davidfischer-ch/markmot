//! The files of a MkDocs site: where its pages are, and which files its plugins may make.

use super::entries;
use crate::gitignore::{Rules, Steps, leave_out};
use crate::paths::{inside, joined};
use crate::yaml::Node;

/// The plugins that make no file a page links to by its name. Any other one, unknown here, may
/// make pages.
const HARMLESS: [&str; 39] = [
    "autorefs",
    "awesome-nav",
    "awesome-pages",
    "callouts",
    "exclude-search",
    "gh-admonitions",
    "git-authors",
    "git-committers",
    "git-committers-2",
    "git-revision-date",
    "git-revision-date-localized",
    "glightbox",
    "htmlproofer",
    "image-captions",
    "img2fig",
    "include-markdown",
    "info",
    "literate-nav",
    "macros",
    "markdownextradata",
    "mermaid2",
    "meta",
    "mike",
    "minify",
    "mkdocstrings",
    "offline",
    "open-in-new-tab",
    "optimize",
    "panzoom",
    "privacy",
    "redirects",
    "search",
    "section-index",
    "social",
    "spellcheck",
    "swagger-ui-tag",
    "table-reader",
    "tags",
    "typeset",
];
/// The plugins that make images or other files, and no page.
const MAKES_FILES: [&str; 12] = [
    "build_plantuml",
    "charts",
    "d2",
    "diagrams",
    "drawio",
    "drawio-exporter",
    "kroki",
    "llmstxt",
    "pdf-export",
    "plantuml",
    "rss",
    "with-pdf",
];
/// The files of the built-in themes and of Material for MkDocs, or the start of their paths, and
/// those MkDocs writes for each site.
const OF_THEMES: [&str; 11] = [
    "assets/images/favicon.png",
    "assets/javascripts/",
    "assets/stylesheets/",
    "css/",
    "fonts/",
    "img/favicon.ico",
    "img/grid.png",
    "js/",
    "search/",
    "sitemap.xml",
    "webfonts/",
];
/// The plugins that insert a file in a page.
const INCLUDES: [&str; 2] = ["include-markdown", "macros"];

/// What the build of a site may make beside its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Makes {
    /// Nothing a page links to.
    Nothing,
    /// Images and other files.
    Files,
    /// Pages, and any other file.
    Pages,
}

/// The files of a site.
#[derive(Clone, Debug)]
pub(crate) struct SiteFiles {
    /// The folder of its `mkdocs.yml`, from the root of the repository.
    folder: String,
    /// The folder of its pages, from that one, `None` when it cannot be told.
    docs: Option<String>,
    /// The folder of the files it adds to its theme.
    theme: Option<String>,
    /// Whether an address starting with `/` is one from the folder of the pages.
    pub(crate) absolute: bool,
    /// What its plugins and its hooks may make.
    makes: Makes,
    /// The folders a plugin makes pages in, from the one of the pages.
    made: Vec<String>,
    /// Whether it shows a page in place of another one, by its language.
    pub(crate) translated: bool,
    /// Whether a page may hold another one, whose links are then read from its place.
    pub(crate) includes: bool,
    /// The files it leaves out, `None` when they cannot be told.
    excluded: Option<Rules>,
}

impl SiteFiles {
    /// Return those the configuration `document` sets, `docs` being the folder of the pages.
    pub(super) fn of(document: &Node, docs: Option<&str>) -> Self {
        let text = |node: Option<&Node>| Some(node?.value().ok()?.as_text()?.to_owned());
        let within = |node: Option<&Node>, key: &str| node?.value().ok()?.get(key).cloned();
        let validation = document.get("validation");
        let absolute = within(validation, "absolute_links")
            .or_else(|| within(within(validation, "links").as_ref(), "absolute_links"));
        let excluded = ["exclude_docs", "draft_docs"]
            .into_iter()
            .map(|key| document.get(key))
            .filter(|node| !matches!(node, None | Some(Node::Null)))
            .map(text)
            .collect::<Option<Vec<String>>>();
        let mut files = Self {
            folder: String::new(),
            docs: docs.map(str::to_owned),
            theme: text(within(document.get("theme"), "custom_dir").as_ref()),
            absolute: text(absolute.as_ref()).as_deref() == Some("relative_to_docs"),
            makes: match document.get("hooks") {
                None | Some(Node::Null) => Makes::Nothing,
                Some(_) => Makes::Pages,
            },
            made: Vec::new(),
            translated: false,
            includes: entries(document, "markdown_extensions").is_ok_and(|extensions| {
                let names = ["pymdownx.snippets", "markdown_include.include"];
                extensions.iter().any(|(name, _)| names.contains(name))
            }),
            excluded: excluded.and_then(|lines| Rules::of(&lines.join("\n"))),
        };
        // A plugin that is disabled counts: the environment of the build may enable it.
        for (name, settings) in entries(document, "plugins").unwrap_or_default() {
            let name = name.strip_prefix("material/").unwrap_or(name);
            files.includes |= INCLUDES.contains(&name);
            match name {
                "blog" => {
                    let folder = text(within(Some(settings), "blog_dir").as_ref());
                    files.made.push(folder.unwrap_or_else(|| name.to_owned()));
                }
                "i18n" => files.translated = true,
                _ if MAKES_FILES.contains(&name) => files.makes = files.makes.max(Makes::Files),
                _ if HARMLESS.contains(&name) => {}
                _ => files.makes = Makes::Pages,
            }
        }
        files
    }

    /// Set the folder of the `mkdocs.yml`, from the root of the repository.
    pub(super) fn set_folder(&mut self, folder: &str) {
        folder.clone_into(&mut self.folder);
    }

    /// Return the folder of the pages, `None` when it cannot be told or is out of the repository.
    pub(crate) fn docs(&self) -> Option<String> {
        self.placed(self.docs.as_deref())
    }

    /// Return the folder of the files added to the theme, when there is one.
    pub(crate) fn theme(&self) -> Option<String> {
        self.placed(self.theme.as_deref())
    }

    /// Take in that a site above this one may make pages, or change those there are.
    #[cfg(feature = "cli")]
    pub(super) fn set_makes_pages(&mut self) {
        self.makes = Makes::Pages;
    }

    /// Return whether the site leaves out the page at `path`, from the root of the repository, or
    /// whether this cannot be told. Such a page may be shown only inside another one.
    pub(crate) fn leaves_out(&self, path: &str) -> bool {
        let Some(docs) = self.docs() else {
            return true;
        };
        let path = inside(path, &docs).unwrap_or_default();
        self.excluded.as_ref().is_none_or(|rules| {
            leave_out(path, [(0, rules)], &mut Steps::default()).unwrap_or(true)
        })
    }

    /// Return whether a plugin or a hook may make pages, or change those there are.
    pub(crate) fn makes_pages(&self) -> bool {
        self.makes == Makes::Pages
    }

    /// Return the path of `folder`, one the configuration sets, from the root of the repository.
    fn placed(&self, folder: Option<&str>) -> Option<String> {
        let folder = folder.filter(|folder| !folder.starts_with('/') && !folder.contains('\\'))?;
        joined(&self.folder, folder)
    }

    /// Return whether the build may make the file at `path`, from the root of the repository, a
    /// page when `page`.
    pub(crate) fn may_make(&self, path: &str, page: bool) -> bool {
        let Some(path) = self
            .docs()
            .and_then(|docs| Some(inside(path, &docs)?.to_owned()))
        else {
            // A link that leaves the folder of the pages may lead to those of another site.
            return self.makes_pages();
        };
        let least = if page { Makes::Pages } else { Makes::Files };
        let any = self.makes >= least;
        let holds =
            |made: &String| joined("", made).is_none_or(|made| inside(&path, &made).is_some());
        let of_theme = !page && OF_THEMES.iter().any(|start| path.starts_with(start));
        any || of_theme || self.made.iter().any(holds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Flavor;

    /// Return the files the `mkdocs.yml` `config` sets.
    fn files(config: &str) -> SiteFiles {
        Flavor::from_mkdocs(config).unwrap().site.unwrap().files
    }

    #[test]
    fn a_plugin_nothing_is_known_of_may_make_any_page() {
        for (config, page, file) in [
            ("plugins: [search, material/tags]\n", false, false),
            ("plugins: [gen-files]\n", true, true),
            ("plugins: [diagrams]\n", false, true),
            ("hooks: [a.py]\n", true, true),
            ("plugins: [blog]\n", false, false),
            ("plugins: [{blog: {blog_dir: .}}]\n", true, true),
            ("plugins: [{blog: {blog_dir: news}}]\n", true, true),
        ] {
            let files = files(config);
            assert_eq!(files.may_make("docs/news/a.md", true), page, "{config}");
            assert_eq!(files.may_make("docs/news/a.png", false), file, "{config}");
            assert_eq!(
                files.may_make("README.md", true),
                files.makes_pages(),
                "{config}"
            );
            assert!(files.may_make("docs/img/favicon.ico", false), "{config}");
        }
    }

    #[test]
    fn the_folders_are_those_from_the_root_of_the_repository() {
        let flavor = Flavor::from_mkdocs(
            "docs_dir: ../pages\ntheme: {name: material, custom_dir: overrides}\n\
             validation: {links: {absolute_links: relative_to_docs}}\n",
        );
        let files = flavor.unwrap().in_folder("site/en").site.unwrap().files;
        assert_eq!(files.docs().as_deref(), Some("site/pages"));
        assert_eq!(files.theme().as_deref(), Some("site/en/overrides"));
        assert!(files.absolute);
        let beside = |flavor: Flavor| flavor.outside_site().in_folder("a").included_from();
        let config = "docs_dir: b\nplugins: [macros]\n";
        let flavor = Flavor::from_mkdocs(config).unwrap();
        assert_eq!(beside(flavor.clone()).as_deref(), Some("a/b"));
        assert_eq!(beside(flavor.outside_site()).as_deref(), Some("a/b"));
        assert_eq!(self::files("docs_dir: /srv/docs\n").docs(), None);
        assert_eq!(self::files("docs_dir: ../docs\n").docs(), None);
        assert!(self::files("validation: {absolute_links: relative_to_docs}\n").absolute);
        assert!(!self::files("validation: {absolute_links: warn}\n").absolute);
    }
}
