//! The settings and the flavor of a page, from the files above it.
//!
//! Each file is searched from the page's folder up, the root of the repository (the folder holding
//! `.git`) the last one read. Outside a repository, the settings are searched up to the current
//! folder when it holds the page, else up to the folder named on the command line, and `mkdocs.yml`
//! in every folder above the page: it sets how the page is read. A file is read once, and only when
//! it is a regular file, under the last folder of its search when there is one. No error quotes a
//! line of one.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::{env, fmt, fs};

use clap::Args;
use serde::Deserialize;
use toml::{Spanned, Value};

use super::{disk, pages};
use crate::flavor::SITE_FILES;
use crate::{
    BYTE_ORDER_MARK, Bullet, Check, Checks, Flavor, HeadingGap, LineWidth, SettingError, Settings,
    SiteConfig, SiteError, UnknownCheck, WrongSetting,
};

/// The file holding settings alone.
const OWN_FILE: &str = "markmot.toml";
/// The file holding settings under `[tool.markmot]`.
const PYTHON_FILE: &str = "pyproject.toml";
/// The files a `mkdocs.yml` inherits from at most, one through the other.
const MAX_INHERITED: usize = 10;

/// The settings a file or the command line gives, `None` for one it leaves out.
#[derive(Args, Clone, Copy, Debug, Default)]
pub(crate) struct Choices {
    /// Maximum length of a line, or false to keep the line breaks as typed [default: 100].
    #[arg(long, value_name = "WIDTH")]
    line_width: Option<LineWidth>,
    /// Bullet of the lists, * or - [default: *].
    #[arg(long, value_name = "MARKER", allow_hyphen_values = true)]
    bullet: Option<Bullet>,
    /// Blank lines before a heading of level 1 or 2: 1 or 2 [default: 2].
    #[arg(long, value_name = "COUNT")]
    blank_lines_before_heading: Option<HeadingGap>,
}

impl Choices {
    /// Return `settings` with each setting `self` gives in place of its own.
    pub(crate) fn over(self, settings: Settings) -> Settings {
        Settings {
            line_width: self.line_width.unwrap_or(settings.line_width),
            bullet: self.bullet.unwrap_or(settings.bullet),
            blank_lines_before_heading: self
                .blank_lines_before_heading
                .unwrap_or(settings.blank_lines_before_heading),
        }
    }
}

/// The settings of a file, as TOML holds them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Table {
    /// A number, or `false`.
    line_width: Option<Spanned<Value>>,
    /// A string.
    bullet: Option<Spanned<Value>>,
    /// A number.
    blank_lines_before_heading: Option<Spanned<Value>>,
    /// `[check]`.
    check: Option<CheckTable>,
}

/// The checks a settings file turns on and off, by their names or their codes, and the settings of
/// those that need some, by their names.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct CheckTable {
    /// Those turned on.
    #[serde(default)]
    enable: Vec<Spanned<String>>,
    /// Those turned off.
    #[serde(default)]
    disable: Vec<Spanned<String>>,
    /// `[check.html-element]`.
    html_element: Option<HtmlElement>,
    /// `[check.page-headings]`.
    page_headings: Option<PageHeadings>,
    /// `[check.name-spelling]`.
    name_spelling: Option<NameSpelling>,
    /// `[check.word-forbidden]`.
    word_forbidden: Option<WordForbidden>,
    /// `[check.folder-link]`.
    folder_link: Option<FolderLink>,
}

/// The settings of `html-element`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HtmlElement {
    /// The elements that raw HTML may have.
    allow: Spanned<Vec<Spanned<String>>>,
}

/// The settings of `page-headings`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageHeadings {
    /// The headings of each folder or page.
    paths: BTreeMap<Spanned<String>, Vec<Spanned<String>>>,
}

/// The settings of `name-spelling`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NameSpelling {
    /// The names, with their capitals.
    names: Spanned<Vec<Spanned<String>>>,
}

/// The settings of `word-forbidden`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WordForbidden {
    /// The words to avoid.
    words: Spanned<Vec<Spanned<String>>>,
}

/// The settings of `folder-link`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderLink {
    /// The folders whose pages do not link to each other.
    folders: Spanned<Vec<Spanned<String>>>,
}

/// A `pyproject.toml`, the tables of other tools left out.
#[derive(Debug, Deserialize)]
struct Project {
    /// `[tool]`.
    tool: Option<Tool>,
}

/// The `[tool]` table of a `pyproject.toml`.
#[derive(Debug, Deserialize)]
struct Tool {
    /// `[tool.markmot]`.
    markmot: Option<Table>,
}

/// A settings file that cannot be used.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Broken {
    /// Its path.
    path: PathBuf,
    /// The line that is wrong, counted from 1, when one is known.
    line: Option<usize>,
    /// What is wrong.
    reason: String,
}

impl Broken {
    /// Return the error of the file at `path`, wrong for `reason` as a whole.
    fn whole(path: &Path, reason: impl fmt::Display) -> Self {
        Self {
            path: path.to_path_buf(),
            line: None,
            reason: reason.to_string(),
        }
    }

    /// Return the error of the file at `path` holding `text`, wrong for `reason` at `offset`.
    fn at(path: &Path, text: &str, offset: Option<usize>, reason: impl fmt::Display) -> Self {
        let line = offset
            .and_then(|offset| text.get(..offset))
            .map(|above| above.matches('\n').count() + 1);
        Self {
            line,
            ..Self::whole(path, reason)
        }
    }

    /// Return the error of the site configuration at `path`.
    fn site(path: &Path, error: &SiteError) -> Self {
        Self {
            line: error.line(),
            ..Self::whole(path, error)
        }
    }
}

impl fmt::Display for Broken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&pages::shown(&self.path))?;
        if let Some(line) = self.line {
            write!(formatter, ":{line}")?;
        }
        write!(formatter, ": {}", self.reason)
    }
}

/// What the pages of a folder are formatted and checked with.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    /// The settings of the formatter.
    pub(crate) settings: Settings,
    /// The checks to run.
    pub(crate) checks: Checks,
    /// How the pages are read.
    pub(crate) flavor: Flavor,
    /// The folder the links of the pages do not leave: the root of the repository, or the last
    /// folder searched without one.
    pub(crate) root: PathBuf,
    /// The site the pages are part of.
    pub(crate) site: Option<Place>,
}

/// Where a site is, links followed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    /// Its `mkdocs.yml`.
    pub(crate) file: PathBuf,
    /// The folder of its pages.
    pub(crate) pages: PathBuf,
}

/// What a settings file gives.
#[derive(Clone, Debug, Default)]
struct Given {
    /// The settings of the formatter.
    choices: Choices,
    /// The checks to run.
    checks: Checks,
    /// The folder its file was found in.
    folder: PathBuf,
}

/// What a site file gives.
#[derive(Clone, Debug)]
struct Site {
    /// How it reads its pages.
    flavor: Flavor,
    /// Where it is.
    place: Place,
    /// The folder its file was found in.
    folder: PathBuf,
}

/// The settings and the flavors of the folders of a run, each file read once.
#[derive(Debug)]
pub(crate) struct Layouts {
    /// The settings of the command line.
    choices: Choices,
    /// The current folder, `None` when it is gone.
    current: Option<PathBuf>,
    /// What the settings file of each folder gives.
    settings: Read<Given>,
    /// What the site file of each folder gives.
    sites: Read<Site>,
}

/// What a file gives, `None` where there is none, by the folder it is in and the last folder the
/// search that read it goes up to, `None` for a search through every folder above.
type Read<T> = HashMap<(PathBuf, Option<PathBuf>), Result<Option<T>, Broken>>;

impl Layouts {
    /// Return the layouts of a run, `choices` taking precedence over any file.
    pub(crate) fn new(choices: Choices) -> Self {
        Self {
            current: env::current_dir().and_then(fs::canonicalize).ok(),
            ..Self::in_folder(None, choices)
        }
    }

    /// Return the layouts of a run that takes `current`, a path without a link, as the current
    /// folder, `choices` taking precedence over any file.
    pub(crate) fn in_folder(current: Option<PathBuf>, choices: Choices) -> Self {
        Self {
            choices,
            current,
            settings: Read::new(),
            sites: Read::new(),
        }
    }

    /// Return the settings and the flavor of the pages of `folder`, found under the folder `named`
    /// on the command line: the settings of the nearest `markmot.toml`, or `pyproject.toml` with a
    /// `[tool.markmot]` table, the first one read before the second in one folder, and the flavor
    /// the nearest `mkdocs.yml` sets, as a page outside the site when the folder of its pages does
    /// not hold them; the defaults without them.
    pub(crate) fn of(&mut self, folder: &Path, named: &Path) -> Result<Layout, Broken> {
        let repository = pages::repository_of(folder);
        let current = self
            .current
            .as_deref()
            .filter(|current| folder.starts_with(current));
        let top = repository.or(current).unwrap_or(named);
        let given = nearest(&mut self.settings, folder, Some(top), given_in)?;
        let site = nearest(&mut self.sites, folder, repository, site_in)?;
        let given = given.unwrap_or_default();
        let mut root = top;
        let (mut flavor, mut place) = (Flavor::default(), None);
        if let Some(site) = &site {
            // Outside a repository, the site may be above the last folder searched.
            if root.starts_with(&site.folder) {
                root = &site.folder;
            }
            flavor = site.flavor.clone();
            if is_part_of_another(&mut self.sites, &site.folder, repository) {
                flavor = flavor.inside_another_site();
            }
            if let Some(folder) = disk::within(root, &site.folder) {
                flavor = flavor.in_folder(&folder);
            }
            if folder.starts_with(&site.place.pages) {
                place = Some(site.place.clone());
            } else {
                flavor = flavor.outside_site();
            }
        }
        // The settings are in a folder above the page: a page with a path has one of text there.
        let holding = disk::within(root, &given.folder).unwrap_or_default();
        Ok(Layout {
            settings: self.choices.over(given.choices.over(Settings::default())),
            checks: given.checks.in_folder(&holding),
            flavor,
            root: root.to_path_buf(),
            site: place,
        })
    }
}

/// Return what `read` gives in the nearest folder from `folder` up to `top`, or up to the root of
/// the file system without one, taken from `found`, or added to it.
fn nearest<T: Clone>(
    found: &mut Read<T>,
    folder: &Path,
    top: Option<&Path>,
    read: impl Fn(&Path, Option<&Path>) -> Result<Option<T>, Broken>,
) -> Result<Option<T>, Broken> {
    for folder in folder.ancestors() {
        let own = found
            .entry((folder.to_path_buf(), top.map(Path::to_path_buf)))
            .or_insert_with(|| read(folder, top));
        if !matches!(own, Ok(None)) {
            return own.clone();
        }
        if top == Some(folder) {
            break;
        }
    }
    Ok(None)
}

/// Return whether a site above the one of `folder`, in `repository`, may take it in: one with a
/// plugin that may make pages, or whose file is wrong. Keep the sites read in `sites`.
fn is_part_of_another(sites: &mut Read<Site>, folder: &Path, repository: Option<&Path>) -> bool {
    let mut folders = folder
        .ancestors()
        .take_while(|above| repository.is_none_or(|top| above.starts_with(top)))
        .skip(1);
    folders.any(|above| match nearest(sites, above, repository, site_in) {
        Ok(site) => {
            let site = site.and_then(|site| site.flavor.site);
            site.is_some_and(|site| site.files.makes_pages())
        }
        Err(_) => true,
    })
}

/// Return the settings a file of `folder` gives, searched up to `top`.
fn given_in(folder: &Path, top: Option<&Path>) -> Result<Option<Given>, Broken> {
    let path = folder.join(OWN_FILE);
    if let Some((_, text)) = read_if_any(&path, top)? {
        let table = toml::from_str(&text).map_err(|error| wrong_toml(&path, &text, &error))?;
        return given_by(table, &path, &text).map(Some);
    }
    let path = folder.join(PYTHON_FILE);
    let Some((_, text)) = read_if_any(&path, top)? else {
        return Ok(None);
    };
    let project: Project =
        toml::from_str(&text).map_err(|error| wrong_toml(&path, &text, &error))?;
    project
        .tool
        .and_then(|tool| tool.markmot)
        .map(|table| given_by(table, &path, &text))
        .transpose()
}

/// Return the checks that `text`, a `markmot.toml`, turns on, off and sets.
#[cfg(test)]
pub(crate) fn checks_in(text: &str) -> Checks {
    let path = Path::new(OWN_FILE);
    given_by(toml::from_str(text).unwrap(), path, text)
        .unwrap()
        .checks
}

/// Return the error of the file at `path`, whose `text` TOML reads up to `error`.
fn wrong_toml(path: &Path, text: &str, error: &toml::de::Error) -> Broken {
    let offset = error.span().map(|span| span.start);
    Broken::at(path, text, offset, error.message())
}

/// Return the settings `table` gives, read from the file at `path` holding `text`.
fn given_by(table: Table, path: &Path, text: &str) -> Result<Given, Broken> {
    // A width written as a string keeps its quotes, which no width has.
    let written = |value: &Value| value.to_string();
    let marker = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned)
    };
    let choices = Choices {
        line_width: setting(table.line_width, written, path, text)?,
        bullet: setting(table.bullet, marker, path, text)?,
        blank_lines_before_heading: setting(table.blank_lines_before_heading, written, path, text)?,
    };
    let checks = table
        .check
        .map(|table| checks_of(&table, path, text))
        .transpose()?
        .unwrap_or_default();
    Ok(Given {
        choices,
        checks,
        folder: pages::folder_of(path).to_path_buf(),
    })
}

/// Return the checks `table` turns on and off, read from the file at `path` holding `text`.
fn checks_of(table: &CheckTable, path: &Path, text: &str) -> Result<Checks, Broken> {
    let CheckTable {
        enable, disable, ..
    } = table;
    let named = |name: &Spanned<String>| Check::named(name.get_ref());
    let unknown = |error: &UnknownCheck| format!("{error}; markmot explain lists the checks");
    let mut checks = settings_of(table).map_err(|wrong| {
        let offset = Some(wrong.offset);
        Broken::at(path, text, offset, wrong.error)
    })?;
    for name in enable {
        checks = checks
            .enable(name.get_ref())
            .map_err(|error| wrong_check(name, unknown(&error), path, text))?;
        if let Some(check) = named(name).filter(|check| !checks.has_settings_of(check)) {
            let name_of = check.name;
            let reason = format!("{name_of} needs settings; markmot explain {name_of} shows them");
            return Err(wrong_check(name, reason, path, text));
        }
    }
    for name in disable {
        if enable.iter().any(|enabled| named(enabled) == named(name)) {
            let reason = format!("{} is both enabled and disabled", name.get_ref());
            return Err(wrong_check(name, reason, path, text));
        }
        checks = checks
            .disable(name.get_ref())
            .map_err(|error| wrong_check(name, unknown(&error), path, text))?;
    }
    Ok(checks)
}

/// A setting that a check does not take, and its place in the file.
struct Misplaced {
    /// Where it is.
    offset: usize,
    /// What is wrong.
    error: WrongSetting,
}

/// Return the texts of `list`.
fn texts(list: &[Spanned<String>]) -> Vec<&str> {
    list.iter().map(|text| text.get_ref().as_str()).collect()
}

/// Return the checks with the settings that `table` gives to those that need some.
fn settings_of(table: &CheckTable) -> Result<Checks, Misplaced> {
    // The place of an error is that of the wrong value of `list`, or `whole` for all of it.
    let at = |whole: usize, list: &[Spanned<String>], error: WrongSetting| Misplaced {
        offset: error
            .index()
            .map_or(whole, |index| list[index].span().start),
        error,
    };
    let of =
        |list: &Spanned<Vec<Spanned<String>>>, error| at(list.span().start, list.get_ref(), error);
    let mut checks = Checks::default();
    if let Some(HtmlElement { allow }) = &table.html_element {
        checks = checks
            .allow_elements(&texts(allow.get_ref()))
            .map_err(|error| of(allow, error))?;
    }
    let paths = table.page_headings.iter().flat_map(|table| &table.paths);
    let mut paths: Vec<_> = paths.collect();
    paths.sort_by_key(|(place, _)| place.span().start);
    for (place, headings) in paths {
        checks = checks
            .require_headings(place.get_ref(), &texts(headings))
            .map_err(|error| at(place.span().start, headings, error))?;
    }
    if let Some(NameSpelling { names }) = &table.name_spelling {
        checks = checks
            .spell_names(&texts(names.get_ref()))
            .map_err(|error| of(names, error))?;
    }
    if let Some(WordForbidden { words }) = &table.word_forbidden {
        checks = checks
            .forbid_words(&texts(words.get_ref()))
            .map_err(|error| of(words, error))?;
    }
    if let Some(FolderLink { folders }) = &table.folder_link {
        checks = checks
            .keep_apart(&texts(folders.get_ref()))
            .map_err(|error| of(folders, error))?;
    }
    Ok(checks)
}

/// Return the error of `name`, wrong for `reason` in the file at `path` holding `text`.
fn wrong_check(
    name: &Spanned<String>,
    reason: impl fmt::Display,
    path: &Path,
    text: &str,
) -> Broken {
    Broken::at(path, text, Some(name.span().start), reason)
}

/// Return the setting `value` gives, as `write` has it, read from the file at `path` holding
/// `text`.
fn setting<T: std::str::FromStr<Err = SettingError>>(
    value: Option<Spanned<Value>>,
    write: impl Fn(&Value) -> String,
    path: &Path,
    text: &str,
) -> Result<Option<T>, Broken> {
    value
        .map(|value| {
            write(value.get_ref())
                .parse()
                .map_err(|error| Broken::at(path, text, Some(value.span().start), error))
        })
        .transpose()
}

/// Return what the site file of `folder` gives, what it inherits read under `top`, or anywhere
/// without one. Where the folder of the pages cannot be told, every page is one of the site.
fn site_in(folder: &Path, top: Option<&Path>) -> Result<Option<Site>, Broken> {
    for name in SITE_FILES {
        let path = folder.join(name);
        let Some((resolved, text)) = read_if_any(&path, top)? else {
            continue;
        };
        let config = SiteConfig::parse(&text).map_err(|error| Broken::site(&path, &error))?;
        let config = inherited(config, &path, resolved.clone(), top)?;
        let pages = config
            .docs_dir()
            .map_or_else(|| folder.to_path_buf(), |pages| beside(&path, pages));
        let flavor = config
            .flavor()
            .map_err(|error| Broken::site(&path, &error))?;
        return Ok(Some(Site {
            flavor,
            place: Place {
                file: resolved,
                pages: fs::canonicalize(&pages).unwrap_or(pages),
            },
            folder: folder.to_path_buf(),
        }));
    }
    Ok(None)
}

/// Return `config`, of the file at `path` that is the one at `resolved`, over the files it inherits
/// from, one through the other, all under `top` when there is one.
fn inherited(
    config: SiteConfig,
    path: &Path,
    resolved: PathBuf,
    top: Option<&Path>,
) -> Result<SiteConfig, Broken> {
    let mut configs = vec![config];
    // The path of the last file as it was opened, and the ones the files read are at, links
    // followed.
    let mut opened = path.to_path_buf();
    let mut read = vec![resolved];
    while let Some(parent) = configs[configs.len() - 1]
        .parent()
        .map_err(|error| Broken::site(path, &error))?
    {
        opened = beside(&opened, parent);
        if read.len() > MAX_INHERITED {
            let reason = format!("INHERIT over {MAX_INHERITED} levels");
            return Err(Broken::whole(path, reason));
        }
        let found = read_if_any(&opened, top)
            .map_err(|broken| Broken::whole(path, format!("INHERIT: {}", broken.reason)))?;
        let Some((resolved, text)) = found else {
            return Err(Broken::whole(path, "INHERIT names no file"));
        };
        if read.contains(&resolved) {
            return Err(Broken::whole(path, "INHERIT makes a cycle"));
        }
        configs.push(SiteConfig::parse(&text).map_err(|error| Broken::site(&resolved, &error))?);
        read.push(resolved);
    }
    let mut configs = configs.into_iter().rev();
    let root = configs.next().expect("the configuration given is one");
    Ok(configs.fold(root, |parent, child| child.over(parent)))
}

/// Return the path `relative` gives from the folder of the file at `path`, as MkDocs joins the two:
/// a `..` leaves the folder named before it, a link included, wherever that link leads.
fn beside(path: &Path, relative: &str) -> PathBuf {
    let mut joined = PathBuf::new();
    for component in path.with_file_name(relative).components() {
        match component {
            Component::ParentDir => {
                joined.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                joined.push(component);
            }
        }
    }
    joined
}

/// Return the text of the settings file at `path`, without its byte order mark, and the path its
/// links lead to, `None` when there is none. One that leads out of `top`, when there is one, to
/// nothing, or to no regular file is an error.
fn read_if_any(path: &Path, top: Option<&Path>) -> Result<Option<(PathBuf, String)>, Broken> {
    let resolved = match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return if path.is_symlink() {
                Err(Broken::whole(path, "a link to a file that does not exist"))
            } else {
                Ok(None)
            };
        }
        Err(error) => return Err(Broken::whole(path, error)),
    };
    if let Some(top) = top.filter(|top| !resolved.starts_with(top)) {
        let reason = if top.join(".git").exists() {
            "a link to a file outside the repository".to_owned()
        } else {
            let folder = pages::shown(top);
            format!("a link to a file outside {folder}, the last folder searched")
        };
        return Err(Broken::whole(path, reason));
    }
    let text = pages::read(&resolved).map_err(|error| Broken::whole(path, error))?;
    let text = text
        .strip_prefix(BYTE_ORDER_MARK)
        .map(str::to_owned)
        .unwrap_or(text);
    Ok(Some((resolved, text)))
}
