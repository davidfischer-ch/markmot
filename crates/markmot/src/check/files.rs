//! The links of a page to the files of its repository.
//!
//! GitHub, GitLab and MkDocs do not read an address in the same way, and other sites read pages
//! too. A link is reported when it leads to nothing for every one that may show the page.

use std::sync::LazyLock;

use regex::Regex;

use super::Report;
use super::anchors::decoded;
use super::catalog::Id;
use super::page::{Link, LinkKind, Page};
use super::repository::{Closest, DOCS, Files, Look, Repository, is_plain};
use super::{folders, look_alike};
use crate::blocks::{ADMONITION, indentation, is_blank};
use crate::flavor::Site;
use crate::paths::{inside, is_page, joined, parts, split, upward};

/// The start of an address with a scheme, such as `https:` or `mailto:`.
static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("a valid pattern"));
/// The line of a file, as an editor or a compiler writes it: `main.rs:12` or `main.rs:12:3`.
static LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?::[0-9]+(?:-[0-9]+)?){1,2}$").expect("a valid pattern"));
/// The first name of an address that a forge or a wiki reads as one of its own pages.
const FORGE: [&str; 19] = [
    "-",
    "actions",
    "blob",
    "commit",
    "commits",
    "compare",
    "discussions",
    "issues",
    "labels",
    "merge_requests",
    "milestones",
    "projects",
    "pull",
    "pulls",
    "raw",
    "releases",
    "tags",
    "tree",
    "wiki",
];
/// The folders whose pages are shown elsewhere than where they are, as a part of another page or in
/// another project, or are no pages of the project. One starting with `_` is another.
const ELSEWHERE: [&str; 20] = [
    "archetypes",
    "common",
    "fixtures",
    "fragments",
    "include",
    "includes",
    "issue_template",
    "issue_templates",
    "merge_request_templates",
    "node_modules",
    "partial",
    "partials",
    "pull_request_template",
    "reusables",
    "shared",
    "snippets",
    "template",
    "templates",
    "testdata",
    "vendor",
];
/// The folders of tests: the pages of a folder in one of them are examples.
const TESTS: [&str; 5] = ["__tests__", "spec", "test", "tests", "testsuite"];
/// The pages whose links are read by a program of their own. mdBook makes the pages that its
/// `SUMMARY.md` names.
const OTHER_PAGES: [&str; 3] = [
    "issue_template.md",
    "pull_request_template.md",
    "summary.md",
];
/// The pages at the root of a wiki.
const WIKI: [&str; 4] = ["Home.md", "_Sidebar.md", "_sidebar.md", "home.md"];
/// The ends of the name of a website, for the address of one written without `https://`.
const DOMAINS: [&str; 10] = [
    "app", "com", "dev", "edu", "gov", "io", "ly", "me", "net", "org",
];

/// A link to a file or a folder.
struct Target {
    /// Its path as the link writes it, without its anchor.
    written: String,
    /// The same, its encoded characters read, without what a server reads after a `?`.
    path: String,
    /// Its anchor, empty without one.
    anchor: String,
    /// Whether it starts at the root of a site or of the repository.
    absolute: bool,
}

impl Target {
    /// Return the target of `address`, `None` when it leads elsewhere than to a file, or when that
    /// cannot be told.
    fn of(address: &str) -> Option<Self> {
        if address.starts_with(['#', '?', '@', '~']) || address.starts_with("//") {
            return None;
        }
        if SCHEME.is_match(address) || !is_plain(address) {
            return None;
        }
        let (written, anchor) = address.split_once('#').unwrap_or((address, ""));
        let path = decoded(written.split('?').next().unwrap_or(written));
        let path = LINE.replace(path.trim(), "").into_owned();
        let absolute = path.starts_with('/');
        if !is_plain(&path) || path.contains("path/to/") || parts(&path).next().is_none() {
            return None;
        }
        Some(Self {
            written: written.to_owned(),
            path,
            anchor: anchor.to_owned(),
            absolute,
        })
    }

    /// Return its last name.
    fn name(&self) -> &str {
        split(self.path.trim_end_matches('/')).1
    }

    /// Return the end of its name after the last `.`, `None` for a folder or a name such as
    /// `LICENSE`.
    fn end(&self) -> Option<&str> {
        let (stem, end) = self.name().rsplit_once('.')?;
        let known = !stem.is_empty()
            && end.starts_with(|first: char| first.is_ascii_alphabetic())
            && end.chars().all(|letter| letter.is_ascii_alphanumeric());
        (known && !self.path.ends_with('/')).then_some(end)
    }

    /// Return whether it is a page of a website, which may be built from anything.
    fn is_built(&self) -> bool {
        self.end()
            .is_some_and(|end| matches!(end.to_ascii_lowercase().as_str(), "html" | "htm"))
    }

    /// Return what to do about it when it leads to nothing, `closest` being the name most likely
    /// meant.
    fn fix(&self, closest: Option<&Closest>) -> String {
        if let Some(right) = closest.and_then(|closest| closest.within(&self.written)) {
            return format!("write {right}");
        }
        let first = parts(&self.path).next().unwrap_or("");
        let domain = first.rsplit_once('.').is_some_and(|(_, end)| {
            !self.absolute && (DOMAINS.contains(&end) || first.starts_with("www."))
        });
        let written = &self.written;
        if domain && first.contains('@') {
            format!("write mailto:{written}")
        } else if domain {
            format!("write https://{written}")
        } else {
            "write the path of a file that exists".to_owned()
        }
    }
}

/// What shows a page that is part of no MkDocs site.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShownBy {
    /// GitHub or GitLab, the page being a README.
    Readme,
    /// GitHub or GitLab, for all that is known.
    Forge,
    /// Another site, as its front matter shows.
    Site,
    /// The site of a generator whose settings are there.
    Generator,
}

/// Where the links of a page start from.
struct Origin<'a> {
    /// The folder of the page.
    folder: &'a str,
    /// The folder of the address MkDocs gives the page: `docs/a/` for `docs/a.md`.
    shown: String,
    /// The site of the page.
    site: Option<&'a Site>,
    /// The folder of a site that may insert the page in one of its own.
    included_from: Option<String>,
    /// What shows the page, when it is no MkDocs site.
    shown_by: ShownBy,
    /// Whether the root is known to be the one of a repository.
    rooted: bool,
}

impl<'a> Origin<'a> {
    /// Return the origin of the links of `page`, at `path` in `around`.
    fn of<F: Files>(page: &'a Page, path: &'a str, around: &mut Repository<F>) -> Self {
        let (folder, name) = split(path);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let shown = match stem {
            "index" | "README" => folder.to_owned(),
            _ => joined(folder, stem).unwrap_or_default(),
        };
        let front = page.source.front > 0;
        let readme = !front && stem.to_ascii_lowercase().starts_with("readme");
        let shown_by = if readme && folder.is_empty() {
            ShownBy::Readme
        } else if around.has_generator(folder) {
            ShownBy::Generator
        } else if readme {
            ShownBy::Readme
        } else if front {
            ShownBy::Site
        } else {
            ShownBy::Forge
        };
        Self {
            folder,
            shown,
            site: page.flavor.site.as_ref(),
            included_from: page.flavor.included_from(),
            shown_by,
            rooted: around.holds("", ".git"),
        }
    }

    /// Return each path `target`, the address of `link`, may lead to, `None` when one that is not
    /// there would not be certain to be a mistake.
    fn candidates(&self, target: &Target, link: &Link) -> Option<Vec<String>> {
        self.site.map_or_else(
            || self.on_a_forge(target),
            |site| self.on_mkdocs(target, link, site),
        )
    }

    /// Return the paths `candidates` returns, the page being one of the MkDocs site `site`.
    fn on_mkdocs(&self, target: &Target, link: &Link, site: &Site) -> Option<Vec<String>> {
        let docs = site.files.docs()?;
        let page = is_page(&target.path);
        // MkDocs leaves the address of a folder or of an HTML page as it is: the site may have one
        // that no page of the repository makes.
        if target.end().is_none() || target.is_built() {
            return None;
        }
        let mut found = Vec::new();
        if target.absolute {
            // Without this setting, the address is one of the whole website.
            if !page && !site.files.absolute {
                return None;
            }
            found.push(joined(&docs, &target.path)?);
            found.extend(joined("", &target.path));
        } else {
            found.push(joined(self.folder, &target.path)?);
        }
        if page {
            return Some(found);
        }
        if !target.absolute {
            // An address MkDocs does not change, as in a tag, starts from the one of the page.
            let shown = joined(&self.shown, &target.path)?;
            if inside(&shown, &docs).is_none() && link.kind == LinkKind::Tag {
                return None;
            }
            found.push(shown);
        }
        // The files of the theme are shown among those of the pages.
        if let Some(theme) = site.files.theme() {
            let from_docs = found
                .iter()
                .filter_map(|path| inside(path, &docs))
                .filter_map(|path| joined(&theme, path))
                .collect::<Vec<_>>();
            found.extend(from_docs);
        }
        Some(found)
    }

    /// Return the paths `candidates` returns, the page being one of no MkDocs site.
    fn on_a_forge(&self, target: &Target) -> Option<Vec<String>> {
        let page = is_page(&target.path);
        let own = matches!(self.shown_by, ShownBy::Readme | ShownBy::Forge);
        let first = parts(&target.path).next().unwrap_or("");
        if target.is_built() || FORGE.contains(&first) || (!own && !page) {
            return None;
        }
        // Where GitLab puts a file added to a text.
        if target.absolute && first == "uploads" {
            return None;
        }
        if target.end().is_none() && (target.absolute || !is_name(&target.path)) {
            return None;
        }
        let mut found = Vec::new();
        if target.absolute {
            if !self.rooted {
                return None;
            }
            // Another site may start from any folder above the page.
            found.extend(upward(self.folder).filter_map(|above| joined(above, &target.path)));
            found.reverse();
        } else {
            found.push(joined(self.folder, &target.path)?);
            if !own {
                let translated = parts(self.folder).any(|name| name == "i18n");
                if translated {
                    return None;
                }
                found.extend(upward(self.folder).filter_map(|above| joined(above, &target.path)));
            }
            // GitHub shows a README of this folder on the page of the repository.
            if matches!(self.folder, ".github" | ".gitlab") {
                found.extend(joined("", &target.path));
            }
        }
        let included = self.included_from.as_ref();
        found.extend(included.and_then(|docs| joined(docs, &target.path)));
        Some(found)
    }

    /// Return the page most likely meant when `target`, in a README, leads to `path`, which is not
    /// there: `LICENSE.md` for `LICENSE`.
    fn closest_page<F: Files>(
        &self,
        target: &Target,
        path: &str,
        around: &mut Repository<F>,
    ) -> Option<Closest> {
        let (folder, name) = split(path);
        let page = format!("{name}.md");
        let sure =
            self.shown_by == ShownBy::Readme && self.site.is_none() && self.included_from.is_none();
        let word = sure && target.end().is_none() && !target.path.ends_with('/');
        let there = !around.holds(folder, name) && around.holds(folder, &page);
        (word && there && !around.is_left_out(path, folder)).then(|| Closest::new(name, &page))
    }
}

/// What the paths a link may lead to lead to.
enum Found {
    /// These files and folders.
    Files(Vec<String>),
    /// None, and the name most likely meant, when there is one.
    Nothing(Option<Closest>),
    /// It cannot be told.
    Unknown,
}

/// The page whose links are checked.
struct Own<'a> {
    /// Its path.
    path: &'a str,
    /// Whether its anchors can be told.
    told: bool,
}

/// Check the links of `page`, at `path` in `around`, that lead to a file.
pub(super) fn check<F: Files>(
    page: &Page,
    path: &str,
    around: &mut Repository<F>,
    report: &mut Report,
) {
    let runs = |id: Id| report.checks.runs(id, page.flavor);
    let anchors = runs(Id::LinkAnchor);
    let others = runs(Id::LinkFile) || runs(Id::FolderLink);
    if !(others || anchors) || is_elsewhere(path) {
        return;
    }
    let site = page.flavor.site.as_ref();
    if WIKI.iter().any(|name| around.holds("", name))
        || site.is_some_and(|site| site.files.leaves_out(path))
        || page.is_template()
    {
        return;
    }
    let origin = Origin::of(page, path, around);
    // The anchors of the page itself are those of the text given, not of the file.
    let told = report.reads_whole_page() && !page.is_open();
    let own = Own { path, told };
    for link in &page.links {
        let kind = matches!(link.kind, LinkKind::Image | LinkKind::Text | LinkKind::Tag);
        if !kind || page.holds_jinja(link.span.clone()) {
            continue;
        }
        let Some(target) = Target::of(&link.address) else {
            continue;
        };
        // `items[0](value)` is no link.
        let before = page.source.text[..link.span.start].chars().next_back();
        if target.end().is_none() && before.is_some_and(char::is_alphanumeric) {
            continue;
        }
        let Some(candidates) = origin.candidates(&target, link) else {
            continue;
        };
        if let Some(closest) = origin.closest_page(&target, &candidates[0], around) {
            missing(link, &target, &candidates[0], Some(&closest), report);
            continue;
        }
        match look(&candidates, page, around) {
            Found::Files(found) => {
                folders::link(link, path, &found, report);
                // Another generator may insert a text in a page, or make anchors of its own.
                let told = page.flavor.site.is_some() || origin.shown_by != ShownBy::Generator;
                if anchors && told && link.kind != LinkKind::Image {
                    anchor(page, &own, link, &target, &found, around, report);
                }
            }
            Found::Nothing(closest) => {
                missing(link, &target, &candidates[0], closest.as_ref(), report);
            }
            Found::Unknown => {}
        }
    }
}

/// The alerts of GitHub and GitLab.
const ALERTS: [&str; 5] = ["CAUTION", "IMPORTANT", "NOTE", "TIP", "WARNING"];

/// Check that `page`, at `path` in `around`, has no admonition of MkDocs when only GitHub or GitLab
/// shows it: it is a README, or a page at the root of the repository. Any other page may be one of
/// a site whose settings are elsewhere.
pub(super) fn admonitions<F: Files>(
    page: &Page,
    path: &str,
    around: &mut Repository<F>,
    report: &mut Report,
) {
    let source = &page.source;
    let found: Vec<usize> = source
        .lines
        .windows(2)
        .filter(|pair| {
            let line = &page.visible[pair[0].clone()];
            let below = &source.text[pair[1].clone()];
            line.starts_with("!!!")
                && ADMONITION.is_match(line)
                && !is_blank(below)
                && indentation(below) >= 4
        })
        .map(|pair| pair[0].start)
        .collect();
    let flavor = page.flavor;
    if found.is_empty()
        || flavor.site.is_some()
        || flavor.may_be_on_a_site()
        || is_elsewhere(path)
        || page.is_template()
    {
        return;
    }
    let origin = Origin::of(page, path, around);
    let known = match origin.shown_by {
        ShownBy::Readme => !parts(origin.folder).any(|name| DOCS.contains(&name)),
        ShownBy::Forge => origin.folder.is_empty(),
        ShownBy::Site | ShownBy::Generator => false,
    };
    if !known || around.has_site_beside(split(path).0) {
        return;
    }
    for offset in found {
        let title = page.source.text[offset..].lines().next().unwrap_or("");
        let kind = title.trim_start_matches('!').split_whitespace().next();
        let kind = kind.unwrap_or("");
        let alert = kind.to_uppercase();
        let known = ALERTS.contains(&alert.as_str());
        report.add(
            Id::MarksShown,
            offset,
            format!("GitHub and GitLab show !!! {kind} as text"),
            format!(
                "write > [!{}] in its place, and start each line of its text with > and a space in \
                 place of the four spaces, the blank lines too",
                if known { &alert } else { "NOTE" }
            ),
        );
    }
}

/// Return what `candidates`, the paths a link of `page` may lead to, lead to in `around`.
fn look<F: Files>(candidates: &[String], page: &Page, around: &mut Repository<F>) -> Found {
    let mut files = Vec::new();
    let mut closest = None;
    for path in candidates {
        let look = match &page.flavor.site {
            Some(site) => around.look_on(site, path),
            None => around.look(path),
        };
        match look {
            Look::Found(path) => files.push(path),
            Look::Missing(name) => closest = closest.or(name),
            Look::Unknown => return Found::Unknown,
        }
    }
    if files.is_empty() {
        Found::Nothing(closest)
    } else {
        Found::Files(files)
    }
}

/// Report `link` to `target`, a file that is not at `path`.
fn missing(
    link: &Link,
    target: &Target,
    path: &str,
    closest: Option<&Closest>,
    report: &mut Report,
) {
    let start = link.span.start;
    let look_alike = look_alike::in_path(&target.path);
    if let Some(letter) =
        look_alike.filter(|_| report.checks.runs(Id::LookAlike, report.page.flavor))
    {
        let (message, fix) = letter.described();
        report.add(Id::LookAlike, start, message, fix);
        return;
    }
    let what = if target.end().is_some() {
        "file"
    } else {
        "file or folder"
    };
    report.add(
        Id::LinkFile,
        start,
        format!("the repository has no {what} {path}"),
        target.fix(closest),
    );
}

/// Check that one at least of the pages `found`, which `link` to `target` of `page` leads to, has
/// its anchor.
fn anchor<F: Files>(
    page: &Page,
    own: &Own,
    link: &Link,
    target: &Target,
    found: &[String],
    around: &mut Repository<F>,
    report: &mut Report,
) {
    if target.anchor.is_empty() || !found.iter().all(|path| is_page(path)) {
        return;
    }
    let mut closest = None;
    for found in found {
        let anchors = if found == own.path {
            own.told.then(|| page.anchors())
        } else {
            around.anchors(found)
        };
        let Some(anchors) = anchors else {
            return;
        };
        if anchors.holds(&target.anchor, page.flavor.site.is_some()) {
            return;
        }
        closest = closest.or_else(|| anchors.closest(&target.anchor).map(str::to_owned));
    }
    let (written, found) = (&target.written, &found[0]);
    report.add(
        Id::LinkAnchor,
        link.span.start,
        format!("no heading of {found} has the anchor #{}", target.anchor),
        closest.map_or_else(
            || format!("write the anchor of a heading of {found}, or {written} alone"),
            |closest| format!("write {written}#{closest}"),
        ),
    );
}

/// Return whether the page at `path` may be shown elsewhere than where it is.
fn is_elsewhere(path: &str) -> bool {
    let (folder, name) = split(path);
    let name = name.to_ascii_lowercase();
    path.contains(['{', '}'])
        || name.starts_with('_')
        || OTHER_PAGES.contains(&name.as_str())
        || parts(split(folder).0).any(|name| TESTS.contains(&name.to_ascii_lowercase().as_str()))
        || parts(folder).any(|name| {
            name.starts_with('_') || ELSEWHERE.contains(&name.to_ascii_lowercase().as_str())
        })
}

/// Return whether `path`, with no end such as `.md`, is written as a path is, and not as a word: in
/// several parts, or all in capitals as `LICENSE`.
fn is_name(path: &str) -> bool {
    path.contains('/')
        || (path.contains(|letter: char| letter.is_ascii_uppercase())
            && !path.contains(|letter: char| letter.is_ascii_lowercase()))
}
