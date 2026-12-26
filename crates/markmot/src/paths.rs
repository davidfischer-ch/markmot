//! Paths from the root of a repository, `/` between their parts whatever the system: the root is
//! the empty one.

/// Return the path `relative` gives from `folder`, `None` when it leaves the repository.
pub(crate) fn joined(folder: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = parts(folder).collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Return whether the file `path` has the extension of a page.
pub(crate) fn is_page(path: &str) -> bool {
    let end = split(path).1.rsplit_once('.');
    end.is_some_and(|(stem, end)| !stem.is_empty() && matches!(end, "md" | "markdown"))
}

/// Return the parts of `path`.
pub(crate) fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|part| !part.is_empty())
}

/// Return the folder holding `path` and its last part.
pub(crate) fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Return the path of `path` from `folder`, `None` when that folder does not hold it.
pub(crate) fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    if folder.is_empty() {
        return Some(path);
    }
    let rest = path.strip_prefix(folder)?;
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix('/')
}

/// Return `folder` and each folder above it, the root last.
pub(crate) fn upward(folder: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(folder), |folder| {
        (!folder.is_empty()).then(|| split(folder).0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_joined_unless_it_leaves_the_repository() {
        for (folder, relative, expected) in [
            ("docs/a", "../b.md", Some("docs/b.md")),
            ("", "./a//b/", Some("a/b")),
            ("docs", "..", Some("")),
            ("docs", "../../a", None),
            ("docs", "../../docs/a", None),
        ] {
            assert_eq!(joined(folder, relative).as_deref(), expected, "{relative}");
        }
        assert_eq!(inside("docs/a", "docs"), Some("a"));
        assert_eq!(inside("docs-old/a", "docs"), None);
        assert!(upward("a/b").eq(["a/b", "a", ""]));
    }
}
