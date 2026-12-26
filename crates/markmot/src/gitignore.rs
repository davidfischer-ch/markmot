//! The files that a list in the format of a `.gitignore` names, matched as git does.
//!
//! A path is matched by its parts, with every folder above it at once. The time is at most the
//! length of the list times the one of the path, and `Steps` limits it for a run.

use crate::BYTE_ORDER_MARK;
use crate::paths::parts;

/// The bytes a list holds at most.
pub(crate) const LIMIT: usize = 1 << 16;
/// The parts a path has at most.
const PARTS: usize = 64;

/// The steps left to match paths: about one for each character compared.
#[derive(Debug)]
pub(crate) struct Steps(usize);

impl Default for Steps {
    /// Return those of a run, less than a second.
    fn default() -> Self {
        Self(1 << 28)
    }
}

/// The lines of a list.
#[derive(Clone, Debug)]
pub(crate) struct Rules(Vec<Line>);

/// A line of a list.
#[derive(Clone, Debug)]
struct Line {
    /// The pattern of each part of a path.
    globs: Vec<Vec<u8>>,
    /// Whether the first one is for a name in the folder of the list, and not in any folder.
    is_tied: bool,
    /// Whether it takes back what it names, behind a `!`.
    takes_back: bool,
    /// Whether it names folders alone.
    is_for_folders: bool,
}

impl Rules {
    /// Return those of `text`, `None` when it is too long.
    pub(crate) fn of(text: &str) -> Option<Self> {
        (text.len() <= LIMIT).then(|| Self(text.lines().filter_map(Line::of).collect()))
    }
}

/// Return whether `path`, or a folder it is in, is left out by one of `lists`, each with the count
/// of the folders it is in, those of the first folders first. Return `None` when this cannot be
/// told: the path has too many parts, or too few `steps` are left.
///
/// Nothing is at `path`: a line that takes back folders does not count for it.
pub(crate) fn leave_out<'a>(
    path: &str,
    lists: impl IntoIterator<Item = (usize, &'a Rules)>,
    steps: &mut Steps,
) -> Option<bool> {
    let names: Vec<&[u8]> = parts(path).map(str::as_bytes).collect();
    if names.len() > PARTS {
        return None;
    }
    // The bit of each count of parts from the start of the path, set when those are left out.
    let mut left_out: u128 = 0;
    for (depth, rules) in lists {
        let names = names.get(depth..)?;
        for line in &rules.0 {
            let mut matched = line.named(names, steps);
            if steps.0 == 0 {
                return None;
            }
            if line.takes_back {
                if line.is_for_folders {
                    matched &= !(1 << names.len());
                }
                left_out &= !(matched << depth);
            } else {
                left_out |= matched << depth;
            }
        }
    }
    Some(left_out != 0)
}

impl Line {
    /// Return the line `text`, `None` for one that names nothing.
    fn of(text: &str) -> Option<Self> {
        // The list may stand after another one.
        let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
        let text = without_spaces(text);
        if text.starts_with('#') {
            return None;
        }
        let taken_back = text.strip_prefix('!');
        let text = taken_back.unwrap_or(text);
        let folders = text.strip_suffix('/');
        let text = folders.unwrap_or(text);
        Some(Self {
            globs: globs(text.strip_prefix('/').unwrap_or(text).as_bytes())?,
            is_tied: text.contains('/'),
            takes_back: taken_back.is_some(),
            is_for_folders: folders.is_some(),
        })
    }

    /// Return the counts of parts, from the start of `names`, that make a path the line names: the
    /// bit of each is set.
    fn named(&self, names: &[&[u8]], steps: &mut Steps) -> u128 {
        let all = u128::MAX >> (127 - names.len());
        // The counts of parts that the patterns read so far can match.
        let mut reached = if self.is_tied { 1 } else { all };
        for (index, glob) in self.globs.iter().enumerate() {
            steps.0 = steps.0.saturating_sub(1);
            if reached == 0 {
                break;
            }
            // The name `**` stands for any count of names, one at least at the end.
            if glob.len() > 1 && glob.iter().all(|byte| *byte == b'*') {
                let is_last = index + 1 == self.globs.len();
                reached = (u128::MAX << (reached.trailing_zeros() + u32::from(is_last))) & all;
                continue;
            }
            let mut next = 0;
            for (above, name) in names.iter().enumerate() {
                if (reached >> above) & 1 == 1 && matches(glob, name, steps) {
                    next |= 2 << above;
                }
            }
            reached = next;
        }
        reached
    }
}

/// Return `line` without the spaces at its end, but for one behind a `\`.
fn without_spaces(line: &str) -> &str {
    let kept = line.trim_end_matches(' ');
    let escapes = kept.len() - kept.trim_end_matches('\\').len();
    if escapes % 2 == 1 && kept.len() < line.len() {
        &line[..=kept.len()]
    } else {
        kept
    }
}

/// Return the pattern of each part of the path that `pattern` names, `None` when it is empty or
/// wrong.
fn globs(pattern: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut globs = vec![Vec::new()];
    let mut rest = pattern;
    while !rest.is_empty() {
        let (token, after) = rest.split_at(token(rest, 0)?.1);
        if matches!(token, b"/" | b"\\/") {
            globs.push(Vec::new());
        } else {
            globs.last_mut()?.extend(token);
        }
        rest = after;
    }
    (!pattern.is_empty()).then_some(globs)
}

/// Return whether `glob`, a pattern without a `/`, matches `name`.
fn matches(glob: &[u8], name: &[u8], steps: &mut Steps) -> bool {
    let (mut at, mut read) = (0, 0);
    // The place after the last `*` of the pattern, and where the name goes on from it. An earlier
    // `*` never has to take more.
    let mut star = None;
    while read < name.len() {
        if glob.get(at) == Some(&b'*') {
            at += 1;
            star = Some((at, read));
            continue;
        }
        let token = token(&glob[at..], name[read]);
        steps.0 = steps
            .0
            .saturating_sub(token.map_or(1, |(_, length)| length));
        if let Some((true, length)) = token {
            at += length;
            read += 1;
        } else if let Some((after, taken)) = &mut star {
            *taken += 1;
            (at, read) = (*after, *taken);
        } else {
            return false;
        }
    }
    glob[at..].iter().all(|byte| *byte == b'*')
}

/// Return whether the first token of `glob` matches `byte`, and its length: a `?`, a class such as
/// `[a-z]`, a character behind a `\`, or another one. Return `None` when there is none, or when it
/// is wrong.
fn token(glob: &[u8], byte: u8) -> Option<(bool, usize)> {
    match glob.first()? {
        b'?' => Some((true, 1)),
        b'[' => class(glob, byte),
        b'\\' => Some((*glob.get(1)? == byte, 2)),
        other => Some((*other == byte, 1)),
    }
}

/// Return whether the class `glob` starts with holds `byte`, and its length; `None` when it is
/// wrong.
fn class(glob: &[u8], byte: u8) -> Option<(bool, usize)> {
    let is_not = matches!(glob.get(1)?, b'!' | b'^');
    let start = if is_not { 2 } else { 1 };
    let (mut at, mut holds) = (start, false);
    // The first character of a range, if there may be one.
    let mut first = None;
    // A `]` at the start is a character of the class.
    loop {
        let next = *glob.get(at)?;
        if next == b']' && at > start {
            return Some((holds != is_not, at + 1));
        }
        let named = glob[at..].strip_prefix(b"[:").and_then(|rest| {
            let end = rest.iter().position(|byte| *byte == b']')?;
            rest[..end].strip_suffix(b":")
        });
        if let Some(name) = named {
            holds |= is_of_kind(name, byte)?;
            at += name.len() + 4;
            first = None;
            continue;
        }
        let is_range = next == b'-' && glob.get(at + 1).is_some_and(|next| *next != b']');
        let low = first.filter(|_| is_range);
        at += usize::from(low.is_some());
        at += usize::from(glob[at] == b'\\');
        let last = *glob.get(at)?;
        holds |= (low.unwrap_or(last)..=last).contains(&byte);
        first = low.is_none().then_some(last);
        at += 1;
    }
}

/// Return whether `byte` is of the kind `name` of a class, as in `[[:alpha:]]`, `None` for an
/// unknown one.
fn is_of_kind(name: &[u8], byte: u8) -> Option<bool> {
    Some(match name {
        b"alnum" => byte.is_ascii_alphanumeric(),
        b"alpha" => byte.is_ascii_alphabetic(),
        b"blank" => matches!(byte, b' ' | b'\t'),
        b"cntrl" => byte.is_ascii_control(),
        b"digit" => byte.is_ascii_digit(),
        b"graph" => byte.is_ascii_graphic(),
        b"lower" => byte.is_ascii_lowercase(),
        b"print" => byte.is_ascii_graphic() || byte == b' ',
        b"punct" => byte.is_ascii_punctuation(),
        b"space" => byte.is_ascii_whitespace() || byte == b'\x0b',
        b"upper" => byte.is_ascii_uppercase(),
        b"xdigit" => byte.is_ascii_hexdigit(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return whether `list` leaves out `path` or a folder it is in.
    fn is_left_out(list: &str, path: &str) -> Option<bool> {
        leave_out(path, [(0, &Rules::of(list)?)], &mut Steps::default())
    }

    #[test]
    fn a_path_is_left_out_as_git_leaves_it_out() {
        for (list, left_out, kept) in [
            ("# a\n\n/site/\n", "site site/a", "docs/site # a"),
            (
                "*.pdf\n!kept.pdf",
                "a.pdf a/b.pdf",
                "kept.pdf a/kept.pdf pdf",
            ),
            ("docs/api", "docs/api docs/api/a", "a/docs/api docs"),
            ("**/gen/**", "gen/a a/gen/b/c.md", "gen a/gen"),
            ("a/**/b", "a/b a/x/b a/x/y/b", "b a/xb"),
            ("***/ab", "ab x/ab", "xab"),
            ("a/**", "a/b a/b/c", "a b"),
            ("x**y", "xy x1y", "x/y"),
            ("a\n\u{feff}b", "a b", "c"),
            ("a?.md", "ab.md x/ab.md", "a.md abc.md"),
            ("*a*b*c?d*", "abcxd 1a2b3c4d5 aabbccxd", "abcd acbxd"),
            ("[Bb]uild", "Build x/build", "uild"),
            ("[!a-c].txt", "d.txt", "b.txt"),
            ("[]-]", "] -", "a"),
            ("[a-]x", "ax -x", "bx"),
            ("[[:digit:]x].csv", "1.csv x.csv", "a.csv"),
            ("[\\]a]", "] a", "\\"),
            ("a[b/]c", "abc", "a/c"),
            ("\\#x\n!\\!y\n\\a\\*b", "#x a*b", "x !y aab"),
            ("a\\/b", "a/b", "a"),
            // Wrong patterns name nothing.
            ("no]class[\n[a\nb\\\n[[:no:]]", "", "no]class[ [a a b b\\ n"),
            // A folder taken back is no file taken back.
            ("*\n!*/\n!*.md", "a.pdf docs/a.pdf docs", "a.md docs/a.md"),
            ("docs/*\n!docs/a", "docs/b docs/b/a", "docs docs/a docs/a/b"),
        ] {
            for path in left_out.split_whitespace() {
                assert_eq!(is_left_out(list, path), Some(true), "{list} {path}");
            }
            for path in kept.split_whitespace() {
                assert_eq!(is_left_out(list, path), Some(false), "{list} {path}");
            }
        }
        let list = "my\\ file.md\nend\\ \nspaces.md  \n";
        for (path, expected) in [("my file.md", true), ("end ", true), ("end", false)] {
            assert_eq!(is_left_out(list, path), Some(expected), "{path}");
        }
        assert_eq!(is_left_out(list, "spaces.md"), Some(true));
    }

    #[test]
    fn the_list_of_a_folder_goes_over_those_above() {
        let [first, last] = ["*.md\n/a/b", "!c.md\n/b"].map(|list| Rules::of(list).unwrap());
        for (path, expected) in [("a/c.md", false), ("a/d.md", true), ("a/x/b", false)] {
            let lists = [(0, &first), (1, &last)];
            let found = leave_out(path, lists, &mut Steps::default());
            assert_eq!(found, Some(expected), "{path}");
        }
    }

    #[test]
    fn a_list_or_a_path_too_long_to_match_tells_nothing() {
        assert!(Rules::of(&"a".repeat(LIMIT)).is_some());
        assert!(Rules::of(&"a".repeat(LIMIT + 1)).is_none());
        assert_eq!(is_left_out("b", &"a/".repeat(PARTS)), Some(false));
        assert_eq!(is_left_out("a", &"a/".repeat(PARTS + 1)), None);
        let rules = Rules::of(&"a*b\n".repeat(100)).unwrap();
        let mut steps = Steps(600);
        assert_eq!(leave_out("acd", [(0, &rules)], &mut steps), Some(false));
        assert_eq!(leave_out("acd", [(0, &rules)], &mut steps), None);
    }
}
