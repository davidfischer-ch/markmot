//! YAML read from files nobody vouches for, `mkdocs.yml` and a page's front matter, as `PyYAML`
//! reads it, with a bound on what its aliases expand to and on its nesting.

use std::collections::HashMap;

use yaml_rust2::parser::{Parser, Tag};
use yaml_rust2::scanner::{Marker, ScanError, TScalarStyle};
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Event, Yaml};

/// The nodes a text may expand to, each alias counted as the nodes it copies.
const MAX_NODES: usize = 100_000;

/// The levels of sequences and mappings a text may nest.
const MAX_DEPTH: usize = 64;

/// Why a text is not read.
#[derive(Debug)]
pub(crate) struct Malformed {
    /// The line the reading stopped at, counted from 1.
    pub(crate) line: usize,
    /// What is wrong there, which quotes no line of the text.
    pub(crate) message: String,
}

impl Malformed {
    /// Return the error of `message` at `mark`.
    fn at(mark: Marker, message: String) -> Self {
        Self {
            line: mark.line(),
            message,
        }
    }
}

impl From<ScanError> for Malformed {
    fn from(error: ScanError) -> Self {
        Self::at(*error.marker(), format!("YAML: {}", error.info()))
    }
}

/// A sequence or a mapping whose end is not read yet.
struct Open {
    /// Its anchor, 0 without one.
    anchor: usize,
    /// The nodes it holds, itself counted.
    size: usize,
    /// What it holds.
    content: Content,
}

/// What an `Open` node holds.
enum Content {
    /// The entries of a sequence.
    Sequence(Vec<Yaml>),
    /// The entries of a mapping, and the key whose value comes next.
    Mapping(Hash, Option<Yaml>),
}

impl Content {
    /// Add `node`, the next one read. A key given twice takes its last value.
    fn push(&mut self, node: Yaml) {
        match self {
            Self::Sequence(entries) => entries.push(node),
            Self::Mapping(entries, key) => match key.take() {
                Some(key) => {
                    entries.insert(key, node);
                }
                None => *key = Some(node),
            },
        }
    }
}

/// Return the first document of `text`, `Yaml::Null` when it has none, or an error when its aliases
/// expand past `MAX_NODES` nodes or it nests past `MAX_DEPTH` levels.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "yaml-rust2's parser `Event`, read for the events that make a node"
)]
pub(crate) fn load(text: &str) -> Result<Yaml, Malformed> {
    let mut parser = Parser::new_from_str(text);
    // Each anchored node and its size, and the collections still open, the innermost last.
    let mut anchored: HashMap<usize, (Yaml, usize)> = HashMap::new();
    let mut open: Vec<Open> = Vec::new();
    let mut document = None;
    loop {
        let (event, mark) = parser.next_token()?;
        let size = match &event {
            Event::Alias(anchor) => anchored.get(anchor).map_or(1, |(_, size)| *size),
            Event::SequenceEnd | Event::MappingEnd => open.last().map_or(1, |last| last.size),
            _ => 1,
        };
        // Counted before an alias is copied.
        let parent = match &event {
            Event::SequenceEnd | Event::MappingEnd => open.len().checked_sub(2),
            _ => open.len().checked_sub(1),
        };
        let expanded = parent.map_or(size, |parent| open[parent].size.saturating_add(size));
        if expanded > MAX_NODES {
            let message = format!("YAML aliases expanding past {MAX_NODES} nodes");
            return Err(Malformed::at(mark, message));
        }
        let (node, anchor) = match event {
            Event::StreamEnd => break,
            Event::Scalar(value, style, anchor, tag) => {
                (scalar(value, style, tag.as_ref()), anchor)
            }
            Event::Alias(anchor) => {
                let node = anchored.get(&anchor).map(|(node, _)| node.clone());
                (node.unwrap_or(Yaml::BadValue), 0)
            }
            Event::SequenceStart(anchor, _) => {
                open.push(Open {
                    anchor,
                    size: 1,
                    content: Content::Sequence(Vec::new()),
                });
                if open.len() > MAX_DEPTH {
                    return Err(too_deep(mark));
                }
                continue;
            }
            Event::MappingStart(anchor, _) => {
                open.push(Open {
                    anchor,
                    size: 1,
                    content: Content::Mapping(Hash::new(), None),
                });
                if open.len() > MAX_DEPTH {
                    return Err(too_deep(mark));
                }
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(closed) = open.pop() else {
                    continue;
                };
                let node = match closed.content {
                    Content::Sequence(entries) => Yaml::Array(entries),
                    Content::Mapping(entries, _) => Yaml::Hash(entries),
                };
                (node, closed.anchor)
            }
            _ => continue,
        };
        if anchor > 0 {
            anchored.insert(anchor, (node.clone(), size));
        }
        match open.last_mut() {
            Some(parent) => {
                parent.size = expanded;
                parent.content.push(node);
            }
            None => {
                document.get_or_insert(node);
            }
        }
    }
    Ok(document.unwrap_or(Yaml::Null))
}

/// Return the error of a text nested past `MAX_DEPTH` levels at `mark`.
fn too_deep(mark: Marker) -> Malformed {
    Malformed::at(mark, format!("YAML nested over {MAX_DEPTH} levels"))
}

/// Return the scalar `value`, written in `style` with `tag`: a plain one without a tag resolves as
/// YAML 1.1 has it, `yes` and `off` being booleans; any other is a string.
fn scalar(value: String, style: TScalarStyle, tag: Option<&Tag>) -> Yaml {
    if style != TScalarStyle::Plain || tag.is_some() {
        return Yaml::String(value);
    }
    match value.as_str() {
        "yes" | "Yes" | "YES" | "on" | "On" | "ON" => Yaml::Boolean(true),
        "no" | "No" | "NO" | "off" | "Off" | "OFF" => Yaml::Boolean(false),
        _ => Yaml::from_str(&value),
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    #[test]
    fn an_alias_counts_the_nodes_it_copies() {
        let small = "a: &a [x, y]\nb: [*a, *a]\n";
        assert_eq!(load(small).unwrap()["b"][1][0].as_str(), Some("x"));
        let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..9 {
            let row = vec![format!("*a{}", level - 1); 10].join(", ");
            writeln!(bomb, "a{level}: &a{level} [{row}]").unwrap();
        }
        let error = load(&bomb).unwrap_err();
        assert!(error.message.contains("aliases"), "{}", error.message);
        assert_eq!(error.line, 5);
        let deep = format!("a: {}{}\n", "[".repeat(65), "]".repeat(65));
        assert!(load(&deep).unwrap_err().message.contains("nested"));
    }

    #[test]
    fn a_text_reads_as_pyyaml_reads_it() {
        let text = "a: 1\nb: [yes, 'no', off, null, 2]\na: {c: x}\na: last\nd: !!str 1\n";
        let document = load(text).unwrap();
        assert_eq!(document["a"].as_str(), Some("last"));
        assert_eq!(document["b"][0].as_bool(), Some(true));
        assert_eq!(document["b"][1].as_str(), Some("no"));
        assert_eq!(document["b"][2].as_bool(), Some(false));
        assert!(document["b"][3].is_null());
        assert_eq!(document["d"].as_str(), Some("1"));
        assert_eq!(load("").unwrap(), Yaml::Null);
        assert_eq!(load("a: b\n---\nc: d\n").unwrap()["a"].as_str(), Some("b"));
    }

    #[test]
    fn an_error_names_its_line() {
        assert_eq!(load("a: b\nc: [d\ne: f\n").unwrap_err().line, 3);
    }
}
