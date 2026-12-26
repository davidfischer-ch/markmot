//! The address of a page, as the editor writes it, and the file it names.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// Return the path of the file `uri` names, `None` for a page that has none: one never saved, or
/// one the editor does not read from the disk.
pub(super) fn path_of(uri: &str) -> Option<PathBuf> {
    let scheme = uri.get(..5)?;
    if !scheme.eq_ignore_ascii_case("file:") {
        return None;
    }
    let rest = &uri[5..];
    let (host, path) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find('/')?),
        None => ("", rest),
    };
    let mut path = decoded(path);
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        if !cfg!(windows) {
            return None;
        }
        path.splice(..0, format!("//{host}").into_bytes());
    }
    Some(native(path)?.into()).filter(|path: &PathBuf| path.is_absolute())
}

/// Return the path of the page at `path`, links followed. What does not exist yet is kept as it is:
/// the page may be saved later.
pub(super) fn resolved(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|above| {
            let found = fs::canonicalize(above).ok()?;
            let below = path.strip_prefix(above).ok()?;
            Some(if below.as_os_str().is_empty() {
                found
            } else {
                found.join(below)
            })
        })
        .unwrap_or_else(|| path.to_path_buf())
}

/// Return the bytes `text` stands for, each `%` and two digits being one byte.
fn decoded(text: &str) -> Vec<u8> {
    let mut rest = text.as_bytes();
    let mut bytes = Vec::with_capacity(rest.len());
    while let [first, others @ ..] = rest {
        let digit = |index: usize| {
            let digit = char::from(*others.get(index)?).to_digit(16)?;
            u8::try_from(digit).ok()
        };
        if *first == b'%'
            && let (Some(high), Some(low)) = (digit(0), digit(1))
        {
            bytes.push(16 * high + low);
            rest = &others[2..];
        } else {
            bytes.push(*first);
            rest = others;
        }
    }
    bytes
}

/// Return the path `bytes` hold: any bytes but on Windows, where they are text.
#[cfg(unix)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "other systems do not take every path"
)]
fn native(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt as _;

    Some(OsString::from_vec(bytes))
}

/// Return the path `bytes` hold: any bytes but on Windows, where they are text.
#[cfg(not(unix))]
fn native(bytes: Vec<u8>) -> Option<OsString> {
    let path = String::from_utf8(bytes).ok()?;
    Some(if cfg!(windows) {
        with_drive(&path).into()
    } else {
        path.into()
    })
}

/// Return the path of Windows `path` stands for: `/c:/docs` is `c:\docs`.
#[cfg(any(test, not(unix)))]
fn with_drive(path: &str) -> String {
    let drive = path
        .strip_prefix('/')
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'));
    drive.unwrap_or(path).replace('/', "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn an_address_names_a_file_whatever_its_characters() {
        for (uri, expected) in [
            ("file:///docs/a.md", Some("/docs/a.md")),
            ("FILE:///docs/a.md", Some("/docs/a.md")),
            ("file://localhost/docs/a.md", Some("/docs/a.md")),
            ("file:/docs/a.md", Some("/docs/a.md")),
            (
                "file:///my%20docs/%C3%A9t%c3%a9%23.md",
                Some("/my docs/été#.md"),
            ),
            ("file:///docs/été.md", Some("/docs/été.md")),
            ("file:///docs/100%.md", Some("/docs/100%.md")),
            ("file:///docs/%zz%4", Some("/docs/%zz%4")),
            ("file:///", Some("/")),
            ("file://host/docs/a.md", None),
            ("file://host", None),
            ("file:docs/a.md", None),
            ("untitled:Untitled-1", None),
            ("git:/docs/a.md", None),
            ("été", None),
            ("", None),
        ] {
            assert_eq!(path_of(uri), expected.map(PathBuf::from), "{uri}");
        }
    }

    #[test]
    fn a_drive_of_windows_starts_its_path() {
        for (uri, expected) in [
            ("/c%3A/my%20docs/a.md", r"c:\my docs\a.md"),
            ("/C:/docs/%C3%A9.md", r"C:\docs\é.md"),
            ("//host/docs/a.md", r"\\host\docs\a.md"),
        ] {
            let path = String::from_utf8(decoded(uri)).unwrap();
            assert_eq!(with_drive(&path), expected);
        }
    }

    #[test]
    fn a_page_not_saved_yet_is_in_the_folder_that_exists() {
        let folder = fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/../src/new/a.md");
        assert_eq!(resolved(&page), folder.join("src/new/a.md"));
        assert_eq!(
            resolved(Path::new(env!("CARGO_MANIFEST_DIR"))),
            folder.as_path()
        );
    }
}
