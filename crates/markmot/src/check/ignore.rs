//! The comments that leave a check out: `<!-- markmot-ignore image-description -->` for the next
//! block, `<!-- markmot-ignore-page image-description -->` for the whole page.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;

use super::catalog::{Check, Id};

/// What to do about a comment that names no known check.
const NAME_ONE: &str = "write a name that markmot explain lists, such as \
                        <!-- markmot-ignore image-description -->";
/// A comment for markmot on a line of its own: what follows `markmot-ignore`, and the names.
static COMMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t>]*<!--[ \t]*markmot-ignore([\w-]*?)(?:[ \t]+(.*?))?[ \t]*-->[ \t]*$")
        .expect("a valid pattern")
});

/// A comment, whatever it says.
static ANY_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("a valid pattern"));

/// A comment for markmot that has no effect.
pub(super) struct Wrong {
    /// Where it starts.
    pub(super) offset: usize,
    /// What is wrong.
    pub(super) message: String,
    /// What to do about it.
    pub(super) fix: &'static str,
}

/// What the comments of a page leave out.
#[derive(Default)]
pub(super) struct Ignored {
    /// The checks left out of the whole page.
    everywhere: BTreeSet<Id>,
    /// The lines each check is left out of, by their indexes.
    lines: BTreeMap<Id, Vec<RangeInclusive<usize>>>,
    /// The comments that have no effect.
    pub(super) wrong: Vec<Wrong>,
}

impl Ignored {
    /// Put the lines in order, for `leaves_out`.
    pub(super) fn sort(&mut self) {
        for lines in self.lines.values_mut() {
            lines.sort_by_key(|range| *range.start());
            let mut merged: Vec<RangeInclusive<usize>> = Vec::with_capacity(lines.len());
            for range in lines.drain(..) {
                match merged.last_mut() {
                    Some(last) if range.start() <= last.end() => {
                        *last = *last.start()..=*last.end().max(range.end());
                    }
                    _ => merged.push(range),
                }
            }
            *lines = merged;
        }
    }

    /// Return whether the check `id` is left out of the line of index `line`.
    pub(super) fn leaves_out(&self, id: Id, line: usize) -> bool {
        self.everywhere.contains(&id)
            || self.lines.get(&id).is_some_and(|lines| {
                let above = lines.partition_point(|range| *range.start() <= line);
                above > 0 && lines[above - 1].contains(&line)
            })
    }
}

/// The checks the comments read last leave out of the next block.
#[derive(Default)]
pub(super) struct Pending(Vec<Id>);

impl Pending {
    /// Read a block of the page on the lines `lines`, the raw HTML `html` at `offset` if it is one:
    /// give it the comments above it, unless it holds comments alone, and read its own.
    pub(super) fn read(
        &mut self,
        html: Option<&str>,
        offset: usize,
        lines: RangeInclusive<usize>,
        ignored: &mut Ignored,
    ) {
        let comments: Vec<_> = html
            .filter(|html| html.contains("markmot-ignore"))
            .map(|html| COMMENT.captures_iter(html).collect())
            .unwrap_or_default();
        let alone = html.is_some_and(|html| {
            html.starts_with("<!--") && ANY_COMMENT.replace_all(html, "").trim().is_empty()
        });
        if !alone {
            for id in self.0.drain(..) {
                ignored.lines.entry(id).or_default().push(lines.clone());
            }
        }
        for comment in comments {
            let whole = comment.get(0).expect("group 0 is the whole match");
            let offset = offset + whole.start();
            let mut names = comment
                .get(2)
                .map_or("", |names| names.as_str())
                .split([' ', '\t', ','])
                .filter(|name| !name.is_empty())
                .peekable();
            let page = match &comment[1] {
                "" => false,
                "-page" => true,
                other => {
                    ignored.wrong.push(Wrong {
                        offset,
                        message: format!("markmot has no comment markmot-ignore{other}"),
                        fix: "write markmot-ignore or markmot-ignore-page",
                    });
                    continue;
                }
            };
            if names.peek().is_none() {
                ignored.wrong.push(Wrong {
                    offset,
                    message: "the comment names no check".to_owned(),
                    fix: NAME_ONE,
                });
            }
            for name in names {
                match Check::named(name) {
                    Some(check) if page => {
                        ignored.everywhere.insert(check.id);
                    }
                    Some(check) => self.0.push(check.id),
                    None => ignored.wrong.push(Wrong {
                        offset,
                        message: format!("no check is named {name}"),
                        fix: NAME_ONE,
                    }),
                }
            }
        }
    }
}
