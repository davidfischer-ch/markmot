//! The comment that leaves a mistake out, and where it goes.

use std::collections::HashSet;

use super::text::{content, lines};
use crate::blocks::{ADMONITION, front_matter_end, indentation, is_table_separator};
use crate::cli::config::Layout;
use crate::verify::{Renderer, Text, lift};
use crate::{BYTE_ORDER_MARK, Finding};

/// What `comrak` writes for a comment.
const OMITTED: &str = "<!-- raw HTML omitted -->\n";

/// A text to insert in a page.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Insertion {
    /// The offset in the page.
    pub(super) offset: usize,
    /// The text.
    pub(super) text: String,
}

impl Insertion {
    /// Return `page` with the text inserted.
    fn applied(&self, page: &str) -> String {
        let (above, below) = page.split_at(self.offset);
        [above, &self.text, below].concat()
    }
}

/// Return the comment that leaves `finding` out of the page `text`, whose mistakes are `findings`,
/// or `None` when no place is found for it. `find` returns the mistakes of a text.
///
/// The comment is offered only when the page with it has the same mistakes but this one, and those
/// of the same check in the same block, and renders the same.
pub(super) fn comment(
    text: &str,
    finding: &Finding,
    findings: &[Finding],
    layout: &Layout,
    mut find: impl FnMut(&str) -> Option<Vec<Finding>>,
) -> Option<Insertion> {
    let lines = lines(text);
    let own = finding.line - 1;
    lines.get(own)?;
    let front = front_matter(&lines);
    if own < front {
        return None;
    }
    let body = lines[..front].iter().map(|line| line.len()).sum();
    let ending = lines
        .first()
        .map(|line| &line[content(line).len()..])
        .filter(|ending| !ending.is_empty())
        .unwrap_or("\n");
    let places = [
        own,
        part_start(&lines, own),
        block_start(&lines, own),
        list_start(&lines, own),
    ]
    .map(|place| place.max(front));
    let is_new = |&(index, place): &(usize, usize)| !places[..index].contains(&place);
    let mut places = places.into_iter().enumerate().filter(is_new);
    places.find_map(|(_, place)| {
        if parts_a_whole(&lines, place) {
            return None;
        }
        let line = lines.get(place)?;
        let mark = line
            .strip_prefix(BYTE_ORDER_MARK)
            .map_or(0, |_| BYTE_ORDER_MARK.len_utf8());
        let prefix = &line[mark..][..prefix(&line[mark..])];
        let insertion = Insertion {
            offset: lines[..place].iter().map(|line| line.len()).sum::<usize>() + mark,
            text: format!(
                "{prefix}<!-- markmot-ignore {} -->{ending}{}{ending}",
                finding.check.name,
                prefix.trim_end(),
            ),
        };
        let page = insertion.applied(text);
        let works = leaves_out(finding, findings, &find(&page)?, place)
            && differs_by_a_comment(
                &rendered(&text[body..], layout),
                &rendered(&page[body..], layout),
            );
        works.then_some(insertion)
    })
}

/// Return the length of the spaces and the quote marks `line` starts with.
fn prefix(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t', '>']).len()
}

/// Return whether `line` holds nothing, quote marks aside.
fn is_blank(line: &str) -> bool {
    prefix(line) == content(line).len()
}

/// Return the count of the lines of the front matter `lines`, a page, open on.
fn front_matter(lines: &[&str]) -> usize {
    let Some((first, others)) = lines.split_first() else {
        return 0;
    };
    let first = first.strip_prefix(BYTE_ORDER_MARK).unwrap_or(first);
    let lines: Vec<&str> = [&[first], others].concat();
    front_matter_end(&lines).unwrap_or(0)
}

/// Return the first of the lines up to `own` that no blank line separates and that are not less
/// indented: in the body of a tab, the line below its title.
fn part_start(lines: &[&str], own: usize) -> usize {
    let depth = prefix(lines[own]);
    let is_out = |line: &&str| is_blank(line) || prefix(line) < depth;
    let above = lines[..own].iter().rposition(is_out);
    above.map_or(0, |out| out + 1)
}

/// Return the first of the lines up to `own` that no blank line separates.
fn block_start(lines: &[&str], own: usize) -> usize {
    let above = lines[..own].iter().rposition(|line| is_blank(line));
    above.map_or(0, |blank| blank + 1)
}

/// Return the first line of the list that holds the line `own`, `own` itself outside a list.
fn list_start(lines: &[&str], own: usize) -> usize {
    let mut start = own;
    for (index, line) in lines[..=own].iter().enumerate().rev() {
        if is_blank(line) {
            continue;
        }
        let is_item = is_item(line);
        if is_item {
            start = index;
        }
        if !is_item && !line.starts_with([' ', '\t']) {
            break;
        }
    }
    start
}

/// Return whether `line` starts an item of a list.
fn is_item(line: &str) -> bool {
    let line = &line[prefix(line)..];
    let marker = line.trim_start_matches(|character: char| character.is_ascii_digit());
    let is_marked = if marker.len() == line.len() {
        marker.starts_with(['*', '-', '+'])
    } else {
        marker.starts_with(['.', ')'])
    };
    is_marked && marker[1..].starts_with([' ', '\t', '\r', '\n'])
}

/// Return whether a comment above the line `place` parts two blocks that MkDocs reads together, or
/// a block and the line that is about it. No renderer of the crate reads them so.
fn parts_a_whole(lines: &[&str], place: usize) -> bool {
    let first = unquoted(lines[place]);
    let depth = indentation(first);
    // The block above, without what is inside it.
    let mut above = Vec::new();
    for line in lines[..place].iter().rev().map(|line| unquoted(line)) {
        if line.trim().is_empty() {
            if above.is_empty() {
                continue;
            }
            break;
        }
        match indentation(line) {
            inner if inner > depth => {}
            same if same == depth => above.push(line.trim()),
            _ => break,
        }
    }
    let mut below = lines[place..].iter().map(|line| unquoted(line).trim());
    let block: Vec<&str> = below.by_ref().take_while(|line| !line.is_empty()).collect();
    let next = below.find(|line| !line.is_empty()).unwrap_or_default();
    let first = first.trim();

    let is_tab = |line: &str| line.starts_with("===") && ADMONITION.is_match(line);
    let is_definition = |line: &str| line.starts_with(": ") || line.starts_with(":\t");
    let is_table = |lines: &[&str]| lines.iter().any(|line| is_table_separator(line));
    let above_has = |test: &dyn Fn(&str) -> bool| above.iter().any(|line| test(line));
    let is_term = is_definition(next) || block.iter().any(|line| is_definition(line));
    first.starts_with("///")
        || first.starts_with("{:")
        || is_definition(first)
        || (is_term && above_has(&is_definition))
        || (is_tab(first) && above_has(&is_tab))
        || (is_item(first) && above_has(&is_item))
        || (is_caption(first) && is_table(&above))
        || (is_table(&block) && above_has(&is_caption))
}

/// Return `line` without the quote marks it starts with, and the space after them.
fn unquoted(line: &str) -> &str {
    let line = line.strip_prefix(BYTE_ORDER_MARK).unwrap_or(line);
    let Some(mark) = line[..prefix(line)].rfind('>') else {
        return line;
    };
    let line = &line[mark + 1..];
    line.strip_prefix(' ').unwrap_or(line)
}

/// Return whether `line` is the caption of a table: `Table: …`, `Table 1: …`.
fn is_caption(line: &str) -> bool {
    line.split_once(':').is_some_and(|(label, _)| {
        let mut words = label.split_whitespace();
        words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("table"))
            && words.count() < 2
    })
}

/// Return whether `after`, the mistakes of the page once two lines are inserted above the line of
/// index `place`, are those `before` without `finding`. Others of the same check may be gone.
fn leaves_out(finding: &Finding, before: &[Finding], after: &[Finding], place: usize) -> bool {
    let key = |finding: &Finding, line: usize| (line, finding.column, finding.check.name);
    let known: HashSet<_> = before
        .iter()
        .map(|finding| key(finding, finding.line))
        .collect();
    let others = |findings: &[Finding]| {
        findings
            .iter()
            .filter(|other| other.check != finding.check)
            .count()
    };
    others(before) == others(after)
        && after.iter().all(|other| {
            let line = match other.line.checked_sub(place) {
                None | Some(0) => other.line,
                // The comment itself.
                Some(1 | 2) => return false,
                Some(_) => other.line - 2,
            };
            let other = key(other, line);
            other != key(finding, finding.line) && known.contains(&other)
        })
}

/// Return the HTML of the page `text` under each renderer, the body of each admonition after the
/// text around it.
fn rendered(text: &str, layout: &Layout) -> Vec<String> {
    let mut parts = Vec::new();
    let mut texts = vec![Text::of(text)];
    while let Some(text) = texts.pop() {
        let (outer, lifted) = lift(&text, layout.flavor.containers);
        parts.push(outer.lines.join("\n") + "\n");
        texts.extend(lifted.into_iter().map(|lifted| lifted.body));
    }
    let html = |renderer: Renderer| parts.iter().map(|part| renderer.html(part)).collect();
    Renderer::ALL.into_iter().map(html).collect()
}

/// Return whether each of `after` is the one of `before` with a comment more.
fn differs_by_a_comment(before: &[String], after: &[String]) -> bool {
    before.iter().zip(after).all(|(before, after)| {
        let same = |(left, right): &(u8, u8)| left == right;
        let above = before.bytes().zip(after.bytes()).take_while(same).count();
        let pairs = before.bytes().rev().zip(after.bytes().rev());
        let below = pairs.take_while(same).count();
        after.len() == before.len() + OMITTED.len()
            && above + below >= before.len()
            && after.matches(OMITTED).count() == before.matches(OMITTED).count() + 1
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Checks, Flavor, check};

    /// Return the page `text` once its last mistake is left out, `None` when no comment works.
    fn left_out(text: &str) -> Option<String> {
        left_out_with(text, Checks::default())
    }

    /// Return the same with the mistakes that `checks` finds.
    fn left_out_with(text: &str, checks: Checks) -> Option<String> {
        let layout = Layout {
            checks,
            ..Layout::default()
        };
        let find = |text: &str| check(text, &layout.checks, &layout.flavor);
        let findings = find(text);
        let finding = findings.last().unwrap();
        let insertion = comment(text, finding, &findings, &layout, |text| Some(find(text)))?;
        Some(insertion.applied(text))
    }

    #[test]
    fn the_comment_goes_above_the_block() {
        let comment = "<!-- markmot-ignore image-description -->";
        for (before, after) in [
            ("![](a.png)\n", "COMMENT\n\n![](a.png)\n"),
            ("a\n\nb\n![](a.png)\n", "a\n\nCOMMENT\n\nb\n![](a.png)\n"),
            ("# A\n![](a.png)", "# A\nCOMMENT\n\n![](a.png)"),
            (
                "a\r\n\r\n![](a.png)\r\n",
                "a\r\n\r\nCOMMENT\r\n\r\n![](a.png)\r\n",
            ),
            ("\u{feff}![](a.png)\n", "\u{feff}COMMENT\n\n![](a.png)\n"),
            (
                "> a\n>\n> ![](a.png)\n",
                "> a\n>\n> COMMENT\n>\n> ![](a.png)\n",
            ),
            (
                "* a\n\n    b\n\n    ![](a.png)\n",
                "* a\n\n    b\n\n    COMMENT\n\n    ![](a.png)\n",
            ),
            (
                "!!! note\n\n    a\n\n    ![](a.png)\n",
                "!!! note\n\n    a\n\n    COMMENT\n\n    ![](a.png)\n",
            ),
            (
                "| a |\n|---|\n| ![](b) |\n",
                "COMMENT\n\n| a |\n|---|\n| ![](b) |\n",
            ),
            (
                "---\ntitle: a\n---\n![](a)\n",
                "---\ntitle: a\n---\nCOMMENT\n\n![](a)\n",
            ),
            // Between two items, it would cut the list in two.
            (
                "* a\n* ![](a.png)\n* b\n",
                "COMMENT\n\n* a\n* ![](a.png)\n* b\n",
            ),
            (
                "a:\n\n1. b\n\n2. ![](a)\n",
                "a:\n\nCOMMENT\n\n1. b\n\n2. ![](a)\n",
            ),
            (
                "a:\n* b\n    * ![](a)\n",
                "a:\nCOMMENT\n\n* b\n    * ![](a)\n",
            ),
        ] {
            let after = after.replace("COMMENT", comment);
            assert_eq!(
                left_out(before).as_deref(),
                Some(after.as_str()),
                "{before:?}"
            );
        }
    }

    #[test]
    fn the_comment_goes_above_a_definition() {
        let comment = "<!-- markmot-ignore definition-unused -->";
        for (before, after) in [
            (
                "a [b]\n\n[b]: c\n[d]: e\n",
                "a [b]\n\n[b]: c\nCOMMENT\n\n[d]: e\n",
            ),
            ("a\n\n[d]:\n  e\n\nf\n", "a\n\nCOMMENT\n\n[d]:\n  e\n\nf\n"),
            ("> a\n>\n> [d]: e\n", "> a\n>\n> COMMENT\n>\n> [d]: e\n"),
        ] {
            let checks = Checks::default().enable("definition-unused").unwrap();
            let after = after.replace("COMMENT", comment);
            assert_eq!(left_out_with(before, checks), Some(after), "{before:?}");
        }
    }

    #[test]
    fn the_comment_goes_below_the_front_matter() {
        let comment = "<!-- markmot-ignore image-description -->";
        for mark in ["", "\u{feff}"] {
            for front in [
                "+++\ntitle = 'a'\n+++\n",
                "---\ntitle: a\n---\n",
                ";;;\n{}\n;;;\n",
            ] {
                for blank in ["", "\n"] {
                    let page = left_out(&format!("{mark}{front}{blank}b\n![](a.png)\n"));
                    let expected = format!("{mark}{front}{blank}{comment}\n\nb\n![](a.png)\n");
                    assert_eq!(page, Some(expected), "{front}");
                }
            }
        }
    }

    #[test]
    fn the_comment_goes_inside_the_block_that_holds_the_mistake() {
        for (before, after) in [
            (
                "=== \"A\"\n\n    x\n\n=== \"B\"\n    a\n    ![](a)\n",
                "=== \"A\"\n\n    x\n\n=== \"B\"\n    COMMENT\n\n    a\n    ![](a)\n",
            ),
            (
                "!!! note\n    x\n\n!!! note\n    a\n    ![](a)\n",
                "!!! note\n    x\n\n!!! note\n    COMMENT\n\n    a\n    ![](a)\n",
            ),
            ("a ![](a)\n\n:   b\n", "COMMENT\n\na ![](a)\n\n:   b\n"),
            (
                "[^1]: a\n\n[^2]: b\n    ![](a)\n",
                "[^1]: a\n\nCOMMENT\n\n[^2]: b\n    ![](a)\n",
            ),
            (
                "| a |\n|---|\n| ![](a) |\n{: .b }\n",
                "COMMENT\n\n| a |\n|---|\n| ![](a) |\n{: .b }\n",
            ),
        ] {
            let after = after.replace("COMMENT", "<!-- markmot-ignore image-description -->");
            assert_eq!(left_out(before), Some(after), "{before:?}");
        }
    }

    #[test]
    fn a_mistake_of_the_front_matter_has_no_comment() {
        let text = "---\ntitle: a\n---\n";
        let mut finding = check("![](a.png)\n", &Checks::default(), &Flavor::default()).remove(0);
        finding.line = 2;
        let layout = Layout::default();
        let findings = [finding.clone()];
        assert_eq!(
            comment(text, &finding, &findings, &layout, |_| Some(Vec::new())),
            None
        );
    }

    #[test]
    fn no_comment_parts_two_blocks_that_belong_together() {
        for text in [
            // The items of both are one list to MkDocs, and two to the comment.
            "* a\n\n- ![](a)\n",
            "a\n\n:   ![](a)\n",
            "a\n:   b\n\nc\n:   ![](a)\n",
            "a\n:   b\n\nc ![](a)\n\n:   d\n",
            "| a |\n|---|\n| b |\n\nTable: ![](a)\n",
            "Table: b\n\n| a |\n|---|\n| ![](a) |\n",
            "a\n\n/// caption\n![](a)\n///\n",
        ] {
            assert_eq!(left_out(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_tab_is_not_parted_from_the_one_above() {
        for (text, place, expected) in [
            ("=== \"A\"\n\n    x\n\n=== \"B\"\n", 4, true),
            ("=== \"A\"\n    x\n=== \"B\"\n", 2, true),
            ("> === \"A\"\n>\n>     x\n>\n> === \"B\"\n", 4, true),
            (
                "* a\n\n    === \"A\"\n\n        x\n\n    === \"B\"\n",
                6,
                true,
            ),
            (
                "* a\n\n    === \"A\"\n\n        x\n\n    === \"B\"\n",
                2,
                false,
            ),
            ("=== \"A\"\n\n    x\n\na\n\n=== \"B\"\n", 6, false),
            ("!!! note\n\n    x\n\n=== \"B\"\n", 4, false),
        ] {
            assert_eq!(parts_a_whole(&lines(text), place), expected, "{text:?}");
        }
    }

    #[test]
    fn no_comment_is_offered_where_it_would_not_work() {
        for text in [
            "<!-- markmot-ignore image-descripton -->\n",
            "<div>\n\na\n</div>\n<p>\n**b**\n</p>\n",
        ] {
            assert_eq!(left_out(text), None, "{text:?}");
        }
    }
}
