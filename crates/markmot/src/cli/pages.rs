//! The files the command reads.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::paths;

/// The folders a walk leaves out: version control, dependencies, build output, and the templates of
/// GitHub and GitLab, whose issues and merge requests show each line break of a paragraph.
const SKIPPED: [&str; 7] = [
    ".git",
    ".github",
    ".gitlab",
    ".venv",
    "node_modules",
    "target",
    "venv",
];
/// The bytes a file holds at most.
pub(crate) const LIMIT: u64 = 16 << 20;

/// What a walk found.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// The pages, sorted.
    pub(crate) pages: Vec<PathBuf>,
    /// The paths that could not be read, each with its error.
    pub(crate) unread: Vec<(PathBuf, io::Error)>,
}

/// Return the pages under `path`, or `path` itself when it is no folder. The walk follows no link,
/// to a folder or to a file, enters no `SKIPPED` folder, and goes on past what it cannot read.
pub(crate) fn under(path: &Path) -> Found {
    let mut found = Found::default();
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            found.pages.push(path.to_path_buf());
            return found;
        }
        Err(error) => {
            found.unread.push((path.to_path_buf(), error));
            return found;
        }
    }
    let mut folders = vec![path.to_path_buf()];
    while let Some(folder) = folders.pop() {
        if let Err(error) = read_folder(&folder, &mut folders, &mut found.pages) {
            found.unread.push((folder, error));
        }
    }
    found.pages.sort();
    found
}

/// Add the folders of `folder` a walk enters to `folders`, and its pages to `pages`.
fn read_folder(
    folder: &Path,
    folders: &mut Vec<PathBuf>,
    pages: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            if !is_skipped(&entry.file_name()) {
                folders.push(path);
            }
        } else if kind.is_file() && is_page(&path) {
            pages.push(path);
        }
    }
    Ok(())
}

/// Return whether a walk leaves out the folder `name`.
pub(crate) fn is_skipped(name: &OsStr) -> bool {
    SKIPPED.iter().any(|skipped| name == *skipped)
}

/// Return whether `path` has the extension of a page.
pub(crate) fn is_page(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| paths::is_page(&name.to_string_lossy()))
}

/// Return the root of the repository that holds `folder`, if there is one.
pub(crate) fn repository_of(folder: &Path) -> Option<&Path> {
    folder
        .ancestors()
        .find(|folder| folder.join(".git").exists())
}

/// Return the folder `path` names, its links followed: `path` itself, or the one of a page.
pub(crate) fn folder_named(path: &Path) -> io::Result<PathBuf> {
    let folder = fs::canonicalize(path)?;
    if folder.is_dir() {
        return Ok(folder);
    }
    Ok(folder_of(&folder).to_path_buf())
}

/// Return the folder of the page at `resolved`, a path without a link.
pub(crate) fn folder_of(resolved: &Path) -> &Path {
    resolved.parent().unwrap_or(resolved)
}

/// Return `path` as a message shows it, without the `\\?\` Windows puts before a resolved path.
/// A network path keeps it.
pub(crate) fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if cfg!(windows) && !rest.starts_with(r"UNC\") => rest.to_owned(),
        _ => text,
    }
}

/// Return the text of the regular file at `path`.
pub(crate) fn read(path: &Path) -> io::Result<String> {
    let irregular = || io::Error::new(io::ErrorKind::InvalidInput, "not a regular file");
    // To open a device can be enough to act on it.
    if !fs::metadata(path)?.is_file() {
        return Err(irregular());
    }
    let file = open(path)?;
    // The path may name another file by now.
    if !file.metadata()?.is_file() {
        return Err(irregular());
    }
    read_capped(file)
}

/// Return the file at `path` open for reading. A pipe nobody writes to opens at once: by default it
/// blocks whoever opens it.
fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        use rustix::fs::OFlags;

        options.custom_flags(OFlags::NONBLOCK.bits().cast_signed());
    }
    options.open(path)
}

/// Return the text of the standard input.
pub(crate) fn read_standard_input() -> io::Result<String> {
    read_capped(io::stdin().lock())
}

/// Return the text `source` holds, or an error past `LIMIT` bytes.
fn read_capped(source: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut limited = source.take(LIMIT + 1);
    limited.read_to_end(&mut bytes)?;
    if limited.limit() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!("over {} MiB", LIMIT >> 20),
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not UTF-8 text"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_shows_a_path_without_the_prefix_of_windows() {
        let drive = if cfg!(windows) {
            r"C:\docs\a.md"
        } else {
            r"\\?\C:\docs\a.md"
        };
        for (path, expected) in [
            ("docs/a.md", "docs/a.md"),
            (r"\\?\C:\docs\a.md", drive),
            (r"\\?\UNC\host\docs\a.md", r"\\?\UNC\host\docs\a.md"),
        ] {
            assert_eq!(shown(Path::new(path)), expected);
        }
    }
}
