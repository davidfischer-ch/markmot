//! The one write of the command over a page, whole or not at all.

use std::fs::{self, File, Metadata, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// What became of a page.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// It holds the new text.
    Replaced,
    /// It no longer held the text read from it, and was left alone.
    Overtaken,
}

/// Replace the page at `path`, which held `before` when it was read, by `after`. The page holds its
/// former text or `after` whole at any time, a failure or a kill included, and keeps its owner, its
/// group and its permissions. A link stays one, its target replaced. A page the user may not write,
/// one whose owner or group the user may not give, and one with several hard links, which would
/// part, are errors.
///
/// The page is compared with `before` right before the rename: a change made after that comparison,
/// in the time of one rename, is lost.
pub(crate) fn replace(path: &Path, before: &str, after: &str) -> io::Result<Outcome> {
    let target = fs::canonicalize(path)?;
    // Opened for writing, never written: the rename alone would replace a read-only page.
    let page = OpenOptions::new().write(true).open(&target)?;
    let metadata = page.metadata()?;
    drop(page);
    refuse_hard_links(&metadata)?;
    let temporary = temporary_beside(&target);
    let outcome = write_new(&temporary, &metadata, after).and_then(|()| {
        if fs::read(&target)? != before.as_bytes() {
            return Ok(Outcome::Overtaken);
        }
        fs::rename(&temporary, &target)?;
        Ok(Outcome::Replaced)
    });
    if !matches!(outcome, Ok(Outcome::Replaced)) {
        // The outcome returned is the write's own, whatever the removal gives.
        let _ = fs::remove_file(&temporary);
    }
    outcome
}

/// Return an error when the page of `metadata` has several hard links.
fn refuse_hard_links(metadata: &Metadata) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() > 1 {
            return Err(io::Error::other(
                "a page with several hard links, which a new file would part",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = metadata;
    Ok(())
}

/// Write `text` to a new file at `path`, flushed to the disk, with the owner, the group and the
/// permissions of the page of `metadata`, which it has before it holds any text.
fn write_new(path: &Path, metadata: &Metadata, text: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // Never readable by more people than the page, whose text it holds.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        give(&file, metadata.uid(), metadata.gid())?;
    }
    // Last: a change of owner clears some of them.
    file.set_permissions(metadata.permissions())?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Give `file` to the user `owner` and to `group`, unless it is theirs.
#[cfg(unix)]
fn give(file: &File, owner: u32, group: u32) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, fchown};

    let metadata = file.metadata()?;
    let owner = Some(owner).filter(|&owner| owner != metadata.uid());
    let group = Some(group).filter(|&group| group != metadata.gid());
    if owner.is_none() && group.is_none() {
        return Ok(());
    }
    fchown(file, owner, group).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("its owner and its group cannot be kept: {error}"),
        )
    })
}

/// Return a path in the folder of `target` for a temporary file, its name random: two runs writing
/// one page never share it.
fn temporary_beside(target: &Path) -> PathBuf {
    let random = RandomState::new().build_hasher().finish();
    target.with_file_name(format!(".markmot-{random:016x}.tmp"))
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "the tests write their own pages")]
mod tests {
    use super::*;

    /// Return an empty folder for the test `name`.
    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("markmot-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Return the names `folder` holds, sorted, and remove it.
    fn take_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        fs::remove_dir_all(folder).unwrap();
        names
    }

    #[test]
    fn a_page_changed_since_it_was_read_is_left_alone() {
        let folder = folder("overtaken");
        let page = folder.join("page.md");
        fs::write(&page, "newer").unwrap();
        assert_eq!(
            replace(&page, "before", "after").unwrap(),
            Outcome::Overtaken
        );
        assert_eq!(fs::read_to_string(&page).unwrap(), "newer");
        assert_eq!(take_names(&folder), ["page.md"]);
    }

    #[test]
    fn a_page_that_is_gone_is_an_error_and_is_not_created() {
        let folder = folder("gone");
        let error = replace(&folder.join("page.md"), "before", "after").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(take_names(&folder), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_page_keeps_its_permissions() {
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;

        let folder = folder("permissions");
        let page = folder.join("page.md");
        for mode in [0o600, 0o666, 0o755] {
            fs::write(&page, "before").unwrap();
            fs::set_permissions(&page, Permissions::from_mode(mode)).unwrap();
            assert_eq!(
                replace(&page, "before", "after").unwrap(),
                Outcome::Replaced
            );
            let written = fs::metadata(&page).unwrap().permissions().mode();
            assert_eq!(written & 0o7777, mode);
            assert_eq!(fs::read_to_string(&page).unwrap(), "after");
        }
        assert_eq!(take_names(&folder), ["page.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_the_user_cannot_give_away_is_an_error() {
        let folder = folder("owner");
        let file = File::create(folder.join("page.md")).unwrap();
        // The administrator gives any file to anyone.
        if let Err(error) = give(&file, u32::MAX - 7, u32::MAX - 7) {
            assert!(error.to_string().contains("owner"), "{error}");
        }
        assert_eq!(take_names(&folder), ["page.md"]);
    }

    /// The folder's own group is the user's first: a page of another of the user's groups keeps
    /// that one.
    #[cfg(unix)]
    #[test]
    fn a_replaced_page_keeps_its_group() {
        use std::os::unix::fs::{MetadataExt, chown};

        let folder = folder("group");
        let page = folder.join("page.md");
        fs::write(&page, "before").unwrap();
        let own = fs::metadata(&page).unwrap().gid();
        let groups = std::process::Command::new("id").arg("-G").output().unwrap();
        let other = String::from_utf8(groups.stdout)
            .unwrap()
            .split_whitespace()
            .filter_map(|group| group.parse().ok())
            .find(|&group: &u32| group != own);
        if let Some(group) = other {
            chown(&page, None, Some(group)).unwrap();
            assert_eq!(
                replace(&page, "before", "after").unwrap(),
                Outcome::Replaced
            );
            assert_eq!(fs::metadata(&page).unwrap().gid(), group);
        }
        assert_eq!(take_names(&folder), ["page.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_one_and_its_target_is_replaced() {
        use std::os::unix::fs::symlink;

        let folder = folder("link");
        fs::write(folder.join("page.md"), "before").unwrap();
        let link = folder.join("link.md");
        symlink("page.md", &link).unwrap();
        assert_eq!(
            replace(&link, "before", "after").unwrap(),
            Outcome::Replaced
        );
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("page.md"));
        assert_eq!(fs::read_to_string(folder.join("page.md")).unwrap(), "after");
        assert_eq!(take_names(&folder), ["link.md", "page.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_page_is_an_error_and_stays_as_it_is() {
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;

        let folder = folder("read-only");
        let page = folder.join("page.md");
        fs::write(&page, "before").unwrap();
        fs::set_permissions(&page, Permissions::from_mode(0o444)).unwrap();
        let error = replace(&page, "before", "after").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&page).unwrap(), "before");
        assert_eq!(take_names(&folder), ["page.md"]);
    }
}
