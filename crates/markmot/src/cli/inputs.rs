//! The pages a run reads, each with the settings of its folder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{env, fs};

use super::config::{Layout, Layouts};
use super::output::warn;
use super::pages;

/// The path standing for the standard input.
const STANDARD_INPUT: &str = "-";

/// A page read.
pub(super) struct Input<'a> {
    /// Its path.
    pub(super) path: &'a Path,
    /// Its text.
    pub(super) text: String,
    /// Its settings and its flavor.
    pub(super) layout: Layout,
    /// Where it is, `None` for the standard input.
    pub(super) place: Option<Place<'a>>,
}

/// Where a page is.
pub(super) struct Place<'a> {
    /// The page, links followed.
    pub(super) page: PathBuf,
    /// The path of the command line it was found under.
    pub(super) named: &'a Path,
    /// The folder that path names or is in, links followed.
    pub(super) folder: PathBuf,
}

/// Return whether `paths` name the standard input, which takes no other path beside it.
pub(super) fn are_standard_input(paths: &[PathBuf]) -> Result<bool, String> {
    let named = paths.iter().any(|path| path.as_os_str() == STANDARD_INPUT);
    if named && paths.len() > 1 {
        return Err(format!("{STANDARD_INPUT} takes no other path beside it"));
    }
    Ok(named)
}

/// Return the page of the standard input. Its settings and its flavor are those of a page of the
/// current folder.
pub(super) fn standard(mut layouts: Layouts) -> Result<Input<'static>, String> {
    let name = "<stdin>";
    let text = pages::read_standard_input().map_err(|error| format!("{name}: {error}"))?;
    let folder = env::current_dir().map_err(|error| format!("current folder: {error}"))?;
    let folder =
        pages::folder_named(&folder).map_err(|error| format!("current folder: {error}"))?;
    let layout = layouts
        .of(&folder, &folder)
        .map_err(|broken| broken.to_string())?;
    Ok(Input {
        path: Path::new(name),
        text,
        layout,
        place: None,
    })
}

/// Give `treat` each page under `paths`, once even when several of them lead to it, and return the
/// count of those that could not be read. A page or a folder that cannot be read, and a settings
/// file that is wrong, once, are reported, and the other pages go on.
pub(super) fn each(
    paths: &[PathBuf],
    mut layouts: Layouts,
    mut treat: impl FnMut(&Input) -> Result<(), String>,
) -> Result<usize, String> {
    let mut failed = 0;
    let mut reported = HashSet::new();
    // The pages read, links followed.
    let mut seen = HashSet::new();
    for named in paths {
        let found = pages::under(named);
        for (path, error) in &found.unread {
            warn(&format!("{}: {error}", path.display()));
            failed += 1;
        }
        for path in &found.pages {
            let resolved = fs::canonicalize(path);
            if resolved.as_ref().is_ok_and(|page| seen.contains(page)) {
                continue;
            }
            let read = resolved
                .and_then(|page| Ok((pages::read(path)?, page, pages::folder_named(named)?)));
            let (text, page, folder) = match read {
                Ok(read) => read,
                Err(error) => {
                    warn(&format!("{}: {error}", path.display()));
                    failed += 1;
                    continue;
                }
            };
            let layout = layouts.of(pages::folder_of(&page), &folder);
            seen.insert(page.clone());
            match layout {
                Ok(layout) => treat(&Input {
                    path,
                    text,
                    layout,
                    place: Some(Place {
                        page,
                        named,
                        folder,
                    }),
                })?,
                Err(broken) => {
                    if !reported.contains(&broken) {
                        warn(&broken.to_string());
                        reported.insert(broken);
                    }
                    failed += 1;
                }
            }
        }
    }
    Ok(failed)
}
