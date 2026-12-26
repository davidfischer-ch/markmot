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
/// group, its permissions and its extended attributes, on Linux its access control list among them.
/// A link stays one, its target replaced. A page the user may not write, one whose owner, group or
/// attributes the user may not give, and one with several hard links, which would part, are errors.
///
/// The page is compared with `before` right before the rename: a change made after that comparison,
/// in the time of one rename, is lost.
pub(crate) fn replace(path: &Path, before: &str, after: &str) -> io::Result<Outcome> {
    replace_resolved(&fs::canonicalize(path)?, before, after)
}

/// Replace the page at `target`, a path without a link, as `replace` does. A path that leads
/// elsewhere by now, one of its folders swapped for a link, is an error.
pub(crate) fn replace_resolved(target: &Path, before: &str, after: &str) -> io::Result<Outcome> {
    leads_to_itself(target)?;
    // Opened for writing, never written: the rename alone would replace a read-only page.
    let page = OpenOptions::new().write(true).open(target)?;
    let metadata = page.metadata()?;
    refuse_hard_links(&metadata)?;
    let temporary = temporary_beside(target);
    let outcome = write_new(&temporary, &page, &metadata, after).and_then(|()| {
        // Once the new file is known to be in the folder of `target`, a folder swapped later on holds
        // no file of that name, and the rename fails.
        leads_to_itself(&temporary)?;
        if fs::read(target)? != before.as_bytes() {
            return Ok(Outcome::Overtaken);
        }
        fs::rename(&temporary, target)?;
        Ok(Outcome::Replaced)
    });
    if !matches!(outcome, Ok(Outcome::Replaced)) {
        // The outcome returned is the write's own, whatever the removal gives.
        let _ = fs::remove_file(&temporary);
    }
    outcome
}

/// Return an error when `path`, once resolved, is another one.
fn leads_to_itself(path: &Path) -> io::Result<()> {
    if fs::canonicalize(path)? == path {
        return Ok(());
    }
    Err(io::Error::other("a link on its path now leads elsewhere"))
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

/// Write `text` to a new file at `path`, flushed to the disk, with the owner, the group, the
/// extended attributes and the permissions of `page`, of `metadata`, which it has before it holds
/// any text. The permissions come last: until its access control list is that of the page, the file
/// is its owner's alone.
fn write_new(path: &Path, page: &File, metadata: &Metadata, text: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // Never open to more people than the page, whose text it holds.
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
    // Both after the owner, a change of which clears some of them.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    super::attributes::copy(page, &file)?;
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    let _ = page;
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
    #[cfg(target_os = "linux")]
    use crate::cli::attributes::{self, ACCESS_LIST};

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

    /// The entries of an access control list as Linux holds them, those of the owner, of the user
    /// `named`, of the group and of the others, under a mask, each with its permissions.
    #[cfg(target_os = "linux")]
    fn access_list(named: u32) -> Vec<u8> {
        let none = u32::MAX;
        let entries: [(u16, u16, u32); 5] = [
            (0x01, 6, none),
            (0x02, 4, named),
            (0x04, 0, none),
            (0x10, 4, none),
            (0x20, 0, none),
        ];
        let mut list = 2_u32.to_le_bytes().to_vec();
        for (kind, permissions, id) in entries {
            list.extend(kind.to_le_bytes());
            list.extend(permissions.to_le_bytes());
            list.extend(id.to_le_bytes());
        }
        list
    }

    /// Give the file at `path` the attribute `name`, and return whether its file system takes it.
    #[cfg(target_os = "linux")]
    fn set_attribute(path: &Path, name: &str, value: &[u8]) -> bool {
        use rustix::fs::{XattrFlags, setxattr};

        match setxattr(path, name, value, XattrFlags::empty()) {
            Err(rustix::io::Errno::NOTSUP) => false,
            set => {
                set.unwrap();
                true
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_replaced_page_keeps_its_attributes_and_its_access_control_list() {
        let folder = folder("attributes");
        let page = folder.join("page.md");
        fs::write(&page, "before").unwrap();
        let list = access_list(12_345);
        let supported = set_attribute(&page, "user.note", b"kept")
            && set_attribute(&page, "system.posix_acl_access", &list);
        if supported {
            let mode = fs::metadata(&page).unwrap().permissions();
            assert_eq!(
                replace(&page, "before", "after").unwrap(),
                Outcome::Replaced
            );
            let written = File::open(&page).unwrap();
            assert_eq!(attributes::value(&written, c"user.note").unwrap(), b"kept");
            assert_eq!(attributes::value(&written, ACCESS_LIST).unwrap(), list);
            assert_eq!(written.metadata().unwrap().permissions(), mode);
        }
        assert_eq!(take_names(&folder), ["page.md"]);
    }

    /// The states between these calls last too little to be seen: the order is read from the
    /// source.
    #[test]
    fn a_new_file_opens_to_others_once_its_access_is_that_of_the_page() {
        let source = include_str!("replace.rs");
        let calls = [
            "give(&file, metadata.uid(), metadata.gid())?;",
            "super::attributes::copy(page, &file)?;",
            "file.set_permissions(metadata.permissions())?;",
            "file.write_all(text.as_bytes())?;",
        ];
        let places = calls.map(|call| source.find(call).unwrap());
        assert!(places.is_sorted(), "{places:?}");
    }

    /// The folder gives the user 12345 every new file to read, and the page was closed to them.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_replaced_page_takes_no_access_control_list_from_its_folder() {
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;

        let folder = folder("folder-list");
        let page = folder.join("page.md");
        fs::write(&page, "before").unwrap();
        fs::set_permissions(&page, Permissions::from_mode(0o640)).unwrap();
        if set_attribute(&folder, "system.posix_acl_default", &access_list(12_345)) {
            assert_eq!(
                replace(&page, "before", "after").unwrap(),
                Outcome::Replaced
            );
            let written = File::open(&page).unwrap();
            assert!(attributes::value(&written, ACCESS_LIST).is_err());
            let mode = written.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o7777, 0o640);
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
    fn a_page_whose_folder_became_a_link_is_left_alone() {
        use std::os::unix::fs::symlink;

        let folder = fs::canonicalize(folder("swapped")).unwrap();
        let outside = folder.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("page.md"), "before").unwrap();
        symlink(&outside, folder.join("docs")).unwrap();
        let page = folder.join("docs/page.md");
        assert!(replace_resolved(&page, "before", "after").is_err());
        assert_eq!(fs::read_to_string(&page).unwrap(), "before");
        assert_eq!(take_names(&outside), ["page.md"]);
        assert_eq!(take_names(&folder), ["docs"]);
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
