//! The files of the repositories, as `markmot check`, `markmot hook` and `markmot server` read them
//! for the links between the pages.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::config::{Choices, Layout, Layouts};
use super::pages;
use crate::check::caught;
use crate::{Checks, Files, Finding, Flavor, Repository, check};

/// The repositories of a run, by their roots.
#[derive(Debug, Default)]
pub(super) struct Repositories(HashMap<PathBuf, Repository<Disk>>);

impl Repositories {
    /// Return the mistakes of the page at `page`, a path without a link, that holds `text`, or the
    /// message of the panic that stops its check. Only the page is checked, without its links to
    /// files, when it has no path, or is not under the root of `layout`.
    pub(super) fn check(
        &mut self,
        page: Option<&Path>,
        text: &str,
        layout: &Layout,
    ) -> Result<Vec<Finding>, String> {
        let Some(path) = page.and_then(|page| within(&layout.root, page)) else {
            return caught(|| check(text, &layout.checks, &layout.flavor));
        };
        let repository = self.at(&layout.root);
        caught(|| repository.check(&path, text, &layout.checks, &layout.flavor))
    }

    /// Return the mistakes of the menu of a site, the `mkdocs.yml` that holds `text`, in the
    /// repository at `root`, or the message of the panic that stops its check.
    pub(super) fn check_site(
        &mut self,
        root: &Path,
        text: &str,
        checks: &Checks,
        flavor: &Flavor,
    ) -> Result<Vec<Finding>, String> {
        let repository = self.at(root);
        caught(|| repository.check_site(text, checks, flavor))
    }

    /// Return the repository at `root`.
    fn at(&mut self, root: &Path) -> &mut Repository<Disk> {
        self.0
            .entry(root.to_path_buf())
            .or_insert_with(|| Repository::new(Disk::new(root)))
    }
}

/// The files under a folder. What a link leads to out of that folder is not read.
#[derive(Debug)]
struct Disk {
    /// The folder, links followed.
    root: PathBuf,
    /// The flavor of each folder.
    layouts: Layouts,
    /// The folder where git keeps what its worktrees share.
    git: PathBuf,
    /// Whether git leaves some files of the repository out of the disk.
    sparse: bool,
}

impl Disk {
    /// Return the files under `root`, a path without a link.
    fn new(root: &Path) -> Self {
        let (own, shared) = git_folders(root);
        Self {
            root: root.to_path_buf(),
            layouts: Layouts::in_folder(Some(root.to_path_buf()), Choices::default()),
            sparse: is_sparse(&own, &shared),
            git: shared,
        }
    }

    /// Return the path `path` leads to, links followed, `None` when it leads out of the folder. A
    /// worktree has its `.git/info` in the repository it comes from.
    fn resolved(&self, path: &str) -> Option<PathBuf> {
        if let Some(info) = path.strip_prefix(".git/info") {
            return Some(self.git.join("info").join(info.trim_start_matches('/')));
        }
        let resolved = fs::canonicalize(self.root.join(path)).ok()?;
        resolved.starts_with(&self.root).then_some(resolved)
    }
}

impl Files for Disk {
    fn names(&mut self, folder: &str) -> Option<Vec<String>> {
        if self.sparse {
            return None;
        }
        let mut names = Vec::new();
        for entry in fs::read_dir(self.resolved(folder)?).ok()? {
            names.push(entry.ok()?.file_name().to_string_lossy().into_owned());
        }
        Some(names)
    }

    fn text(&mut self, path: &str) -> Option<String> {
        pages::read(&self.resolved(path)?).ok()
    }

    fn flavor(&mut self, path: &str) -> Option<Flavor> {
        let page = self.resolved(path)?;
        let layout = self.layouts.of(pages::folder_of(&page), &self.root);
        layout.ok().map(|layout| layout.flavor)
    }
}

/// Return `path` from `root`, with `/` between its parts, `None` when it is not under it, or is no
/// text.
pub(super) fn within(root: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|part| part.as_os_str().to_str())
        .collect();
    Some(parts?.join("/"))
}

/// Return the folder where git keeps its files for the repository at `root`, and the one where it
/// keeps those its worktrees share.
fn git_folders(root: &Path) -> (PathBuf, PathBuf) {
    let own = root.join(".git");
    // In a worktree and in a submodule, `.git` is a file that names the folder.
    let own = pages::read(&own)
        .ok()
        .and_then(|text| Some(root.join(text.strip_prefix("gitdir:")?.trim())))
        .unwrap_or(own);
    let shared = pages::read(&own.join("commondir"));
    let shared = shared.map_or_else(|_| own.clone(), |folder| own.join(folder.trim()));
    (own, shared)
}

/// Return whether the repository whose files are in `own` and `shared` is a sparse checkout, as its
/// git settings have it.
fn is_sparse(own: &Path, shared: &Path) -> bool {
    [shared.join("config"), own.join("config.worktree")]
        .iter()
        .filter_map(|path| pages::read(path).ok())
        .any(|text| {
            let text = text.to_ascii_lowercase().replace([' ', '\t'], "");
            text.lines()
                .filter_map(|line| line.strip_prefix("sparsecheckout"))
                .any(|value| {
                    value.is_empty()
                        || ["=true", "=yes", "=on", "=1"]
                            .iter()
                            .any(|yes| value.starts_with(yes))
                })
        })
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn only_a_regular_file_is_read() {
        let mut devices = Disk::new(Path::new("/dev"));
        assert!(devices.names("").unwrap().contains(&"null".to_owned()));
        assert_eq!(devices.text("null"), None);
        let name = format!("markmot-disk-{}", std::process::id());
        let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        fs::create_dir(&root).unwrap();
        let made = Command::new("mkfifo").arg(root.join("pipe.md")).status();
        let text = Disk::new(&root).text("pipe.md");
        fs::remove_dir_all(&root).unwrap();
        assert!(made.unwrap().success());
        assert_eq!(text, None);
    }

    #[test]
    fn nothing_is_read_outside_the_root() {
        let name = format!("markmot-outside-{}", std::process::id());
        let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        fs::create_dir_all(root.join("one")).unwrap();
        fs::create_dir_all(root.join("two")).unwrap();
        fs::copy("Cargo.toml", root.join("two/a.md")).unwrap();
        std::os::unix::fs::symlink("../two", root.join("one/folder")).unwrap();
        std::os::unix::fs::symlink("../two/a.md", root.join("one/a.md")).unwrap();
        let mut disk = Disk::new(&root.join("one"));
        let texts = ["a.md", "folder/a.md", "../two/a.md"].map(|path| disk.text(path));
        let names = ["folder", "../two", ".."].map(|folder| disk.names(folder));
        let flavors = ["a.md", "../two/a.md"].map(|path| disk.flavor(path).is_some());
        let whole = Disk::new(&root).text("one/a.md");
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(texts, [None, None, None]);
        assert_eq!(names, [None, None, None]);
        assert_eq!(flavors, [false, false]);
        assert!(whole.is_some());
    }
}
