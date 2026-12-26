//! `markmot server`: format and check the pages open in an editor. The editor exchanges messages
//! with it on the standard input and output, as the Language Server Protocol 3.17 sets them.
//!
//! One thread reads the messages, and another answers them in order. The pages they change are
//! checked after the last one that waits: a page typed in is checked once for several keys, on its
//! last text.
//!
//! The other pages, which the links lead to, are read from the disk. What is read there is kept
//! while the text of a page changes, and read again once a page is opened or saved, or once the
//! editor reports a change of a file.
//!
//! The editor sends the whole text of a page at each change. The text here is then the one of the
//! editor, or it is known to be missing: no edit is computed on another text.
//!
//! The server ends with its input, which the system closes with the editor. It does not watch the
//! process `initialize` names: the standard library has no way to know whether a process runs, and
//! the number of an editor outside the container of the server means nothing inside.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::config::{Choices, Layout, Layouts};
use super::disk::Repositories;
use super::fmt::{describe, kept};
use super::output::{escaped, warn};
use super::{FAILURE, SUCCESS, pages};
use crate::refusal::panic_message;
use crate::{Checks, Finding, format_page};
use address::{path_of, resolved};
use edits::{Edit, edits};
use inbox::Inbox;
use leave_out::Insertion;
use text::{Encoding, Position, Span, lines, spans};
use wire::{Failure, Message, Output};

mod address;
mod edits;
mod inbox;
mod leave_out;
mod text;
mod wire;

/// The name of the server, and the source of its diagnostics.
const NAME: &str = "markmot";
/// The language of the pages.
const LANGUAGE: &str = "markdown";
/// The kind of the actions offered.
const QUICK_FIX: &str = "quickfix";
/// The page that describes the checks, at the section that lists them.
const CHECKS_PAGE: &str =
    "https://github.com/davidfischer-ch/markmot/blob/main/docs/check.md#the-checks";
/// The files a change of which changes how the pages are formatted and checked: the settings, the
/// lists of git, and the pages that links lead to.
const WATCHED: [&str; 2] = [
    "**/{markmot.toml,pyproject.toml,mkdocs.yml,mkdocs.yaml,.gitignore,.gitmodules}",
    "**/*.{md,markdown}",
];
/// The severity of a warning, as the protocol numbers it.
const WARNING: u8 = 2;
/// The way the pages are sent, as the protocol numbers it: their whole text.
const FULL: u8 = 1;
/// How long the comments that leave mistakes out are looked for. The mistakes after that, in a
/// large selection, get no action.
const PATIENCE: Duration = Duration::from_millis(500);

/// Run `markmot server` and return its exit code: 0 when the editor stopped the server, 1 when it
/// closed without stopping it, or when its messages cannot be read.
pub(crate) fn run() -> u8 {
    let mut server = Server::default();
    if let Err(message) = serve(&mut Inbox::of(io::stdin()), &mut server) {
        warn(&message);
        return FAILURE;
    }
    if server.stage == Stage::Stopped {
        SUCCESS
    } else {
        FAILURE
    }
}

/// Give `server` the messages of `inbox`, up to `exit` or to the end of the input.
fn serve(inbox: &mut Inbox, server: &mut Server) -> Result<(), String> {
    loop {
        let received = inbox.take();
        let is_idle = received.is_none();
        match received {
            Some(Ok(message)) => {
                if let Some(id) = message.cancellable()
                    && inbox.cancels(id)
                {
                    let failure = Failure::new(wire::REQUEST_CANCELLED, "cancelled");
                    server.output.answer(id, Err(failure));
                } else if server.receive(message) == Next::Exit {
                    return Ok(());
                }
            }
            Some(Err(failure)) => server.reject(failure),
            // A message started is a change that comes.
            None if inbox.is_at_an_end() => server.refresh(),
            None => {}
        }
        if let Some(failure) = server.output.failure.take() {
            return Err(failure);
        }
        if is_idle {
            let more = inbox.wait().inspect_err(|message| {
                server.reject(Failure::new(wire::PARSE_ERROR, message));
            })?;
            if !more {
                return Ok(());
            }
        }
    }
}

/// What comes after a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// The next message.
    Message,
    /// The end of the server.
    Exit,
}

/// How far the editor is with the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    /// Before `initialize`.
    #[default]
    Started,
    /// Between `initialize` and `shutdown`.
    Running,
    /// After `shutdown`.
    Stopped,
}

/// What the editor supports.
#[derive(Clone, Copy, Debug, Default)]
struct Editor {
    /// What it counts the characters of a line in.
    encoding: Encoding,
    /// Whether an edit can name the version of the page it is for.
    takes_versions: bool,
    /// Whether it can watch files for the server.
    watches_files: bool,
}

/// A page open in the editor.
#[derive(Debug, Default)]
struct Page {
    /// Its text in the editor, `None` when the server does not hold it.
    text: Option<String>,
    /// The version of the text.
    version: Option<i64>,
    /// The mistakes found by the last check.
    findings: Vec<Finding>,
    /// Whether the text or the settings may have changed since.
    is_stale: bool,
    /// Why the last check failed, if it did.
    failure: Option<String>,
}

impl Page {
    /// Take `text`, of the version `version`, as the text of the page.
    fn replace(&mut self, text: Option<String>, version: Option<i64>) {
        self.text = text;
        self.version = version;
        self.is_stale = true;
    }
}

/// The folders open in the editor, and the settings of the pages.
#[derive(Debug, Default)]
struct Folders {
    /// The folders, in the order of the editor.
    open: Vec<PathBuf>,
    /// The error of the settings of each folder of pages, for those that are wrong.
    errors: BTreeMap<PathBuf, String>,
}

impl Folders {
    /// Return what the page `uri` is formatted and checked with. When its settings are wrong,
    /// return `None`, and show the error once until it is corrected.
    ///
    /// The files are read again each time: what is on the disk is always what is used.
    fn layout(&mut self, uri: &str, output: &mut Output) -> Option<Layout> {
        let folder = match place_of(uri) {
            Some(path) => pages::folder_of(&path).to_path_buf(),
            None => match self.open.iter().find_map(|path| canonical(path)) {
                Some(folder) => folder,
                None => return Some(Layout::default()),
            },
        };
        match self.read(&folder) {
            Ok(layout) => {
                // A page of another folder may be closed since its error was shown.
                let mut errors = mem::take(&mut self.errors);
                errors.retain(|folder, error| self.read(folder).is_err_and(|now| now == *error));
                self.errors = errors;
                Some(layout)
            }
            Err(error) => {
                if !self.errors.values().any(|shown| *shown == error) {
                    output.show_error(&error);
                }
                self.errors.insert(folder, error);
                None
            }
        }
    }

    /// Return what the pages of `folder` are formatted and checked with, or what is wrong in their
    /// settings. The nearest of the open folders stands for the current folder of the command.
    fn read(&self, folder: &Path) -> Result<Layout, String> {
        let open = self.open.iter().filter_map(|path| canonical(path));
        let nearest = open
            .filter(|open| folder.starts_with(open))
            .max_by_key(|open| open.components().count());
        Layouts::in_folder(nearest, Choices::default())
            .of(folder, folder)
            .map_err(|broken| broken.to_string())
    }
}

/// The state of the server.
#[derive(Debug, Default)]
struct Server {
    /// How far the editor is.
    stage: Stage,
    /// What the editor supports.
    editor: Editor,
    /// The folders and the settings.
    folders: Folders,
    /// The files that the links lead to, as they were read.
    repositories: Repositories,
    /// The pages open, by their addresses.
    pages: BTreeMap<String, Page>,
    /// The messages to the editor.
    output: Output,
}

impl Server {
    /// Report a message that cannot be read, or that is none.
    fn reject(&mut self, failure: Failure) {
        if failure.code == wire::PARSE_ERROR {
            self.forget_texts();
        }
        self.output.answer(&Value::Null, Err(failure));
    }

    /// Forget the text of each page until the editor sends it again: the change of one may have
    /// been lost.
    fn forget_texts(&mut self) {
        for page in self.pages.values_mut() {
            page.replace(None, page.version);
        }
    }

    /// Take `message`. A panic in what it starts is an error of that message alone.
    fn receive(&mut self, message: Message) -> Next {
        let Message { id, method, params } = message;
        let Some(method) = method else {
            // An answer: the server asks for nothing it waits for.
            return Next::Message;
        };
        let result = caught(|| match &id {
            Some(id) => {
                let answer = self.request(&method, params);
                self.output.answer(id, answer);
                Next::Message
            }
            None => self.notification(&method, params),
        });
        result.unwrap_or_else(|message| {
            let message = format!("{method}: {message}");
            match &id {
                Some(id) => {
                    let failure = Failure::new(wire::INTERNAL_ERROR, message);
                    self.output.answer(id, Err(failure));
                }
                None => self.output.log(&message),
            }
            Next::Message
        })
    }

    /// Return the answer to the request `method`.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        match (self.stage, method) {
            (Stage::Started, "initialize") => self.initialize(read(params)?),
            (Stage::Started, _) => Err(Failure::new(
                wire::NOT_INITIALIZED,
                "the server is not initialized",
            )),
            (Stage::Stopped, _) => Err(Failure::new(
                wire::INVALID_REQUEST,
                "the server is shut down",
            )),
            (Stage::Running, "initialize") => Err(Failure::new(
                wire::INVALID_REQUEST,
                "the server is already initialized",
            )),
            (Stage::Running, "shutdown") => {
                self.stage = Stage::Stopped;
                Ok(Value::Null)
            }
            (Stage::Running, "textDocument/formatting") => {
                let about: wire::About = read(params)?;
                Ok(json!(self.format(&about.text_document.uri)))
            }
            (Stage::Running, "textDocument/codeAction") => Ok(self.actions(&read(params)?)),
            (Stage::Running, _) => Err(Failure::new(
                wire::METHOD_NOT_FOUND,
                format!("the server has no request {method}"),
            )),
        }
    }

    /// Take the notification `method`. One the server does not know is left alone.
    fn notification(&mut self, method: &str, params: Value) -> Next {
        if method == "exit" {
            return Next::Exit;
        }
        if self.stage != Stage::Running {
            return Next::Message;
        }
        let taken = match method {
            "initialized" => {
                self.watch_files();
                Ok(())
            }
            "textDocument/didOpen" => read(params).map(|open| self.open(open)),
            "textDocument/didChange" => read(params).map(|change| self.change(change)),
            "textDocument/didClose" => read(params).map(|about| self.close(&about)),
            // In an editor that watches no file, the settings and the other pages may have changed
            // too.
            "textDocument/didSave" | "workspace/didChangeWatchedFiles" => {
                self.check_again();
                Ok(())
            }
            "workspace/didChangeWorkspaceFolders" => {
                read(params).map(|change| self.change_folders(change))
            }
            _ => Ok(()),
        };
        if let Err(Failure { message, .. }) = taken {
            self.output.log(&format!("{method}: {message}"));
            self.forget_texts();
        }
        Next::Message
    }

    /// Return what the server does, once `params` give what the editor supports.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the answer to a request, as the others are"
    )]
    fn initialize(&mut self, params: wire::Initialize) -> Result<Value, Failure> {
        let has = |place: &str| params.capabilities.pointer(place) == Some(&Value::Bool(true));
        let encodings = params.capabilities.pointer("/general/positionEncodings");
        let encodings = encodings.and_then(Value::as_array).into_iter().flatten();
        self.editor = Editor {
            encoding: Encoding::among(encodings.filter_map(Value::as_str)),
            takes_versions: has("/workspace/workspaceEdit/documentChanges"),
            watches_files: has("/workspace/didChangeWatchedFiles/dynamicRegistration"),
        };
        let open = params.workspace_folders.unwrap_or_default().into_iter();
        let mut open: Vec<PathBuf> = open.filter_map(|folder| path_of(&folder.uri)).collect();
        if open.is_empty() {
            open.extend(params.root_uri.as_deref().and_then(path_of));
        }
        self.folders.open = open;
        self.stage = Stage::Running;
        Ok(json!({
            "capabilities": {
                "positionEncoding": self.editor.encoding.name(),
                "textDocumentSync": { "openClose": true, "change": FULL, "save": true },
                "documentFormattingProvider": true,
                "codeActionProvider": { "codeActionKinds": [QUICK_FIX] },
                "workspace": {
                    "workspaceFolders": { "supported": true, "changeNotifications": true },
                },
            },
            "serverInfo": { "name": NAME, "version": env!("CARGO_PKG_VERSION") },
        }))
    }

    /// Ask the editor to report a change of the files `WATCHED`, if it can.
    fn watch_files(&mut self) {
        if !self.editor.watches_files {
            return;
        }
        let watchers = WATCHED.map(|pattern| json!({ "globPattern": pattern }));
        let watched = json!({ "watchers": watchers });
        let registration = json!({
            "id": "files",
            "method": "workspace/didChangeWatchedFiles",
            "registerOptions": watched,
        });
        let params = json!({ "registrations": [registration] });
        self.output
            .request("watch-files", "client/registerCapability", &params);
    }

    /// Have every page checked again, with the files read again.
    fn check_again(&mut self) {
        self.repositories = Repositories::default();
        for page in self.pages.values_mut() {
            page.is_stale = true;
        }
    }

    /// Take the folders opened and closed.
    fn change_folders(&mut self, change: wire::FoldersChange) {
        let paths = |folders: Vec<wire::Folder>| -> Vec<PathBuf> {
            let folders = folders.iter();
            folders.filter_map(|folder| path_of(&folder.uri)).collect()
        };
        let removed = paths(change.event.removed);
        self.folders.open.retain(|open| !removed.contains(open));
        self.folders.open.extend(paths(change.event.added));
        self.check_again();
    }

    /// Take the page `open` holds, unless it is in another language.
    fn open(&mut self, open: wire::Open) {
        let document = open.text_document;
        if document.language_id.eq_ignore_ascii_case(LANGUAGE) {
            let mut page = Page::default();
            page.replace(Some(document.text), document.version);
            self.pages.insert(document.uri, page);
            self.repositories = Repositories::default();
        }
    }

    /// Take the text `change` gives. A change of a part of the page, which the server does not ask
    /// for, leaves it without its text.
    fn change(&mut self, change: wire::Change) {
        let Some(page) = self.pages.get_mut(&change.text_document.uri) else {
            return;
        };
        let text = change
            .content_changes
            .into_iter()
            .fold(page.text.take(), |_, content| {
                content.range.is_none().then_some(content.text)
            });
        page.replace(text, change.text_document.version);
    }

    /// Forget the page of `about`, and its mistakes in the editor.
    fn close(&mut self, about: &wire::About) {
        let uri = &about.text_document.uri;
        if self.pages.remove(uri).is_some() {
            let params = json!({ "uri": uri, "diagnostics": [] });
            self.output
                .notify("textDocument/publishDiagnostics", &params);
        }
    }

    /// Check each page that changed.
    fn refresh(&mut self) {
        if self.stage != Stage::Running {
            return;
        }
        let stale = self.pages.iter().filter(|(_, page)| page.is_stale);
        let stale: Vec<String> = stale.map(|(uri, _)| uri.clone()).collect();
        for uri in stale {
            if let Err(message) = caught(|| self.check(&uri)) {
                let name = name(&uri);
                self.output.log(&format!("{name}: not checked: {message}"));
            }
        }
    }

    /// Check the page `uri`, and send its mistakes to the editor. A failure is logged once.
    fn check(&mut self, uri: &str) {
        let Some(page) = self.pages.get_mut(uri) else {
            return;
        };
        page.is_stale = false;
        let layout = self.folders.layout(uri, &mut self.output);
        let found = match (&page.text, layout) {
            (Some(text), Some(layout)) => {
                let place = place_of(uri);
                find(text, place.as_deref(), &layout, &mut self.repositories)
            }
            (_, None) => Ok(Vec::new()),
            (None, Some(_)) => Err("the text of the page could not be read".to_owned()),
        };
        let (findings, failure) = match found {
            Ok(findings) => (findings, None),
            Err(failure) => (Vec::new(), Some(failure)),
        };
        if let Some(failure) = &failure
            && page.failure.as_ref() != Some(failure)
        {
            self.output
                .log(&format!("{}: not checked: {failure}", name(uri)));
        }
        page.findings = findings;
        page.failure = failure;
        let diagnostics = diagnostics(page, self.editor.encoding);
        let mut params = json!({ "uri": uri, "diagnostics": diagnostics });
        if let Some(version) = page.version {
            params["version"] = version.into();
        }
        self.output
            .notify("textDocument/publishDiagnostics", &params);
    }

    /// Return the edits that format the page `uri` as `markmot fmt` does, none when it is left as
    /// written. The reason goes to the log of the editor: with a page formatted at each save, a
    /// message on the screen would come back at each save.
    fn format(&mut self, uri: &str) -> Vec<Edit> {
        let Some(page) = self.pages.get(uri) else {
            return Vec::new();
        };
        let Some(layout) = self.folders.layout(uri, &mut self.output) else {
            return Vec::new();
        };
        let name = &name(uri);
        let left = |reason: &str| format!("{name}: {reason}; left as written");
        let Some(text) = &page.text else {
            self.output
                .log(&left("the text of the page could not be read"));
            return Vec::new();
        };
        if text.len() as u64 > pages::LIMIT {
            self.output.log(&left(&too_long()));
            return Vec::new();
        }
        if holds_conflict(text, &layout) {
            self.output
                .log(&left("the marks of a merge conflict are still in the page"));
            return Vec::new();
        }
        match format_page(text, &layout.settings, &layout.flavor) {
            Ok(formatted) => {
                if let Some(warning) = kept(name, &formatted) {
                    self.output.log(&warning);
                }
                edits(text, &formatted.text, self.editor.encoding)
            }
            Err(refusal) => {
                self.output.log(&describe(name, &refusal));
                Vec::new()
            }
        }
    }

    /// Return the actions for the mistakes of a page at the place `params` give.
    fn actions(&mut self, params: &wire::Actions) -> Value {
        let uri = &params.text_document.uri;
        let is_quick_fix = |kind: &String| kind.is_empty() || kind == QUICK_FIX;
        let only = params.context.only.as_deref();
        if !only.is_none_or(|kinds| kinds.iter().any(is_quick_fix)) {
            return json!([]);
        }
        if self.pages.get(uri).is_some_and(|page| page.is_stale) {
            self.check(uri);
        }
        let Some(page) = self.pages.get(uri).filter(|page| !page.findings.is_empty()) else {
            return json!([]);
        };
        let Some(text) = &page.text else {
            return json!([]);
        };
        let Some(layout) = self.folders.layout(uri, &mut self.output) else {
            return json!([]);
        };
        let path = place_of(uri);
        let deadline = Instant::now() + PATIENCE;
        let spans = spans(text, &page.findings, self.editor.encoding);
        // Each comment, with the mistakes it is offered for.
        let mut comments: Vec<(Insertion, &str, Vec<Value>)> = Vec::new();
        for (finding, span) in page.findings.iter().zip(spans) {
            if !span.touches(params.range) || Instant::now() > deadline {
                continue;
            }
            let find =
                |text: &str| find(text, path.as_deref(), &layout, &mut self.repositories).ok();
            let found = leave_out::comment(text, finding, &page.findings, &layout, find);
            let Some(comment) = found else {
                continue;
            };
            let mistake = diagnostic(finding, span);
            match comments.iter_mut().find(|(other, ..)| *other == comment) {
                Some((.., mistakes)) => mistakes.push(mistake),
                None => comments.push((comment, finding.check.name, vec![mistake])),
            }
        }
        let action = |(comment, check, mistakes): (Insertion, &str, Vec<Value>)| {
            let place = place(text, comment.offset, self.editor.encoding);
            let edit = Edit {
                range: Span {
                    start: place,
                    end: place,
                },
                new_text: comment.text,
            };
            json!({
                "title": format!("Leave out {check} in this block"),
                "kind": QUICK_FIX,
                "diagnostics": mistakes,
                "edit": self.workspace_edit(uri, page.version, &edit),
            })
        };
        comments.into_iter().map(action).collect()
    }

    /// Return `edit` as an edit of the page `uri`, for its version `version` alone where the editor
    /// supports it.
    fn workspace_edit(&self, uri: &str, version: Option<i64>, edit: &Edit) -> Value {
        if self.editor.takes_versions {
            let document = json!({ "uri": uri, "version": version });
            json!({ "documentChanges": [{ "textDocument": document, "edits": [edit] }] })
        } else {
            json!({ "changes": { uri: [edit] } })
        }
    }
}

/// Return the mistakes of the page `text`, checked with `layout`, or why it cannot be checked. Its
/// links to files are checked in `repositories` when `path`, a path without a link, is where it is.
/// Every check of the server goes through here.
fn find(
    text: &str,
    path: Option<&Path>,
    layout: &Layout,
    repositories: &mut Repositories,
) -> Result<Vec<Finding>, String> {
    if text.len() as u64 > pages::LIMIT {
        return Err(too_long());
    }
    repositories
        .check(path, text, layout)
        .map_err(|message| format!("stopped on a panic: {message}"))
}

/// Return what `run` returns, or the message of the panic that stops it.
fn caught<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(run)).map_err(|payload| {
        let message = panic_message(payload.as_ref());
        format!("stopped on a panic: {message}")
    })
}

/// Return the error of a page over `pages::LIMIT` bytes, which the command does not read either.
fn too_long() -> String {
    format!("over {} MiB", pages::LIMIT >> 20)
}

/// Return whether `text` holds a merge conflict, or lines that may be one below a block that is
/// never closed.
fn holds_conflict(text: &str, layout: &Layout) -> bool {
    let has = |mark: &str| lines(text).iter().any(|line| line.starts_with(mark));
    if !has("<<<<<<<") || !has(">>>>>>>") {
        return false;
    }
    let layout = Layout {
        checks: Checks::default(),
        ..layout.clone()
    };
    let signs = [
        "merge-marks",
        "fence-unclosed",
        "fence-nested",
        "comment-unclosed",
    ];
    // A page that cannot be checked is not known to be free of one.
    find(text, None, &layout, &mut Repositories::default()).map_or(true, |findings| {
        findings
            .iter()
            .any(|finding| signs.contains(&finding.check.name))
    })
}

/// Return the parameters `params` hold.
fn read<T: DeserializeOwned>(params: Value) -> Result<T, Failure> {
    serde_json::from_value(params)
        .map_err(|error| Failure::new(wire::INVALID_PARAMS, error.to_string()))
}

/// Return the path of the page `uri`, links followed, `None` for a page that has none.
fn place_of(uri: &str) -> Option<PathBuf> {
    path_of(uri).map(|path| resolved(&path))
}

/// Return the path of the folder `path`, links followed, `None` when it does not exist.
fn canonical(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// Return the name of the page `uri` in a message.
fn name(uri: &str) -> String {
    path_of(uri).map_or_else(|| uri.to_owned(), |path| path.display().to_string())
}

/// Return the position of the byte at `offset` in `text`, the start of a line, a byte order mark
/// aside.
fn place(text: &str, offset: usize, encoding: Encoding) -> Position {
    let above = lines(&text[..offset]);
    let last = above.last().filter(|line| !line.ends_with(['\n', '\r']));
    Position {
        line: above.len() - usize::from(last.is_some()),
        character: last.map_or(0, |mark| encoding.length(mark)),
    }
}

/// Return the mistakes of `page` as the editor shows them, their places counted in `encoding`.
fn diagnostics(page: &Page, encoding: Encoding) -> Vec<Value> {
    let text = page.text.as_deref().unwrap_or_default();
    let spans = spans(text, &page.findings, encoding);
    let pairs = page.findings.iter().zip(spans);
    pairs
        .map(|(finding, span)| diagnostic(finding, span))
        .collect()
}

/// Return the mistake `finding`, at `span`, as the editor shows it.
fn diagnostic(finding: &Finding, span: Span) -> Value {
    let Finding { message, fix, .. } = finding;
    json!({
        "range": span,
        "severity": WARNING,
        "code": finding.check.name,
        "codeDescription": { "href": CHECKS_PAGE },
        "source": NAME,
        "message": escaped(&format!("{message}; fix: {fix}")),
    })
}
