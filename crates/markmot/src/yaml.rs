//! YAML read from files nobody vouches for, `mkdocs.yml` and a page's front matter, as `PyYAML`
//! reads it for MkDocs, its merge keys and its `!ENV` tags included, with a bound on the nodes its
//! aliases expand to and on its nesting.

use std::collections::{BTreeMap, HashMap};

use yaml_rust2::parser::{Parser, Tag};
use yaml_rust2::scanner::{Marker, ScanError, TScalarStyle};
use yaml_rust2::{Event, Yaml};

use crate::BYTE_ORDER_MARK;

/// The nodes a text may hold, those its aliases copy included.
const MAX_NODES: usize = 100_000;
/// The bytes of a scalar that count as one node more.
const NODE_BYTES: usize = 100;
/// The levels of sequences and mappings a text may nest.
const MAX_DEPTH: usize = 64;

/// The key whose mappings are merged into the one holding it.
const MERGE_KEY: &str = "<<";
/// What `!!` stands for in a tag.
const CORE_TAGS: &str = "tag:yaml.org,2002:";

/// A node of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Node {
    /// No value.
    #[default]
    Null,
    /// A boolean.
    Boolean(bool),
    /// A number, as written.
    Number(String),
    /// Any other scalar.
    Text(String),
    /// A sequence.
    Sequence(Vec<Self>),
    /// A mapping.
    Mapping(BTreeMap<Self, Self>),
    /// An environment variable, `!ENV NAME` or `!ENV [NAME, default]`, which is not read.
    Variable {
        /// Its name, the first one when several are given.
        name: String,
        /// Its value when it is not set, `None` when none is given.
        default: Option<Box<Self>>,
    },
}

impl Node {
    /// Return the value of `key`, `None` when the node is no mapping that holds it.
    pub(crate) fn get(&self, key: &str) -> Option<&Self> {
        let Self::Mapping(entries) = self else {
            return None;
        };
        entries.get(&Self::Text(key.to_owned()))
    }

    /// Return the node, or the default of the variable it is; the name of that variable when it has
    /// none.
    pub(crate) fn value(&self) -> Result<&Self, &str> {
        let mut node = self;
        while let Self::Variable { name, default } = node {
            node = default.as_deref().ok_or(name.as_str())?;
        }
        Ok(node)
    }

    /// Return the boolean the node is, `None` when it is another node.
    pub(crate) fn as_boolean(&self) -> Option<bool> {
        let Self::Boolean(boolean) = self else {
            return None;
        };
        Some(*boolean)
    }

    /// Return the text the node is, `None` when it is another node.
    pub(crate) fn as_text(&self) -> Option<&str> {
        let Self::Text(text) = self else {
            return None;
        };
        Some(text)
    }
}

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
    Sequence(Vec<Node>),
    /// A mapping.
    Mapping {
        /// Its own entries.
        entries: BTreeMap<Node, Node>,
        /// The entries its merge keys give, which its own ones override.
        merged: BTreeMap<Node, Node>,
        /// The key whose value comes next.
        key: Option<Key>,
    },
    /// The sequence of an `!ENV` tag.
    Variable {
        /// The first of its names, once read.
        name: Option<String>,
        /// Its names, then its default when there are two entries or more.
        entries: Vec<Node>,
    },
}

/// A key of a mapping.
enum Key {
    /// One of its own.
    Own(Node),
    /// The merge key.
    Merge,
}

impl Content {
    /// Return the content of a sequence tagged `tag`, still empty.
    fn sequence(tag: Option<&Tag>) -> Self {
        if tag.is_some_and(is_variable) {
            Self::Variable {
                name: None,
                entries: Vec::new(),
            }
        } else {
            Self::Sequence(Vec::new())
        }
    }

    /// Return the content of a mapping, still empty.
    fn mapping() -> Self {
        Self::Mapping {
            entries: BTreeMap::new(),
            merged: BTreeMap::new(),
            key: None,
        }
    }

    /// Return whether the node read next is a key of a mapping.
    fn takes_key(&self) -> bool {
        matches!(self, Self::Mapping { key: None, .. })
    }

    /// Add `node`, the next one read, or return what is wrong with it. A key given twice takes its
    /// last value.
    fn push(&mut self, node: Node) -> Result<(), String> {
        match self {
            Self::Sequence(entries) | Self::Variable { entries, .. } => entries.push(node),
            Self::Mapping {
                entries,
                merged,
                key,
            } => match key.take() {
                None => *key = Some(Key::Own(node)),
                Some(Key::Own(key)) => {
                    entries.insert(key, node);
                }
                Some(Key::Merge) => merge(merged, node)?,
            },
        }
        Ok(())
    }

    /// Return the node, all of it read, or what is wrong with it.
    fn close(self) -> Result<Node, String> {
        match self {
            Self::Sequence(entries) => Ok(Node::Sequence(entries)),
            Self::Mapping {
                entries,
                mut merged,
                ..
            } => {
                merged.extend(entries);
                Ok(Node::Mapping(merged))
            }
            Self::Variable { name, mut entries } => {
                let default = entries.pop().filter(|_| !entries.is_empty());
                Ok(Node::Variable {
                    name: name.ok_or("!ENV takes the name of a variable")?,
                    default: default.map(Box::new),
                })
            }
        }
    }
}

/// Add to `merged` the entries of `node`, the value of a merge key: a mapping, or a sequence of
/// them of which the first one holding a key gives its value.
fn merge(merged: &mut BTreeMap<Node, Node>, node: Node) -> Result<(), String> {
    let sources = match node {
        Node::Sequence(sources) => sources,
        Node::Null
        | Node::Boolean(_)
        | Node::Number(_)
        | Node::Text(_)
        | Node::Mapping(_)
        | Node::Variable { .. } => vec![node],
    };
    for source in sources.into_iter().rev() {
        let Node::Mapping(entries) = source else {
            return Err(format!("{MERGE_KEY} takes a mapping or a list of them"));
        };
        merged.extend(entries);
    }
    Ok(())
}

/// What is read of a document.
#[derive(Default)]
struct Reader {
    /// The document, once its end is read.
    document: Node,
    /// The nodes made, their copies included.
    count: usize,
    /// Each anchored node, and the nodes it holds.
    anchored: HashMap<usize, (Node, usize)>,
    /// The collections still open, the innermost last.
    open: Vec<Open>,
}

impl Reader {
    /// Count `size` nodes more, before they are made.
    fn count(&mut self, size: usize) -> Result<(), String> {
        self.count = self.count.saturating_add(size);
        if self.count > MAX_NODES {
            return Err(format!(
                "YAML over {MAX_NODES} nodes, those its aliases copy included"
            ));
        }
        Ok(())
    }

    /// Read `event` on, or return what is wrong with it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "yaml-rust2's parser `Event`, read for the events that make a node"
    )]
    fn read(&mut self, event: Event) -> Result<(), String> {
        let (node, size, anchor) = match event {
            Event::Scalar(value, style, anchor, tag) => {
                let size = 1 + value.len() / NODE_BYTES;
                self.count(size)?;
                match self.open.last_mut().map(|open| &mut open.content) {
                    Some(content)
                        if content.takes_key() && is_merge_key(&value, style, tag.as_ref()) =>
                    {
                        if let Content::Mapping { key, .. } = content {
                            *key = Some(Key::Merge);
                        }
                        return Ok(());
                    }
                    Some(Content::Variable {
                        name: name @ None, ..
                    }) => *name = Some(value.clone()),
                    _ => {}
                }
                (scalar(value, style, tag.as_ref()), size, anchor)
            }
            Event::Alias(anchor) => {
                let size = self.anchored.get(&anchor).map(|(_, size)| *size);
                self.count(size.ok_or("YAML: an alias inside the node it stands for")?)?;
                let (node, size) = &self.anchored[&anchor];
                (node.clone(), *size, 0)
            }
            Event::SequenceStart(anchor, tag) => {
                return self.open(anchor, Content::sequence(tag.as_ref()));
            }
            Event::MappingStart(anchor, _) => return self.open(anchor, Content::mapping()),
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(closed) = self.open.pop() else {
                    return Ok(());
                };
                (closed.content.close()?, closed.size, closed.anchor)
            }
            _ => return Ok(()),
        };
        if anchor > 0 {
            self.count(size)?;
            self.anchored.insert(anchor, (node.clone(), size));
        }
        let Some(parent) = self.open.last_mut() else {
            self.document = node;
            return Ok(());
        };
        parent.size += size;
        parent.content.push(node)
    }

    /// Open a collection of `anchor`, whose content is still empty.
    fn open(&mut self, anchor: usize, content: Content) -> Result<(), String> {
        self.count(1)?;
        self.open.push(Open {
            anchor,
            size: 1,
            content,
        });
        if self.open.len() > MAX_DEPTH {
            return Err(format!("YAML nested over {MAX_DEPTH} levels"));
        }
        Ok(())
    }
}

/// Return the first document of `text`, a byte order mark it opens on left out, `Node::Null` when
/// it has none, or an error when it holds more than `MAX_NODES` nodes or nests past `MAX_DEPTH`
/// levels. What follows it is not read.
pub(crate) fn load(text: &str) -> Result<Node, Malformed> {
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
    let mut parser = Parser::new_from_str(text);
    let mut reader = Reader::default();
    loop {
        let (event, mark) = parser.next_token()?;
        if matches!(event, Event::DocumentEnd | Event::StreamEnd) {
            return Ok(reader.document);
        }
        reader
            .read(event)
            .map_err(|message| Malformed::at(mark, message))?;
    }
}

/// A text of a document, and its place.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    /// The text.
    pub(crate) text: String,
    /// Its line, counted from 1.
    pub(crate) line: usize,
    /// Its column, counted in characters from 1, at its opening quote when it has one.
    pub(crate) column: usize,
}

/// Return each text of the value the first document of `text` gives `key`, in order: the entries
/// of its sequences and the values of its mappings. One with a tag, in a collection with one, or
/// behind an alias is left out.
pub(crate) fn texts_under(text: &str, key: &str) -> Result<Vec<Placed>, ScanError> {
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
    let mut parser = Parser::new_from_str(text);
    let mut found = Vec::new();
    // For each collection open, whether its next node is a key, `None` in a sequence, and whether a
    // tag gives it another meaning.
    let mut open: Vec<(Option<bool>, bool)> = Vec::new();
    let mut within = false;
    loop {
        let (event, mark) = parser.next_token()?;
        let is_key = matches!(open.last(), Some((Some(true), _)));
        let tagged = open.last().is_some_and(|(_, tagged)| *tagged);
        match event {
            Event::DocumentEnd | Event::StreamEnd => return Ok(found),
            Event::Scalar(value, _, _, tag) => {
                if open.len() == 1 && is_key {
                    within = value == key;
                } else if within && !is_key && !tagged && tag.is_none() {
                    found.push(Placed {
                        text: value,
                        line: mark.line(),
                        column: mark.col() + 1,
                    });
                }
            }
            Event::SequenceStart(_, tag) => {
                open.push((None, tagged || tag.is_some()));
                continue;
            }
            Event::MappingStart(_, tag) => {
                open.push((Some(true), tagged || tag.is_some()));
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                open.pop();
            }
            Event::Alias(_) => {}
            Event::Nothing | Event::StreamStart | Event::DocumentStart => continue,
        }
        // A node has ended: in a mapping, a value comes after a key, and a key after a value.
        if let Some((Some(takes_key), _)) = open.last_mut() {
            *takes_key = !*takes_key;
        }
    }
}

/// Return whether `tag` makes an environment variable of its node.
fn is_variable(tag: &Tag) -> bool {
    tag.handle == "!" && tag.suffix == "ENV"
}

/// Return whether the scalar `value`, written in `style` with `tag`, is the merge key.
fn is_merge_key(value: &str, style: TScalarStyle, tag: Option<&Tag>) -> bool {
    match tag {
        Some(tag) => tag.handle == CORE_TAGS && tag.suffix == "merge",
        None => style == TScalarStyle::Plain && value == MERGE_KEY,
    }
}

/// Return the scalar `value`, written in `style` with `tag`: a plain one without a tag resolves as
/// YAML 1.1 has it, `yes` and `off` being booleans; any other is a text, or the variable `!ENV`
/// names.
fn scalar(value: String, style: TScalarStyle, tag: Option<&Tag>) -> Node {
    if tag.is_some_and(is_variable) {
        return Node::Variable {
            name: value,
            default: None,
        };
    }
    if style != TScalarStyle::Plain || tag.is_some() {
        return Node::Text(value);
    }
    match value.as_str() {
        "" | "~" | "null" | "Null" | "NULL" => Node::Null,
        "true" | "True" | "TRUE" | "yes" | "Yes" | "YES" | "on" | "On" | "ON" => {
            Node::Boolean(true)
        }
        "false" | "False" | "FALSE" | "no" | "No" | "NO" | "off" | "Off" | "OFF" => {
            Node::Boolean(false)
        }
        _ if matches!(Yaml::from_str(&value), Yaml::Integer(_) | Yaml::Real(_)) => {
            Node::Number(value)
        }
        _ => Node::Text(value),
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    /// Return the value `path`, keys split by dots, gives in `text`.
    fn read(text: &str, path: &str) -> Node {
        let document = load(text).unwrap();
        let mut node = &document;
        for key in path.split('.') {
            node = node
                .get(key)
                .unwrap_or_else(|| panic!("no {path} in {document:?}"));
        }
        node.clone()
    }

    /// Return the text node of `value`.
    fn text(value: &str) -> Node {
        Node::Text(value.to_owned())
    }

    /// Return the message of the error reading `text`.
    fn message(text: &str) -> String {
        load(text).unwrap_err().message
    }

    #[test]
    fn an_alias_counts_the_nodes_it_copies() {
        let small = "a: &a [x, y]\nb: [*a, *a]\n";
        let pair = Node::Sequence(vec![text("x"), text("y")]);
        assert_eq!(read(small, "b"), Node::Sequence(vec![pair.clone(), pair]));
        let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..9 {
            let row = vec![format!("*a{}", level - 1); 10].join(", ");
            writeln!(bomb, "a{level}: &a{level} [{row}]").unwrap();
        }
        let error = load(&bomb).unwrap_err();
        assert!(error.message.contains("aliases"), "{}", error.message);
        assert_eq!(error.line, 5);
        let deep = format!("a: {}{}\n", "[".repeat(65), "]".repeat(65));
        assert!(message(&deep).contains("nested"));
    }

    /// Each anchor keeps a copy of its node: sixty of them, one in the other, over two thousand
    /// nodes keep sixty times as many.
    #[test]
    fn an_anchor_counts_the_nodes_it_keeps() {
        let nested = |levels: usize| {
            let mut text = String::new();
            for level in 0..levels {
                write!(text, "&a{level} [").unwrap();
            }
            text + &"x, ".repeat(2_000) + &"]".repeat(levels) + "\n"
        };
        assert!(load(&nested(10)).is_ok());
        assert!(message(&nested(60)).contains("over 100000 nodes"));
    }

    #[test]
    fn a_long_text_copied_counts_its_length() {
        let copies = |length: usize| {
            format!(
                "a: &a {}\nb: [{}]\n",
                "x".repeat(length),
                "*a, ".repeat(1_000)
            )
        };
        assert!(load(&copies(9_000)).is_ok());
        assert!(message(&copies(11_000)).contains("over 100000 nodes"));
    }

    #[test]
    fn the_first_document_is_read_alone() {
        let first = "a: b\n---\nc: [d\n";
        assert_eq!(read(first, "a"), text("b"));
        let bomb = format!("a: b\n---\n[{}]\n", "x, ".repeat(MAX_NODES));
        assert_eq!(read(&bomb, "a"), text("b"));
    }

    #[test]
    fn a_text_reads_as_pyyaml_reads_it() {
        let written = "a: 1\nb: [yes, 'no', off, null, 2]\na: {c: x}\na: last\nd: !!str 1\n";
        assert_eq!(read(written, "a"), text("last"));
        assert_eq!(
            read(written, "b"),
            Node::Sequence(vec![
                Node::Boolean(true),
                text("no"),
                Node::Boolean(false),
                Node::Null,
                Node::Number("2".to_owned()),
            ])
        );
        assert_eq!(read(written, "d"), text("1"));
        assert_eq!(load("").unwrap(), Node::Null);
    }

    #[test]
    fn a_merge_key_gives_what_the_mapping_leaves_out() {
        let base = "x: &x {a: x, b: x, c: x}\ny: &y {b: y, c: y, d: y}\n";
        let of = |mapping: &str, key: &str| read(&format!("{base}m: {mapping}\n"), key);
        for mapping in [
            "{<<: *x, a: own}",
            "{a: own, <<: *x}",
            "{!!merge <<: *x, a: own}",
        ] {
            assert_eq!(of(mapping, "m.a"), text("own"), "{mapping}");
            assert_eq!(of(mapping, "m.b"), text("x"), "{mapping}");
        }
        // The first mapping of a list gives a key, and the last merge key.
        assert_eq!(of("{<<: [*x, *y]}", "m.b"), text("x"));
        assert_eq!(of("{<<: [*x, *y]}", "m.d"), text("y"));
        assert_eq!(of("{<<: *x, <<: *y}", "m.b"), text("y"));
        assert_eq!(read("m: {'<<': a}\n", "m.<<"), text("a"));
        for wrong in ["a: {<<: b}\n", "a: {<<: [b]}\n", "a: {<<: }\n"] {
            assert!(message(wrong).contains("<< takes"), "{wrong}");
        }
    }

    #[test]
    fn an_environment_variable_is_its_default() {
        let value = |written: &str| {
            let node = read(&format!("a: {written}\n"), "a");
            node.value().cloned().map_err(str::to_owned)
        };
        assert_eq!(value("!ENV [ONE, b]"), Ok(text("b")));
        assert_eq!(value("!ENV [ONE, TWO, false]"), Ok(Node::Boolean(false)));
        assert_eq!(value("!ENV [ONE, !ENV [TWO, b]]"), Ok(text("b")));
        for written in ["!ENV NO", "!ENV [NO]", "!ENV [ONE, !ENV NO]"] {
            assert_eq!(value(written), Err("NO".to_owned()), "{written}");
        }
        assert!(message("a: !ENV []\n").contains("!ENV takes"));
    }

    #[test]
    fn an_alias_inside_its_own_node_is_an_error() {
        assert!(message("a: &a [*a]\n").contains("alias"));
    }

    #[test]
    fn the_texts_of_a_key_have_their_places() {
        let written = "a: [x]\nnav:\n  - é: b.md\n  - 'c.md'\n  - d: [{e: f.md}, g.md]\n  - !x h\n\
                       b: {nav: i}\n";
        let found = texts_under(written, "nav").unwrap();
        let found: Vec<(&str, usize, usize)> = found
            .iter()
            .map(|placed| (placed.text.as_str(), placed.line, placed.column))
            .collect();
        assert_eq!(
            found,
            [
                ("b.md", 3, 8),
                ("c.md", 4, 5),
                ("f.md", 5, 13),
                ("g.md", 5, 20)
            ]
        );
    }

    #[test]
    fn an_error_names_its_line() {
        assert_eq!(load("a: b\nc: [d\ne: f\n").unwrap_err().line, 3);
    }
}
