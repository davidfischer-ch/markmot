//! What the settings ask of a page by its place: the headings it must have, the folders its links
//! do not lead to.

use super::Report;
use super::anchors::without_attributes;
use super::catalog::Id;
use super::page::{Heading, Link, LinkKind, Page};
use super::settings::{Required, is_same_text};
use super::source::HIDDEN;
use crate::paths::is_page;

/// Check that `page`, at `path`, has the headings its place asks for, in their order.
pub(super) fn headings(page: &Page, path: &str, report: &mut Report) {
    let checks = report.checks;
    if !checks.runs(Id::PageHeadings, page.flavor) || !report.reads_whole_page() {
        return;
    }
    let required = checks.settings.headings_of(path);
    // A tag may give a heading, or bring some in.
    let hidden = |text: &str| text.contains(char::from(HIDDEN));
    if required.is_empty()
        || page.is_open()
        || page.headings.iter().any(|heading| hidden(&heading.text))
    {
        return;
    }
    // The last heading found in its place, and what it was.
    let mut last: Option<(usize, &Required)> = None;
    for wanted in required {
        let named =
            |heading: &&Heading| is_same_text(without_attributes(&heading.text), &wanted.text);
        let mut same = page.headings.iter().filter(named);
        let mut right = same.clone().filter(|heading| heading.level == wanted.level);
        let first = right.clone().next();
        if let Some(found) =
            right.find(|heading| last.is_none_or(|(last, _)| heading.offset > last))
        {
            last = Some((found.offset, wanted));
        } else if let (Some(found), Some((_, above))) = (first, last) {
            report.add(
                Id::PageHeadings,
                found.offset,
                format!("\"{wanted}\" must be below \"{above}\""),
                format!("move this section below \"{above}\""),
            );
        } else if let Some(found) = same.next() {
            report.add(
                Id::PageHeadings,
                found.offset,
                format!(
                    "this heading has level {}, and must be \"{wanted}\"",
                    found.level
                ),
                format!("write {wanted}"),
            );
        } else {
            let place = last.map_or("to the page".to_owned(), |(_, above)| {
                format!("below \"{above}\"")
            });
            report.add(
                Id::PageHeadings,
                0,
                format!("the page has no heading \"{wanted}\""),
                format!("add this heading {place}, and write its section"),
            );
        }
    }
}

/// Check that `link`, of the page at `path`, does not lead to another folder of those to keep
/// apart, `found` being the files it may lead to.
pub(super) fn link(link: &Link, path: &str, found: &[String], report: &mut Report) {
    let checks = report.checks;
    if link.kind == LinkKind::Image || !checks.runs(Id::FolderLink, report.page.flavor) {
        return;
    }
    let Some(own) = checks.settings.apart_of(path) else {
        return;
    };
    // The file of an image or of an example may be shared.
    let other = |file: &String| {
        let folder = checks.settings.apart_of(file)?;
        (is_page(file) && folder != own).then_some(folder)
    };
    let others: Option<Vec<String>> = found.iter().map(other).collect();
    if let Some(other) = others.and_then(|others| others.into_iter().next()) {
        report.add(
            Id::FolderLink,
            link.span.start,
            format!("this link leads to {other}, and the pages of {own} must not link there"),
            format!("link to a page of {own}, or delete the link"),
        );
    }
}
