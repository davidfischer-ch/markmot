//! The pages the menu of a site names, in the `nav` of its `mkdocs.yml`.

use std::sync::LazyLock;

use regex::Regex;

use super::Finding;
use super::catalog::{Check, Id};
use super::repository::{Files, Look, Repository, is_plain};
use crate::flavor::Site;
use crate::paths::{is_page, joined};
use crate::{jinja, yaml};

/// A comment that leaves checks out of its own line, or of the next one when it is alone.
static COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)#\s*markmot-ignore\s+(.+)$").expect("a valid pattern"));

/// Return the pages that the `nav` of `text`, the `mkdocs.yml` of `site`, names and that `around`
/// does not have.
pub(super) fn check<F: Files>(text: &str, site: &Site, around: &mut Repository<F>) -> Vec<Finding> {
    let Some(docs) = site.files.docs() else {
        return Vec::new();
    };
    // A folder that is not there may be made or fetched by the build, and a template is rendered in
    // another place.
    if jinja::holds_tag(text)
        || site.files.makes_pages()
        || !matches!(around.look(&docs), Look::Found(_))
    {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for entry in yaml::texts_under(text, "nav").unwrap_or_default() {
        let named = entry.text.as_str();
        if !is_page(named) || !is_plain(named) || named.starts_with('/') {
            continue;
        }
        let Some(path) = joined(&docs, named) else {
            continue;
        };
        let Look::Missing(closest) = around.look_on(site, &path) else {
            continue;
        };
        if is_ignored(&lines, entry.line) {
            continue;
        }
        let fix = closest
            .and_then(|closest| closest.within(named))
            .map_or_else(
                || "write the path of a page that exists, or delete the entry".to_owned(),
                |right| format!("write {right}"),
            );
        found.push(Finding {
            line: entry.line,
            column: entry.column,
            check: Id::NavPage.check(),
            message: format!("the menu names a page that does not exist, {path}"),
            fix,
        });
    }
    found
}

/// Return whether a comment on `line` of `lines`, counted from 1, or alone on the line above it,
/// leaves the check out.
fn is_ignored(lines: &[&str], line: usize) -> bool {
    let names = |line: &str| {
        COMMENT.captures(line).is_some_and(|captures| {
            captures[1]
                .split([' ', '\t', ','])
                .any(|name| Check::named(name).is_some_and(|check| check.id == Id::NavPage))
        })
    };
    let own = line.checked_sub(1).and_then(|index| lines.get(index));
    let above = line.checked_sub(2).and_then(|index| lines.get(index));
    own.is_some_and(|line| names(line))
        || above.is_some_and(|line| line.trim_start().starts_with('#') && names(line))
}
