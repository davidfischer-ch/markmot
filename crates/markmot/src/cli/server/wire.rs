//! The messages of the language server: how one is cut from the standard input, what each holds,
//! and how one is written.
//!
//! The editor sends each message behind a header that gives its length in bytes, as the Language
//! Server Protocol 3.17 sets it. A message is JSON-RPC 2.0.

use std::io::{self, Read};
use std::str;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use super::text::Span;
use crate::cli::output::{escaped, print};
use crate::cli::pages;

/// The bytes of a message at most: JSON writes some characters of a page on several bytes.
const LIMIT: u64 = 4 * pages::LIMIT;
/// The bytes of a header at most.
const HEADER_LIMIT: usize = 4 << 10;
/// The bytes read at once.
const CHUNK: usize = 64 << 10;
/// What ends a header.
const HEADER_END: &[u8] = b"\r\n\r\n";
/// The field of a header that gives the length of the message.
const LENGTH: &str = "content-length";

/// The message is no JSON.
pub(super) const PARSE_ERROR: i32 = -32700;
/// The message is JSON, but no request the server takes in its present state.
pub(super) const INVALID_REQUEST: i32 = -32600;
/// The server has no such request.
pub(super) const METHOD_NOT_FOUND: i32 = -32601;
/// The parameters are not those of the request.
pub(super) const INVALID_PARAMS: i32 = -32602;
/// The server failed.
pub(super) const INTERNAL_ERROR: i32 = -32603;
/// A request came before `initialize`.
pub(super) const NOT_INITIALIZED: i32 = -32002;

/// The editor cancelled the request.
pub(super) const REQUEST_CANCELLED: i32 = -32800;

/// How serious a message shown or logged is, as the protocol numbers it.
#[derive(Clone, Copy, Debug)]
enum Level {
    /// An error.
    Error = 1,
    /// A warning.
    Warning = 2,
}

/// A message cut from the input.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Frame {
    /// The bytes behind its header.
    Body(Vec<u8>),
    /// It holds over `LIMIT` bytes, which are passed over.
    TooLong,
}

/// The messages of an input. Each read takes all the input holds, up to `CHUNK` bytes.
pub(super) struct Frames<R> {
    /// The input.
    source: R,
    /// The bytes read and not taken yet.
    buffer: Vec<u8>,
    /// The bytes still to read of a message that is too long.
    passed: u64,
}

impl<R: Read> Frames<R> {
    /// Return the messages of `source`.
    pub(super) fn new(source: R) -> Self {
        Self {
            source,
            buffer: Vec::new(),
            passed: 0,
        }
    }

    /// Return the next message when it is read in full, `None` when the rest of it is still to
    /// come. After an error, nothing shows where the next message starts.
    pub(super) fn take(&mut self) -> Result<Option<Frame>, String> {
        let found = self
            .buffer
            .windows(HEADER_END.len())
            .take(HEADER_LIMIT)
            .position(|bytes| bytes == HEADER_END);
        let Some(end) = found else {
            return if self.buffer.len() > HEADER_LIMIT {
                Err("the header of a message is too long".to_owned())
            } else {
                Ok(None)
            };
        };
        let length = length(&self.buffer[..end])?;
        let start = end + HEADER_END.len();
        let read = self.buffer.len() - start;
        if length > LIMIT {
            let rest = usize::try_from(length).unwrap_or(usize::MAX).min(read);
            self.buffer.drain(..start + rest);
            self.passed = length - rest as u64;
            return Ok(Some(Frame::TooLong));
        }
        let length = usize::try_from(length).expect("the limit fits in memory");
        if read < length {
            return Ok(None);
        }
        let body = self.buffer[start..start + length].to_vec();
        self.buffer.drain(..start + length);
        Ok(Some(Frame::Body(body)))
    }

    /// Return whether the input was read up to the end of a message.
    pub(super) fn is_at_an_end(&self) -> bool {
        self.buffer.is_empty() && self.passed == 0
    }

    /// Wait for more of the input and read it. Return `false` at its end.
    pub(super) fn read(&mut self) -> io::Result<bool> {
        let mut chunk = vec![0; CHUNK];
        let count = loop {
            match self.source.read(&mut chunk) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                result => break result?,
            }
        };
        let passed = usize::try_from(self.passed)
            .unwrap_or(usize::MAX)
            .min(count);
        self.passed -= passed as u64;
        self.buffer.extend_from_slice(&chunk[passed..count]);
        Ok(count > 0)
    }
}

/// Return the length `header` gives.
fn length(header: &[u8]) -> Result<u64, String> {
    str::from_utf8(header)
        .unwrap_or_default()
        .split("\r\n")
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case(LENGTH))
        .and_then(|(_, value)| value.trim().parse().ok())
        .ok_or_else(|| "the header of a message gives no length".to_owned())
}

/// A request, a notification, or the answer to a request of the server.
#[derive(Debug, Deserialize)]
pub(super) struct Message {
    /// What identifies a request, `None` for a notification.
    pub(super) id: Option<Value>,
    /// Its name, `None` for an answer.
    pub(super) method: Option<String>,
    /// Its parameters.
    #[serde(default)]
    pub(super) params: Value,
}

impl Message {
    /// Return the message the bytes `body` hold.
    pub(super) fn of(body: &[u8]) -> Result<Self, Failure> {
        let value: Value = serde_json::from_slice(body).map_err(|error| {
            Failure::new(PARSE_ERROR, format!("the message is not JSON: {error}"))
        })?;
        serde_json::from_value(value)
            .map_err(|error| Failure::new(INVALID_REQUEST, format!("no message: {error}")))
    }

    /// Return what identifies the request, `None` for another message and for the requests that
    /// start and stop the server.
    pub(super) fn cancellable(&self) -> Option<&Value> {
        let method = self.method.as_deref()?;
        self.id
            .as_ref()
            .filter(|_| !matches!(method, "initialize" | "shutdown"))
    }
}

/// The parameters of `initialize`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Initialize {
    /// What the editor supports. The server reads three values of this large object.
    #[serde(default)]
    pub(super) capabilities: Value,
    /// The folders open in the editor.
    pub(super) workspace_folders: Option<Vec<Folder>>,
    /// The folder open in an editor that has a single one.
    pub(super) root_uri: Option<String>,
}

/// A folder open in the editor.
#[derive(Debug, Deserialize)]
pub(super) struct Folder {
    /// Its address.
    pub(super) uri: String,
}

/// The parameters of `workspace/didChangeWorkspaceFolders`.
#[derive(Debug, Deserialize)]
pub(super) struct FoldersChange {
    /// The change.
    pub(super) event: FoldersEvent,
}

/// The folders opened and closed.
#[derive(Debug, Deserialize)]
pub(super) struct FoldersEvent {
    /// The folders opened.
    pub(super) added: Vec<Folder>,
    /// The folders closed.
    pub(super) removed: Vec<Folder>,
}

/// The parameters of `textDocument/didOpen`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Open {
    /// The page.
    pub(super) text_document: Document,
}

/// A page, its text included.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Document {
    /// Its address.
    pub(super) uri: String,
    /// Its language.
    pub(super) language_id: String,
    /// The number of its version, higher after each change.
    pub(super) version: Option<i64>,
    /// Its text.
    pub(super) text: String,
}

/// The parameters of `textDocument/didChange`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    /// The page.
    pub(super) text_document: Named,
    /// Its changes, in order.
    pub(super) content_changes: Vec<Content>,
}

/// A change of a page.
#[derive(Debug, Deserialize)]
pub(super) struct Content {
    /// The place of the change, `None` when `text` is the whole page.
    pub(super) range: Option<IgnoredAny>,
    /// The new text.
    pub(super) text: String,
}

/// The parameters of a message about one page: `didSave`, `didClose` and `formatting`, the options
/// of which are not used.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct About {
    /// The page.
    pub(super) text_document: Named,
}

/// A page, by its address.
#[derive(Debug, Deserialize)]
pub(super) struct Named {
    /// Its address.
    pub(super) uri: String,
    /// The number of its version, where the message gives one.
    pub(super) version: Option<i64>,
}

/// The parameters of `textDocument/codeAction`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Actions {
    /// The page.
    pub(super) text_document: Named,
    /// The place the actions are for.
    pub(super) range: Span,
    /// What they are for.
    pub(super) context: Context,
}

/// What the actions are for.
#[derive(Debug, Deserialize)]
pub(super) struct Context {
    /// The kinds of action the editor takes, `None` for all.
    pub(super) only: Option<Vec<String>>,
}

/// Why a request fails.
#[derive(Debug)]
pub(super) struct Failure {
    /// The code of the error.
    pub(super) code: i32,
    /// What is wrong.
    pub(super) message: String,
}

impl Failure {
    /// Return the failure of `code`, `message` being what is wrong.
    pub(super) fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The messages written to the editor. The first one that cannot be written is the last one tried.
#[derive(Debug, Default)]
pub(super) struct Output {
    /// Why a message could not be written.
    pub(super) failure: Option<String>,
}

impl Output {
    /// Answer the request `id`, which is `null` when the message does not give it.
    pub(super) fn answer(&mut self, id: &Value, answer: Result<Value, Failure>) {
        self.send(&match answer {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(Failure { code, message }) => {
                let error = json!({ "code": code, "message": message });
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        });
    }

    /// Send the request `method` named `id`.
    pub(super) fn request(&mut self, id: &str, method: &str, params: &Value) {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
    }

    /// Send the notification `method`.
    pub(super) fn notify(&mut self, method: &str, params: &Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Show the error `message` to the user.
    pub(super) fn show_error(&mut self, message: &str) {
        let params = json!({ "type": Level::Error as u8, "message": without_links(message) });
        self.notify("window/showMessage", &params);
    }

    /// Write the warning `message` in the log of the editor, which opens no window.
    pub(super) fn log(&mut self, message: &str) {
        let params = json!({ "type": Level::Warning as u8, "message": without_links(message) });
        self.notify("window/logMessage", &params);
    }

    /// Write `message` behind its header.
    fn send(&mut self, message: &Value) {
        if self.failure.is_none() {
            let body = message.to_string();
            let length = body.len();
            self.failure = print(&format!("Content-Length: {length}\r\n\r\n{body}")).err();
        }
    }
}

/// Return `message`, its control characters escaped, and a space in each of its Markdown links. An
/// editor may make a button of a link, which runs a command, and a message holds names from files.
fn without_links(message: &str) -> String {
    escaped(message).replace("](", "] (")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An input that gives a few bytes at each read.
    struct Slow<'a> {
        /// The bytes left.
        bytes: &'a [u8],
        /// How many each read gives.
        step: usize,
    }

    impl Read for Slow<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = self.step.min(self.bytes.len()).min(buffer.len());
            buffer[..count].copy_from_slice(&self.bytes[..count]);
            self.bytes = &self.bytes[count..];
            Ok(count)
        }
    }

    /// Return the messages of `bytes`, read `step` at a time, and the error that ends them.
    fn frames(bytes: &[u8], step: usize) -> (Vec<Frame>, Option<String>) {
        let mut frames = Frames::new(Slow { bytes, step });
        let mut found = Vec::new();
        loop {
            match frames.take() {
                Ok(Some(frame)) => found.push(frame),
                Ok(None) => {
                    if !frames.read().unwrap() {
                        return (found, None);
                    }
                }
                Err(error) => return (found, Some(error)),
            }
        }
    }

    #[test]
    fn a_message_is_cut_wherever_the_input_stops() {
        let input =
            b"Content-Length: 2\r\n\r\n{}content-type: a\r\nCONTENT-LENGTH:3\r\n\r\n\"\xc3\xa9";
        for step in 1..input.len() {
            let (found, error) = frames(input, step);
            let expected = [b"{}".to_vec(), b"\"\xc3\xa9".to_vec()].map(Frame::Body);
            assert_eq!(found, expected, "{step}");
            assert_eq!(error, None);
        }
    }

    #[test]
    fn a_message_that_is_too_long_is_passed_over() {
        let length = LIMIT + 1;
        let mut input = format!("Content-Length: {length}\r\n\r\n").into_bytes();
        input.resize(input.len() + usize::try_from(length).unwrap(), b' ');
        input.extend_from_slice(b"Content-Length: 1\r\n\r\n1");
        let (found, error) = frames(&input, CHUNK);
        assert_eq!(found, [Frame::TooLong, Frame::Body(b"1".to_vec())]);
        assert_eq!(error, None);
    }

    #[test]
    fn a_header_without_a_length_is_an_error() {
        for header in [
            "Length: 1",
            "Content-Length: -1",
            "Content-Length: one",
            "Content-Length: 99999999999999999999999",
            "",
        ] {
            let (found, error) = frames(format!("{header}\r\n\r\n1").as_bytes(), 8);
            assert_eq!(found, []);
            assert!(error.unwrap().contains("gives no length"), "{header}");
        }
        let (_, error) = frames(&[b'a'; 2 * HEADER_LIMIT], 100);
        assert!(error.unwrap().contains("too long"));
    }
}
