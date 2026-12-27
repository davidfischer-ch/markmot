//! The files around a page: which ones are there, and which ones may be missing for a good reason.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::anchors::Anchors;
use super::page::Page;
use super::{Checks, Finding, blocks, files, findings, folders, nav};
use crate::Flavor;
use crate::check::catalog::Id;
use crate::flavor::{SITE_FILES, Site};
use crate::gitignore::{self, Rules, Steps};
use crate::paths::{inside, is_page, joined, parts, split, upward};

/// The bytes a path has at most. No system opens a longer one.
const LONGEST: usize = 4096;
/// The names read at most in a folder for those that start like another one.
const CLOSE_NAMES: usize = 1000;
/// The folders of languages that the pages of a site have at most.
const LANGUAGES: usize = 100;
/// The bytes read at most of all the lists of git.
const LISTS: usize = 1 << 20;
/// The characters of a pattern, a variable or a place to fill in, which no address of a file has.
const NOT_PLAIN: [char; 13] = [
    '{', '}', '<', '>', '[', ']', '$', '*', '|', '"', '\\', '…', '\u{1a}',
];
/// The folders a build makes, when git knows nothing of them.
const BUILT: [&str; 17] = [
    ".venv",
    "_build",
    "_site",
    "build",
    "coverage",
    "dist",
    "gen",
    "generated",
    "htmlcov",
    "node_modules",
    "out",
    "output",
    "public",
    "site",
    "target",
    "tmp",
    "venv",
];
/// What the name of a source has after the name of the page made of it, `page.md.j2`, or in place
/// of its end, `page.fr.md` and `page.mdx`.
const SOURCES: [&str; 13] = [
    "html", "in", "ipynb", "j2", "jinja", "jinja2", "markdown", "md", "mdx", "qmd", "template",
    "tmpl", "tpl",
];
/// The same for an image or another file.
const DRAWINGS: [&str; 13] = [
    "d2",
    "dot",
    "drawio",
    "excalidraw",
    "gv",
    "in",
    "j2",
    "mmd",
    "plantuml",
    "puml",
    "tex",
    "tmpl",
    "uml",
];
/// How the name of the settings of a site generator starts. Such a site has its own way to read an
/// address.
const GENERATORS: [&str; 25] = [
    ".eleventy.",
    ".gitbook.",
    ".vitepress",
    ".vuepress",
    "SUMMARY.md",
    "_config.y",
    "_quarto.y",
    "_sidebar.md",
    "_toc.y",
    "antora.y",
    "astro.config.",
    "book.toml",
    "conf.py",
    "config.toml",
    "docs.json",
    "docusaurus.config.",
    "eleventy.config.",
    "gatsby-config.",
    "hugo.",
    "mint.json",
    "next.config.",
    "nuxt.config.",
    "properdocs.y",
    "rspress.config.",
    "zensical.toml",
];
/// The folders that hold the pages of a site, by their usual name.
pub(super) const DOCS: [&str; 5] = ["content", "doc", "docs", "documentation", "pages"];
/// The folders beside the one of the pages that may hold these settings.
const SITES: [&str; 5] = ["docs-site", "site", "web", "website", "www"];

/// What the checks read around a page. Every path goes from the root of the repository, with `/`
/// between its parts; the root itself is empty.
///
/// A program that holds pages not saved yet returns their text and their names here.
pub trait Files {
    /// Return the names of the files and the folders in `folder`, hidden ones included, as they are
    /// written on the disk; `None` when it is no folder, or when it cannot be read.
    fn names(&mut self, folder: &str) -> Option<Vec<String>>;

    /// Return the text of the file at `path`, `None` when it cannot be read.
    fn text(&mut self, path: &str) -> Option<String>;

    /// Return the flavor of the page at `path`, `None` when it cannot be told.
    fn flavor(&mut self, path: &str) -> Option<Flavor>;
}

/// The checks of the pages of a repository, the links to its files included.
///
/// Each folder and each page is read once, when a link leads there: make another one once the files
/// have changed.
///
/// ```
/// use markmot::{Checks, Files, Flavor, Repository};
///
/// struct Folder;
///
/// impl Files for Folder {
///     fn names(&mut self, folder: &str) -> Option<Vec<String>> {
///         folder.is_empty().then(|| vec!["a.md".into(), "b.md".into()])
///     }
///     fn text(&mut self, path: &str) -> Option<String> {
///         (path == "b.md").then(|| "# B\n".into())
///     }
///     fn flavor(&mut self, _path: &str) -> Option<Flavor> {
///         Some(Flavor::default())
///     }
/// }
///
/// let text = "[b](b.md#b), [c](c.md)\n";
/// let mut repository = Repository::new(Folder);
/// let found = repository.check("a.md", text, &Checks::default(), &Flavor::default());
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].message, "the repository has no file c.md");
/// ```
#[derive(Debug)]
pub struct Repository<F> {
    /// The files.
    files: F,
    /// The names in each folder read, `None` for one that cannot be.
    names: HashMap<String, Option<Names>>,
    /// The `.gitignore` of each folder read, `None` for one that cannot be.
    rules: HashMap<String, Option<Rules>>,
    /// The bytes read of these files.
    listed: usize,
    /// The steps left to match paths with them.
    steps: Steps,
    /// Whether git leaves out each path looked for, or whether this cannot be told.
    ignored: HashMap<String, bool>,
    /// The folders of the submodules, once read, `None` when they cannot be told.
    submodules: OnceCell<Option<HashSet<String>>>,
    /// Whether each folder read holds the settings of a site generator.
    generators: HashMap<String, bool>,
    /// The anchors of each page read, `None` when they cannot be told.
    anchors: HashMap<String, Option<Anchors>>,
}

/// The names of the files and the folders in a folder.
#[derive(Debug)]
struct Names {
    /// The names.
    known: BTreeSet<String>,
    /// A name, by itself in lower case.
    lowered: HashMap<String, String>,
    /// Whether one has a letter written as two characters.
    decomposed: bool,
}

impl Names {
    /// Return those of `names`.
    fn of(names: Vec<String>) -> Self {
        Self {
            lowered: names
                .iter()
                .rev()
                .map(|name| (name.to_lowercase(), name.clone()))
                .collect(),
            decomposed: names.iter().any(|name| is_decomposed(name)),
            known: names.into_iter().collect(),
        }
    }

    /// Return whether `test` holds for what follows `start` in one name at least, or whether too
    /// many names start with it.
    fn any_after(&self, start: &str, test: impl Fn(&str) -> bool) -> bool {
        self.known
            .range(start.to_owned()..)
            .map_while(|name| name.strip_prefix(start))
            .enumerate()
            .any(|(count, rest)| count == CLOSE_NAMES || test(rest))
    }
}

/// What is at a path.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// A file or a folder, at this path.
    Found(String),
    /// Nothing, and the name that was most likely meant, when there is one.
    Missing(Option<Closest>),
    /// Nothing that can be told: the file may be made by a build, or be elsewhere.
    Unknown,
}

/// A name close to the one of a path that leads to nothing.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Closest {
    /// The name in the path.
    wrong: String,
    /// The name on the disk.
    right: String,
}

impl Closest {
    /// Return `right`, the name to write for `wrong`.
    pub(super) fn new(wrong: &str, right: &str) -> Self {
        Self {
            wrong: wrong.to_owned(),
            right: right.to_owned(),
        }
    }

    /// Return `address` with the right name, `None` when it writes the wrong one otherwise.
    pub(super) fn within(&self, address: &str) -> Option<String> {
        let mut names: Vec<&str> = address.split('/').collect();
        let wrong = names.iter().rposition(|name| *name == self.wrong)?;
        names[wrong] = &self.right;
        Some(names.join("/"))
    }
}

impl<F: Files> Repository<F> {
    /// Return the checks of the repository that holds `files`.
    #[must_use]
    pub fn new(files: F) -> Self {
        Self {
            files,
            names: HashMap::new(),
            rules: HashMap::new(),
            listed: 0,
            steps: Steps::default(),
            ignored: HashMap::new(),
            submodules: OnceCell::new(),
            generators: HashMap::new(),
            anchors: HashMap::new(),
        }
    }

    /// Return what `checks` find in `text`, the page at `path`, read in `flavor`, as
    /// [`check()`](crate::check()) does, and in its links to the files of the repository. A page of
    /// a MkDocs site needs the folder of its `mkdocs.yml`: see [`Flavor::in_folder`].
    #[must_use]
    pub fn check(
        &mut self,
        path: &str,
        text: &str,
        checks: &Checks,
        flavor: &Flavor,
    ) -> Vec<Finding> {
        findings(text, checks, flavor, |page, report| {
            folders::headings(page, path, report);
            files::check(page, path, self, report);
            files::admonitions(page, path, self, report);
        })
    }

    /// Return what `checks` find in `text`, a `mkdocs.yml`: the pages its menu names that do not
    /// exist. `flavor` is the one of the pages of the site, with the folder of that file.
    #[must_use]
    pub fn check_site(&mut self, text: &str, checks: &Checks, flavor: &Flavor) -> Vec<Finding> {
        match &flavor.site {
            Some(site) if checks.runs(Id::NavPage, flavor) => nav::check(text, site, self),
            _ => Vec::new(),
        }
    }

    /// Return the names in `folder`, `None` when they cannot be read.
    fn names(&mut self, folder: &str) -> Option<&Names> {
        if !self.names.contains_key(folder) {
            let names = self.files.names(folder);
            self.names.insert(folder.to_owned(), names.map(Names::of));
        }
        self.names[folder].as_ref()
    }

    /// Return whether `folder` holds `name`.
    pub(super) fn holds(&mut self, folder: &str, name: &str) -> bool {
        self.names(folder)
            .is_some_and(|names| names.known.contains(name))
    }

    /// Return whether a file or a folder is at `path`.
    fn is_there(&mut self, path: &str) -> bool {
        let (folder, name) = split(path);
        (folder.is_empty() || self.is_there(folder)) && self.holds(folder, name)
    }

    /// Return what is at `path`.
    pub(super) fn look(&mut self, path: &str) -> Look {
        let mut folder = String::new();
        for name in parts(path) {
            let Some(names) = self.names(&folder) else {
                return Look::Unknown;
            };
            if !names.known.contains(name) {
                return self.missing(path, &folder, name);
            }
            if !folder.is_empty() {
                folder.push('/');
            }
            folder.push_str(name);
        }
        Look::Found(folder)
    }

    /// Return what is at `path` to the pages of `site`, whose plugins may make a file or show
    /// another one in its place.
    pub(super) fn look_on(&mut self, site: &Site, path: &str) -> Look {
        let look = self.look(path);
        if !matches!(look, Look::Missing(_)) {
            return look;
        }
        if site.files.may_make(path, is_page(path))
            || (site.files.translated && self.is_translated(site, path))
        {
            return Look::Unknown;
        }
        look
    }

    /// Return whether the file of `path`, which is not there, is there in one language at least of
    /// `site`: as `logo.fr.png`, or in the folder of a language.
    fn is_translated(&mut self, site: &Site, path: &str) -> bool {
        let (folder, name) = split(path);
        if let Some((stem, end)) = name.rsplit_once('.')
            && let Some(names) = self.names(folder)
            && names.any_after(&format!("{stem}."), |rest| {
                rest.ends_with(&format!(".{end}"))
            })
        {
            return true;
        }
        let Some(docs) = site.files.docs() else {
            return true;
        };
        let Some(path) = inside(path, &docs) else {
            return false;
        };
        let without = path.split_once('/').map(|(_, rest)| rest);
        let languages: Vec<String> = self
            .names(&docs)
            .map(|names| names.known.iter())
            .map(|names| names.filter(|name| is_language(name)).cloned())
            .map(Iterator::collect)
            .unwrap_or_default();
        if languages.len() > LANGUAGES {
            return true;
        }
        languages.iter().any(|language| {
            [Some(path), without].into_iter().flatten().any(|path| {
                let path = format!("{language}/{path}");
                joined(&docs, &path).is_some_and(|path| self.is_there(&path))
            })
        })
    }

    /// Return what `Look` is at `path`, whose part `name` is not in `folder`.
    fn missing(&mut self, path: &str, folder: &str, name: &str) -> Look {
        let last = joined(folder, name).is_none_or(|here| here == path);
        let Some(names) = self.names(folder) else {
            return Look::Unknown;
        };
        // An accent is one character or two: the names may be the same to the reader.
        let decomposed = !name.is_ascii() && (is_decomposed(name) || names.decomposed);
        let made = last && has_source(names, name);
        let right = names.lowered.get(&name.to_lowercase()).cloned();
        if decomposed || made || (!last && BUILT.contains(&name)) || self.is_left_out(path, folder)
        {
            return Look::Unknown;
        }
        let closest = right
            .map(|right| Closest::new(name, &right))
            .filter(|closest| {
                let rest = inside(path, folder).unwrap_or(path);
                let right = closest.within(rest).and_then(|rest| joined(folder, &rest));
                right.is_some_and(|right| matches!(self.look(&right), Look::Found(_)))
            });
        Look::Missing(closest)
    }

    /// Return whether git explains that nothing is at `path`, `folder` being the last folder of it
    /// that exists: it is in a submodule, or git leaves it out.
    pub(super) fn is_left_out(&mut self, path: &str, folder: &str) -> bool {
        self.is_in_submodule(path) || self.is_ignored(path, folder)
    }

    /// Return whether `path` is in a submodule, whose files may not be there, or whether this
    /// cannot be told.
    fn is_in_submodule(&mut self, path: &str) -> bool {
        if self.submodules.get().is_none() {
            let text = self.text_if_any("", ".gitmodules");
            let folders = text.map(|text| text.lines().filter_map(submodule).collect());
            self.submodules.get_or_init(|| folders);
        }
        let folders = self.submodules.get().and_then(Option::as_ref);
        folders.is_none_or(|folders| upward(path).any(|folder| folders.contains(folder)))
    }

    /// Return the text of the file `name` of `folder`, empty without one, and `None` when it cannot
    /// be read.
    fn text_if_any(&mut self, folder: &str, name: &str) -> Option<String> {
        if !self.holds(folder, name) {
            return Some(String::new());
        }
        self.files.text(&joined(folder, name)?)
    }

    /// Return whether git leaves out the file at `path`, or a folder it is in, `folder` being the
    /// last one that exists, or whether this cannot be told.
    fn is_ignored(&mut self, path: &str, folder: &str) -> bool {
        if let Some(known) = self.ignored.get(path) {
            return *known;
        }
        let mut folders: Vec<&str> = upward(folder).collect();
        folders.reverse();
        for folder in &folders {
            if !self.rules.contains_key(*folder) {
                let rules = self.rules_of(folder);
                self.rules.insert((*folder).to_owned(), rules);
            }
        }
        let lists: Option<Vec<&Rules>> = folders
            .iter()
            .map(|folder| self.rules[*folder].as_ref())
            .collect();
        let ignored = lists
            .and_then(|lists| {
                gitignore::leave_out(path, lists.into_iter().enumerate(), &mut self.steps)
            })
            .unwrap_or(true);
        self.ignored.insert(path.to_owned(), ignored);
        ignored
    }

    /// Return the lines of the `.gitignore` of `folder`, after those of `.git/info/exclude` for the
    /// root, and `None` when they cannot be read, or once too many were.
    fn rules_of(&mut self, folder: &str) -> Option<Rules> {
        if self.listed > LISTS {
            return None;
        }
        let mut text = self.text_if_any(folder, ".gitignore")?;
        if folder.is_empty() {
            text = self.text_if_any(".git/info", "exclude")? + "\n" + &text;
        }
        self.listed += text.len();
        Rules::of(&text)
    }

    /// Return whether a site generator other than MkDocs may show the pages of `folder`: its
    /// settings are in a folder above them, or beside one.
    pub(super) fn has_generator(&mut self, folder: &str) -> bool {
        upward(folder).any(|above| {
            self.holds_generator(above)
                || (above != folder
                    && SITES.iter().any(|site| {
                        self.holds(above, site)
                            && joined(above, site).is_some_and(|site| self.holds_generator(&site))
                    }))
        })
    }

    /// Return whether a folder beside the one of `folder`, or beside one above it, holds the
    /// `mkdocs.yml` of a site, which may take in pages out of its own folder.
    pub(super) fn has_site_beside(&mut self, folder: &str) -> bool {
        upward(folder).any(|above| {
            let mut names = SITES.iter().chain(&DOCS);
            names.any(|name| {
                self.holds(above, name)
                    && joined(above, name).is_some_and(|beside| {
                        SITE_FILES.iter().any(|file| self.holds(&beside, file))
                    })
            })
        })
    }

    /// Return whether `folder` holds the settings of a site generator other than MkDocs, or of
    /// MkDocs under another name than its own.
    fn holds_generator(&mut self, folder: &str) -> bool {
        if let Some(known) = self.generators.get(folder) {
            return *known;
        }
        let found = self.names(folder).is_some_and(|names| {
            names.known.iter().any(|name| {
                let own = SITE_FILES.contains(&name.as_str());
                let end = name.rsplit_once('.').map_or("", |(_, end)| end);
                let other = name.starts_with("mkdocs") && matches!(end, "yml" | "yaml");
                (other && !own) || GENERATORS.iter().any(|start| name.starts_with(start))
            })
        });
        self.generators.insert(folder.to_owned(), found);
        found
    }

    /// Return the anchors of the page at `path`, `None` when they cannot be told.
    pub(super) fn anchors(&mut self, path: &str) -> Option<&Anchors> {
        if !self.anchors.contains_key(path) {
            let anchors = self.read_anchors(path);
            self.anchors.insert(path.to_owned(), anchors);
        }
        self.anchors[path].as_ref()
    }

    /// Return the anchors `anchors` returns, read from the page. A page that holds text written
    /// elsewhere, or that a plugin may change, has anchors that cannot be told.
    fn read_anchors(&mut self, path: &str) -> Option<Anchors> {
        let flavor = self.files.flavor(path)?;
        let site = flavor.site.as_ref();
        if site.is_some_and(|site| site.files.makes_pages() || site.files.translated) {
            return None;
        }
        let page = Page::of(&self.files.text(path)?, &flavor);
        let told = blocks::misread(&page).is_none() && !page.is_open();
        told.then(|| Anchors::of(&page))
    }
}

/// Return whether `path` may be the path of a file: no pattern, no variable and no website.
pub(super) fn is_plain(path: &str) -> bool {
    path.len() <= LONGEST
        && !path.contains(NOT_PLAIN)
        && !path.contains("...")
        && !path.contains("://")
}

/// Return whether one of `names` may be the source of the file `name`, which is not there.
fn has_source(names: &Names, name: &str) -> bool {
    let page = is_page(name) || !name.contains('.');
    let ends: &[&str] = if page { &SOURCES } else { &DRAWINGS };
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    names.any_after(&format!("{stem}."), |rest| {
        rest.split('.').any(|end| ends.contains(&end))
    })
}

/// Return whether the folder `name` may hold the pages of a language, such as `fr` or `pt-BR`.
fn is_language(name: &str) -> bool {
    let mut parts = name.split(['-', '_']);
    parts.next().is_some_and(|part| matches!(part.len(), 2 | 3))
        && name.len() <= 12
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Return the folder of a submodule that `line` of a `.gitmodules` gives, `None` for another line.
fn submodule(line: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    if !key.trim().eq_ignore_ascii_case("path") {
        return None;
    }
    // A comment ends the line outside quotes, and a `\` stands before a quote.
    let (mut folder, mut quoted) = (String::new(), false);
    let mut characters = value.trim().chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => quoted = !quoted,
            '\\' => folder.extend(characters.next()),
            '#' | ';' if !quoted => break,
            _ => folder.push(character),
        }
    }
    joined("", folder.trim_end())
}

/// Return whether `name` has a letter written as two characters, which one character can write.
fn is_decomposed(name: &str) -> bool {
    name.chars().any(|character| {
        matches!(character, '\u{300}'..='\u{36f}' | '\u{1100}'..='\u{11ff}' | '\u{3099}'
            | '\u{309a}')
    })
}
