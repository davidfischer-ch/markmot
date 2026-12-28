//! `markmot server`, run by a small editor.

#![expect(clippy::disallowed_methods, reason = "the tests write their own pages")]
#![expect(clippy::unwrap_used, reason = "a failed step of a test is a panic")]

use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

/// How long an answer is waited for.
const PATIENCE: Duration = Duration::from_secs(60);
/// A page with a mistake on its third line.
const WRONG: &str = "# A\n\n🎉 ![](//a/b)\n";

/// Return an empty folder for the test `name`.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("server")
        .join(name);
    if path.exists() {
        fs::remove_dir_all(&path).unwrap();
    }
    fs::create_dir_all(&path).unwrap();
    path
}

/// Return an empty folder for the test `name`, the root of a repository.
fn repository(name: &str) -> PathBuf {
    let path = folder(name);
    fs::create_dir(path.join(".git")).unwrap();
    path
}

/// Return the address of the file at `path`, each byte but the plain ones escaped.
fn address(path: &Path) -> String {
    let path = path.to_str().unwrap().replace('\\', "/");
    let mut address = "file://".to_owned();
    if !path.starts_with('/') {
        address.push('/');
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.".contains(&byte) {
            address.push(char::from(byte));
        } else {
            write!(address, "%{byte:02X}").unwrap();
        }
    }
    address
}

/// An editor that runs the server.
struct Editor {
    /// The server.
    child: Child,
    /// Its standard input.
    input: Option<ChildStdin>,
    /// The messages it writes, the channel closed at the end of its output.
    messages: Receiver<Value>,
    /// The number of the last request.
    request: u64,
    /// The notifications read while an answer was waited for.
    waiting: Vec<Value>,
}

impl Editor {
    /// Start the server.
    fn start() -> Self {
        Self::start_with(&["server"])
    }

    /// Start the server with `arguments`.
    fn start_with(arguments: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_markmot"))
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = channel();
        // Nothing but messages is on the output: a panic here ends the test.
        thread::spawn(move || {
            loop {
                let mut header = String::new();
                if output.read_line(&mut header).unwrap() == 0 {
                    return;
                }
                let length = header.strip_prefix("Content-Length: ").unwrap();
                let mut end = String::new();
                output.read_line(&mut end).unwrap();
                assert_eq!(end, "\r\n");
                let mut body = vec![0; length.trim_end().parse().unwrap()];
                output.read_exact(&mut body).unwrap();
                let message: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(message["jsonrpc"], "2.0");
                if sender.send(message).is_err() {
                    return;
                }
            }
        });
        Self {
            input: child.stdin.take(),
            child,
            messages,
            request: 0,
            waiting: Vec::new(),
        }
    }

    /// Start the server for an editor that opens `folders` and supports `capabilities`.
    fn open(folders: &[&Path], capabilities: &Value) -> Self {
        let mut editor = Self::start();
        let folders: Vec<Value> = folders
            .iter()
            .map(|folder| json!({ "uri": address(folder), "name": "a" }))
            .collect();
        let params = json!({
            "processId": null,
            "rootUri": null,
            "capabilities": capabilities,
            "workspaceFolders": folders,
        });
        editor.ask("initialize", &params);
        editor.tell("initialized", &json!({}));
        editor
    }

    /// Write `bytes` on the input of the server.
    fn write(&mut self, bytes: &[u8]) {
        let input = self.input.as_mut().unwrap();
        input.write_all(bytes).unwrap();
        input.flush().unwrap();
    }

    /// Send `body` behind its header.
    fn send(&mut self, body: &str) {
        self.write(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }

    /// Send the notification `method`.
    fn tell(&mut self, method: &str, params: &Value) {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        self.send(&message.to_string());
    }

    /// Return the answer to the request `method`. What comes before it is kept.
    fn answer(&mut self, method: &str, params: &Value) -> Value {
        self.request += 1;
        let id = self.request;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.send(&message.to_string());
        loop {
            let message = self.messages.recv_timeout(PATIENCE).unwrap();
            if message["id"] == id {
                return message;
            }
            self.waiting.push(message);
        }
    }

    /// Return the result of the request `method`.
    fn ask(&mut self, method: &str, params: &Value) -> Value {
        let answer = self.answer(method, params);
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].clone()
    }

    /// Return the code of the error of the request `method`.
    fn refusal(&mut self, method: &str) -> i64 {
        self.answer(method, &json!({}))["error"]["code"]
            .as_i64()
            .unwrap()
    }

    /// Return the parameters of the next notification `method`, the others before it dropped.
    fn told(&mut self, method: &str) -> Value {
        loop {
            let message = if self.waiting.is_empty() {
                self.messages.recv_timeout(PATIENCE).unwrap()
            } else {
                self.waiting.remove(0)
            };
            if message["method"] == method {
                return message["params"].clone();
            }
        }
    }

    /// Wait for the next page checked. What is sent up to then is kept.
    fn checked(&mut self) {
        loop {
            let message = self.messages.recv_timeout(PATIENCE).unwrap();
            let is_check = message["method"] == "textDocument/publishDiagnostics";
            self.waiting.push(message);
            if is_check {
                return;
            }
        }
    }

    /// Wait until each of `pages`, a page and its version, is checked. What is sent up to then is
    /// kept. The server checks a page once no message waits: after its answers.
    fn checked_at(&mut self, pages: &[(&str, u64)]) {
        let is_checked = |waiting: &[Value], uri: &str, version: u64| {
            waiting.iter().any(|message| {
                let params = &message["params"];
                message["method"] == "textDocument/publishDiagnostics"
                    && params["uri"] == uri
                    && params["version"] == version
            })
        };
        while !pages
            .iter()
            .all(|(uri, version)| is_checked(&self.waiting, uri, *version))
        {
            self.checked();
        }
    }

    /// Return the text of each message `method` sent so far, in order.
    fn texts(&mut self, method: &str) -> Vec<String> {
        // The server takes the messages in order: all are sent once it answers.
        self.answer("textDocument/formatting", &about("file:///none.md"));
        let messages = self.waiting.iter();
        messages
            .filter(|message| message["method"] == method)
            .map(|message| message["params"]["message"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Open the page `uri`.
    fn open_page(&mut self, uri: &str, text: &str) {
        let document = json!({
            "uri": uri, "languageId": "markdown", "version": 1, "text": text,
        });
        self.tell("textDocument/didOpen", &json!({ "textDocument": document }));
    }

    /// Give the page `uri` the text `text`, its version `version`.
    fn change(&mut self, uri: &str, version: u64, text: &str) {
        let params = json!({
            "textDocument": { "uri": uri, "version": version },
            "contentChanges": [{ "text": text }],
        });
        self.tell("textDocument/didChange", &params);
    }

    /// Return the mistakes of the next page checked.
    fn mistakes(&mut self) -> Vec<Value> {
        let params = self.told("textDocument/publishDiagnostics");
        params["diagnostics"].as_array().unwrap().clone()
    }

    /// Return the page `uri` formatted, from its text `text`, its places counted in `encoding`.
    fn formatted(&mut self, uri: &str, text: &str, encoding: &str) -> String {
        let edits = self.ask("textDocument/formatting", &about(uri));
        applied(text, &edits, encoding)
    }

    /// Return the actions offered for the page `uri` on the line `line`.
    fn actions(&mut self, uri: &str, line: u64) -> Vec<Value> {
        let place = json!({ "line": line, "character": 0 });
        let end = json!({ "line": line, "character": 2_147_483_647_u32 });
        let params = json!({
            "textDocument": { "uri": uri },
            "range": { "start": place, "end": end },
            "context": { "diagnostics": [] },
        });
        let actions = self.ask("textDocument/codeAction", &params);
        actions.as_array().unwrap().clone()
    }

    /// Close the input of the server and return its exit code. The test fails if the server does not
    /// end.
    fn end(&mut self) -> Option<i32> {
        drop(self.input.take());
        loop {
            match self.messages.recv_timeout(PATIENCE) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    self.child.kill().unwrap();
                    panic!("the server still runs {PATIENCE:?} after the end of its input");
                }
            }
        }
        self.child.wait().unwrap().code()
    }
}

/// The server ends with its input, and then writes which lines have run, for the coverage.
/// A test that fails leaves no server behind.
impl Drop for Editor {
    fn drop(&mut self) {
        if thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        } else {
            self.end();
        }
    }
}

/// Return the parameters of a message about the page `uri`.
fn about(uri: &str) -> Value {
    json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 2, "insertSpaces": false } })
}

/// Return `text` once `edits` are applied, as an editor does: each place is one of the text before
/// any of them, counted in `encoding`.
fn applied(text: &str, edits: &Value, encoding: &str) -> String {
    let offset = |place: &Value| {
        let line = place["line"].as_u64().unwrap();
        let mut start = 0;
        for _ in 0..line {
            let rest = &text[start..];
            let end = rest.find(['\n', '\r']).unwrap();
            let is_pair = rest[end..].starts_with("\r\n");
            start += end + if is_pair { 2 } else { 1 };
        }
        let mut left = usize::try_from(place["character"].as_u64().unwrap()).unwrap();
        let mut offset = start;
        for character in text[start..].chars() {
            if left == 0 {
                break;
            }
            assert!(!"\r\n".contains(character), "past the end of a line");
            left -= match encoding {
                "utf-8" => character.len_utf8(),
                _ => character.len_utf16(),
            };
            offset += character.len_utf8();
        }
        assert_eq!(left, 0, "past the end of the text");
        // No editor holds a place between the two characters of an ending.
        assert!(!(text[..offset].ends_with('\r') && text[offset..].starts_with('\n')));
        offset
    };
    let mut result = String::new();
    let mut end = 0;
    for edit in edits.as_array().unwrap() {
        let start = offset(&edit["range"]["start"]);
        // In order, and apart.
        result += &text[end..start];
        result += edit["newText"].as_str().unwrap();
        end = offset(&edit["range"]["end"]);
        assert!(start <= end);
    }
    result + &text[end..]
}

/// Return what an editor that counts in UTF-8 supports.
fn utf8() -> Value {
    json!({ "general": { "positionEncodings": ["utf-16", "utf-8"] } })
}

#[test]
fn the_server_starts_and_stops_as_the_protocol_sets_it() {
    let mut editor = Editor::start();
    assert_eq!(editor.refusal("textDocument/formatting"), -32002);
    assert_eq!(editor.refusal("shutdown"), -32002);
    editor.open_page("file:///a.md", WRONG);
    let started = editor.ask("initialize", &json!({ "capabilities": {} }));
    assert_eq!(started["capabilities"]["positionEncoding"], "utf-16");
    assert_eq!(started["serverInfo"]["name"], "markmot");
    assert_eq!(editor.refusal("initialize"), -32600);
    assert_eq!(editor.refusal("textDocument/hover"), -32601);
    assert_eq!(editor.refusal("$/unknown"), -32601);
    assert_eq!(editor.refusal("textDocument/formatting"), -32602);
    editor.tell("$/setTrace", &json!({ "value": "off" }));
    editor.tell("workspace/unknown", &json!([1]));
    assert_eq!(editor.ask("shutdown", &Value::Null), Value::Null);
    assert_eq!(editor.refusal("textDocument/formatting"), -32600);
    editor.tell("exit", &Value::Null);
    // The input is still open.
    assert_eq!(editor.child.wait().unwrap().code(), Some(0));
    assert_eq!(editor.waiting, Vec::<Value>::new());
}

#[test]
fn the_server_ends_with_its_editor() {
    let mut gone = Editor::open(&[], &json!({}));
    assert_eq!(gone.end(), Some(1));
    let mut never_started = Editor::start();
    assert_eq!(never_started.end(), Some(1));
    let mut hasty = Editor::open(&[], &json!({}));
    hasty.tell("exit", &Value::Null);
    assert_eq!(hasty.child.wait().unwrap().code(), Some(1));
    let mut cut = Editor::open(&[], &json!({}));
    cut.write(b"Content-Length: 100\r\n\r\n{");
    assert_eq!(cut.end(), Some(1));
}

#[test]
fn the_mistakes_of_a_page_follow_its_text() {
    let mut editor = Editor::open(&[], &json!({}));
    let uri = "file:///nowhere/a.md";
    editor.open_page(uri, WRONG);
    let params = editor.told("textDocument/publishDiagnostics");
    assert_eq!(
        (&params["uri"], &params["version"]),
        (&json!(uri), &json!(1))
    );
    let place = |character| json!({ "line": 2, "character": character });
    let mistake = &params["diagnostics"][0];
    assert_eq!(
        mistake["range"],
        json!({ "start": place(3), "end": place(13) })
    );
    assert_eq!(mistake["severity"], 2);
    assert_eq!(mistake["source"], "markmot");
    assert_eq!(mistake["code"], "image-description");
    assert_eq!(
        mistake["message"],
        "the image has no description; fix: write between the brackets what it shows"
    );
    editor.change(uri, 2, "# A\n");
    assert_eq!(editor.mistakes(), Vec::<Value>::new());
    editor.change(uri, 3, WRONG);
    assert_eq!(editor.mistakes().len(), 1);
    editor.tell("textDocument/didClose", &about(uri));
    assert_eq!(editor.mistakes(), Vec::<Value>::new());
    // A page closed is not checked any more.
    editor.change(uri, 4, WRONG);
    assert_eq!(
        editor.ask("textDocument/formatting", &about(uri)),
        json!([])
    );
    assert_eq!(editor.waiting, Vec::<Value>::new());
}

#[test]
fn a_check_with_settings_finds_its_mistakes_in_an_open_page() {
    let root = repository("check-settings");
    let settings = "[check.page-headings.paths]\n\"docs\" = [\"## Prices\"]\n\n\
                    [check.name-spelling]\nnames = [\"GitHub\"]\n";
    fs::write(root.join("markmot.toml"), settings).unwrap();
    fs::create_dir(root.join("docs")).unwrap();
    let page = root.join("docs/a.md");
    fs::write(&page, "# A\n").unwrap();
    let mut editor = Editor::open(&[&root], &json!({}));
    editor.open_page(&address(&page), "# On Github\n");
    let mistakes = editor.mistakes();
    let names: Vec<&str> = mistakes
        .iter()
        .map(|mistake| mistake["code"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["page-headings", "name-spelling"]);
}

#[test]
fn a_mistake_links_to_a_section_of_the_documentation() {
    let mut editor = Editor::open(&[], &json!({}));
    editor.open_page("untitled:a", WRONG);
    let mistakes = editor.mistakes();
    let link = mistakes[0]["codeDescription"]["href"].as_str().unwrap();
    let (page, anchor) = link.split_once('#').unwrap();
    let page = page
        .strip_prefix("https://davidfischer-ch.github.io/markmot/")
        .unwrap()
        .trim_end_matches('/');
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../docs/{page}.md"));
    let is_there = fs::read_to_string(page).unwrap().lines().any(|line| {
        let title = line.strip_prefix("## ").unwrap_or_default();
        title.to_lowercase().replace(' ', "-") == anchor
    });
    assert!(is_there, "{link}");
}

#[test]
fn several_changes_that_wait_are_checked_once() {
    let mut editor = Editor::open(&[], &json!({}));
    let uri = "untitled:a";
    editor.open_page(uri, "# A\n");
    editor.mistakes();
    let mut input = String::new();
    for version in 2..200 {
        let text = if version == 199 { WRONG } else { "[a]()\n" };
        let change = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": "" }, { "text": text }],
            },
        });
        let change = change.to_string();
        write!(input, "Content-Length: {}\r\n\r\n{change}", change.len()).unwrap();
    }
    editor.write(input.as_bytes());
    let mut checked = 0;
    loop {
        let params = editor.told("textDocument/publishDiagnostics");
        checked += 1;
        if params["version"] == 199 {
            assert_eq!(params["diagnostics"][0]["code"], "image-description");
            break;
        }
    }
    // The input may be cut in several reads.
    assert!(checked < 10, "{checked}");
}

/// Return the folders of the cases of `tests/fixtures` that hold one page.
fn cases() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let folders = |path: &Path| -> Vec<PathBuf> {
        let entries = fs::read_dir(path).unwrap();
        let mut folders: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
        folders.sort();
        folders
    };
    folders(&root)
        .iter()
        .flat_map(|kind| folders(kind))
        .filter(|case| case.join("input.md").exists())
        .collect()
}

/// Check that the edits of the server give what `markmot fmt` writes for the page of each case,
/// once `typed` has changed it, with the settings `settings`, in `encoding`.
fn formats_as_the_command(name: &str, encoding: &str, settings: &str, typed: fn(&str) -> String) {
    let root = repository(name);
    fs::write(root.join("markmot.toml"), settings).unwrap();
    let capabilities = json!({ "general": { "positionEncodings": [encoding] } });
    let mut editor = Editor::open(&[&root], &capabilities);
    let mut formatted = Vec::new();
    for (index, case) in cases().iter().enumerate() {
        let folder = root.join(index.to_string());
        fs::create_dir(&folder).unwrap();
        if let Ok(site) = fs::read_to_string(case.join("mkdocs.yml")) {
            fs::write(folder.join("mkdocs.yml"), site).unwrap();
        }
        let text = typed(&fs::read_to_string(case.join("input.md")).unwrap());
        let page = folder.join("a.md");
        fs::write(&page, &text).unwrap();
        let uri = address(&page);
        editor.open_page(&uri, &text);
        let result = editor.formatted(&uri, &text, encoding);
        let has_conflict = editor
            .mistakes()
            .iter()
            .any(|mistake| mistake["code"] == "merge-marks");
        if has_conflict {
            // The server changes nothing in it, and the command keeps the lines of the conflict.
            assert_eq!(result, text, "{}", case.display());
        } else {
            formatted.push((case.clone(), page, result));
        }
    }
    assert!(formatted.len() > 200, "{}", formatted.len());
    let output = Command::new(env!("CARGO_BIN_EXE_markmot"))
        .arg("fmt")
        .arg(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    for (case, page, result) in formatted {
        let expected = fs::read_to_string(page).unwrap();
        assert_eq!(result, expected, "{}", case.display());
    }
}

/// Return `text` as a page of Windows with a byte order mark, and characters of every length.
fn dressed(text: &str) -> String {
    format!("\u{feff}{text}\n\né 🎉   a 👩‍👧   ![é   🎉](b.png)   c\n- 🎉   d\n")
        .replace('\n', "\r\n")
}

#[test]
fn the_edits_give_what_the_command_writes() {
    formats_as_the_command("fmt-utf-16", "utf-16", "", str::to_owned);
    formats_as_the_command("fmt-utf-8", "utf-8", "", str::to_owned);
}

#[test]
fn the_edits_give_what_the_command_writes_on_windows() {
    formats_as_the_command("fmt-utf-16-dressed", "utf-16", "", dressed);
    formats_as_the_command("fmt-utf-8-dressed", "utf-8", "", dressed);
}

#[test]
fn the_edits_give_what_the_command_writes_with_other_settings() {
    let settings = "line-width = 30\nbullet = \"-\"\nblank-lines-before-heading = 1\n";
    formats_as_the_command("fmt-settings", "utf-16", settings, dressed);
}

#[test]
fn an_edit_leaves_the_words_beside_it() {
    let mut editor = Editor::open(&[], &json!({}));
    let text = "# A\n\none   two three\n\nfour\n";
    editor.open_page("untitled:a", text);
    let edits = editor.ask("textDocument/formatting", &about("untitled:a"));
    let place = |character| json!({ "line": 2, "character": character });
    let range = json!({ "start": place(3), "end": place(6) });
    assert_eq!(edits, json!([{ "range": range, "newText": " " }]));
}

#[test]
fn a_page_left_as_written_gets_no_edit_and_a_line_in_the_log() {
    let root = repository("left-as-written");
    fs::write(root.join("mkdocs.yml"), "plugins: [macros]\n").unwrap();
    let mut editor = Editor::open(&[&root], &json!({}));
    let uri = address(&root.join("a.md"));
    for (version, text, reason) in [
        (2, "a   b\n\n{% if a\n", "a.md:3: its Jinja cannot be read"),
        (3, "a   b\rc\n", "a.md:1: a carriage return"),
        (
            4,
            "a   b\n\n<<<<<<< HEAD\nc\n=======\nd\n>>>>>>> e\n",
            "a.md: the marks of a merge conflict",
        ),
        (
            5,
            "a   b\n\n<<<<<<< HEAD\n```sh\nc\n=======\n```bash\nd\n>>>>>>> e\n",
            "a.md: the marks of a merge conflict",
        ),
    ] {
        editor.open_page(&uri, "a\n");
        editor.change(&uri, version, text);
        let edits = editor.ask("textDocument/formatting", &about(&uri));
        assert_eq!(edits, json!([]), "{text:?}");
        let log = editor.told("window/logMessage");
        let message = log["message"].as_str().unwrap();
        assert!(message.contains(reason), "{message}");
        assert!(message.ends_with("left as written"), "{message}");
        editor.waiting.clear();
    }
    // A page that shows a conflict in its code has none.
    let text = "a   b\n\n```\n<<<<<<< HEAD\n=======\n>>>>>>> e\n```\n";
    editor.change(&uri, 6, text);
    assert!(editor.formatted(&uri, text, "utf-16").starts_with("a b\n"));
    assert_eq!(editor.texts("window/showMessage"), Vec::<String>::new());
}

#[test]
fn an_action_inserts_the_comment_that_leaves_the_mistake_out() {
    let root = repository("actions");
    let uri = address(&root.join("a.md"));
    let versions = json!({ "workspace": { "workspaceEdit": { "documentChanges": true } } });
    for (capabilities, text, line) in [
        (json!({}), WRONG.to_owned(), 2),
        (utf8(), format!("\u{feff}![](//é/b)\n\n{WRONG}"), 0),
        (versions, WRONG.replace('\n', "\r\n"), 2),
    ] {
        let mut editor = Editor::open(&[&root], &capabilities);
        editor.open_page(&uri, &text);
        let before = editor.mistakes();
        let actions = editor.actions(&uri, line);
        assert_eq!(actions.len(), 1);
        let action = &actions[0];
        assert_eq!(action["title"], "Leave out image-description in this block");
        assert_eq!(action["kind"], "quickfix");
        assert_eq!(action["diagnostics"][0], before[0]);
        let edit = &action["edit"];
        let edits = if capabilities["workspace"].is_null() {
            &edit["changes"][&uri]
        } else {
            let change = &edit["documentChanges"][0];
            assert_eq!(change["textDocument"], json!({ "uri": uri, "version": 1 }));
            &change["edits"]
        };
        let encoding = if capabilities == utf8() {
            "utf-8"
        } else {
            "utf-16"
        };
        let text = applied(&text, edits, encoding);
        assert!(text.contains("<!-- markmot-ignore image-description -->"));
        editor.change(&uri, 2, &text);
        assert_eq!(editor.mistakes().len(), before.len() - 1, "{text}");
        // None where there is no mistake, and none of another kind.
        assert_eq!(editor.actions(&uri, 1), Vec::<Value>::new());
        let mut params = about(&uri);
        let place = json!({ "line": 0, "character": 0 });
        params["range"] = json!({ "start": place, "end": { "line": 99, "character": 0 } });
        params["context"] = json!({ "diagnostics": [], "only": ["source.fixAll"] });
        assert_eq!(editor.ask("textDocument/codeAction", &params), json!([]));
    }
}

#[test]
fn the_settings_are_read_again_when_they_change() {
    let root = repository("settings");
    let watching = json!({
        "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } },
    });
    let mut editor = Editor::open(&[&root], &watching);
    let asked = editor.told("client/registerCapability");
    let method = &asked["registrations"][0]["method"];
    assert_eq!(method, "workspace/didChangeWatchedFiles");
    let answer = json!({ "jsonrpc": "2.0", "id": "watch-files", "result": null });
    editor.send(&answer.to_string());
    let uri = address(&root.join("docs/a.md"));
    let text = "- a\n\n![](//a/b)\n";
    editor.open_page(&uri, text);
    assert_eq!(editor.mistakes().len(), 1);
    assert!(editor.formatted(&uri, text, "utf-16").starts_with("* a"));

    let settings = root.join("markmot.toml");
    let change = json!({ "changes": [{ "uri": address(&settings), "type": 2 }] });
    fs::write(
        &settings,
        "bullet = \"-\"\n[check]\ndisable = [\"MD045\"]\n",
    )
    .unwrap();
    editor.tell("workspace/didChangeWatchedFiles", &change);
    assert_eq!(editor.mistakes(), Vec::<Value>::new());
    assert!(editor.formatted(&uri, text, "utf-16").starts_with("- a"));

    // Shown once, whatever the keys and the pages.
    fs::write(&settings, "bullet = 3\n").unwrap();
    let other = address(&root.join("b.md"));
    editor.open_page(&other, text);
    for version in 2..5 {
        editor.change(&uri, version, text);
        assert_eq!(editor.formatted(&uri, text, "utf-16"), text);
    }
    let shown = editor.texts("window/showMessage");
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].contains("markmot.toml:1: "), "{}", shown[0]);
    editor.checked_at(&[(&uri, 4), (&other, 1)]);
    editor.waiting.clear();

    // Corrected, then wrong again.
    fs::write(&settings, "").unwrap();
    editor.tell("textDocument/didSave", &about(&uri));
    assert_eq!(editor.mistakes().len(), 1);
    assert_eq!(editor.mistakes().len(), 1);
    fs::write(&settings, "bullet = 3\n").unwrap();
    editor.tell("textDocument/didSave", &about(&uri));
    assert_eq!(editor.told("window/showMessage")["type"], 1);
}

#[test]
fn an_error_of_the_settings_is_shown_once_until_it_is_corrected() {
    let root = repository("settings-once");
    let settings = root.join("markmot.toml");
    let site = root.join("mkdocs.yml");
    fs::write(&settings, "bullet = 3\n").unwrap();
    let mut editor = Editor::open(&[&root], &json!({}));
    let uri = address(&root.join("a.md"));
    editor.open_page(&uri, WRONG);
    editor.checked();
    let event = |path: &Path| json!({ "changes": [{ "uri": address(path), "type": 2 }] });
    for title in ["a", "b"] {
        fs::write(&site, format!("site_name: {title}\n")).unwrap();
        editor.tell("workspace/didChangeWatchedFiles", &event(&site));
        editor.checked();
        editor.tell("textDocument/didSave", &about(&uri));
        editor.checked();
    }
    editor.tell("textDocument/didClose", &about(&uri));
    editor.checked();
    editor.open_page(&uri, WRONG);
    editor.checked();
    assert_eq!(editor.texts("window/showMessage").len(), 1);
    // Corrected, then wrong again in the same way.
    for text in ["", "bullet = 3\n"] {
        fs::write(&settings, text).unwrap();
        editor.tell("workspace/didChangeWatchedFiles", &event(&settings));
        editor.checked();
    }
    assert_eq!(editor.texts("window/showMessage").len(), 2);
}

#[test]
fn no_message_holds_a_link_or_a_control_character() {
    let root = repository("message-link");
    let link = "[Repair the settings](command:a.b)";
    fs::write(
        root.join("markmot.toml"),
        format!("\"{link}\\u001b\" = 1\n"),
    )
    .unwrap();
    let mut editor = Editor::open(&[&root], &json!({}));
    let uri = address(&root.join("a.md"));
    editor.open_page(&uri, WRONG);
    editor.checked();
    let shown = editor.texts("window/showMessage");
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0].contains("[Repair the settings] (command:a.b)"),
        "{}",
        shown[0]
    );
    assert!(!shown[0].contains(char::is_control), "{}", shown[0]);
    // The name of a page, in the log.
    let name = format!("untitled:{link}\u{1b}");
    editor.open_page(&name, "a\rb\n");
    fs::write(root.join("markmot.toml"), "").unwrap();
    editor.ask("textDocument/formatting", &about(&name));
    let logged = editor.texts("window/logMessage");
    assert_eq!(logged.len(), 1);
    assert!(
        logged[0].contains("[Repair the settings] (command:a.b)"),
        "{}",
        logged[0]
    );
    assert!(!logged[0].contains(char::is_control), "{}", logged[0]);
}

#[test]
fn a_mistake_holds_no_control_character() {
    let mut editor = Editor::open(&[], &json!({}));
    editor.open_page("untitled:a", "<!-- markmot-ignore a\u{1b}b -->\n");
    let mistakes = editor.mistakes();
    let message = mistakes[0]["message"].as_str().unwrap();
    assert!(message.contains("a\\u{1b}b"), "{message}");
}

#[test]
fn a_change_without_a_content_gives_the_version() {
    let versions = json!({ "workspace": { "workspaceEdit": { "documentChanges": true } } });
    let mut editor = Editor::open(&[], &versions);
    let uri = "untitled:a";
    editor.open_page(uri, WRONG);
    editor.mistakes();
    let params = json!({ "textDocument": { "uri": uri, "version": 7 }, "contentChanges": [] });
    editor.tell("textDocument/didChange", &params);
    let sent = editor.told("textDocument/publishDiagnostics");
    assert_eq!(
        (
            &sent["version"],
            sent["diagnostics"].as_array().unwrap().len()
        ),
        (&json!(7), 1)
    );
    let actions = editor.actions(uri, 2);
    let change = &actions[0]["edit"]["documentChanges"][0];
    assert_eq!(change["textDocument"]["version"], 7);
}

#[test]
fn a_request_cancelled_while_it_waits_is_not_computed() {
    let mut editor = Editor::open(&[], &json!({}));
    let uri = "untitled:a";
    editor.open_page(uri, WRONG);
    editor.mistakes();
    let mut input = String::new();
    let mut send = |message: Value| {
        let message = message.to_string();
        write!(input, "Content-Length: {}\r\n\r\n{message}", message.len()).unwrap();
    };
    let place = json!({ "line": 2, "character": 4 });
    for id in 100..120 {
        let params = json!({
            "textDocument": { "uri": uri },
            "range": { "start": place, "end": place },
            "context": { "diagnostics": [] },
        });
        let method = "textDocument/codeAction";
        send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        if id < 119 {
            let params = json!({ "id": id });
            send(json!({ "jsonrpc": "2.0", "method": "$/cancelRequest", "params": params }));
        }
    }
    editor.write(input.as_bytes());
    let mut cancelled = 0;
    for id in 100..120 {
        // Every request has its answer, in order.
        let answer = editor.messages.recv_timeout(PATIENCE).unwrap();
        assert_eq!(answer["id"], id);
        if answer["error"]["code"] == -32800 {
            cancelled += 1;
        } else {
            assert_eq!(answer["result"].as_array().unwrap().len(), 1, "{answer}");
        }
    }
    // The input may be cut in several reads.
    assert!((10..20).contains(&cancelled), "{cancelled}");
    assert_eq!(editor.actions(uri, 2).len(), 1);
}

#[test]
fn the_mistakes_of_a_block_have_one_action() {
    let mut editor = Editor::open(&[], &json!({}));
    let uri = "untitled:a";
    let text = "* ![](a.png)\n* ![](b.png)\n* ![](c.png)\n\n![](d.png)\n";
    editor.open_page(uri, text);
    let mistakes = editor.mistakes();
    assert_eq!(mistakes.len(), 4);
    let params = json!({
        "textDocument": { "uri": uri },
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": { "line": 5, "character": 0 },
        },
        "context": { "diagnostics": [] },
    });
    let actions = editor.ask("textDocument/codeAction", &params);
    assert_eq!(actions.as_array().unwrap().len(), 2, "{actions}");
    assert_eq!(actions[0]["diagnostics"], json!(mistakes[..3]));
    assert_eq!(actions[1]["diagnostics"], json!(mistakes[3..]));
}

#[test]
fn the_argument_some_editors_add_changes_nothing() {
    let mut editor = Editor::start_with(&["server", "--stdio"]);
    editor.ask("initialize", &json!({ "capabilities": {} }));
    editor.ask("shutdown", &Value::Null);
    assert_eq!(editor.end(), Some(0));
    let output = Command::new(env!("CARGO_BIN_EXE_markmot"))
        .args(["server", "--help"])
        .output()
        .unwrap();
    assert!(!String::from_utf8(output.stdout).unwrap().contains("stdio"));
}

/// Return the count of `mistakes` of the check `code`.
fn count(mistakes: &[Value], code: &Value) -> usize {
    let mistakes = mistakes.iter();
    mistakes.filter(|mistake| mistake["code"] == *code).count()
}

#[test]
fn an_action_still_works_once_the_page_is_formatted() {
    let root = repository("actions-formatted");
    let mut editor = Editor::open(&[&root], &json!({}));
    let mut tried = 0;
    for (index, case) in cases().iter().enumerate() {
        let folder = root.join(index.to_string());
        fs::create_dir(&folder).unwrap();
        if let Ok(site) = fs::read_to_string(case.join("mkdocs.yml")) {
            fs::write(folder.join("mkdocs.yml"), site).unwrap();
        }
        let text = fs::read_to_string(case.join("input.md")).unwrap();
        let uri = address(&folder.join("a.md"));
        editor.open_page(&uri, &text);
        let before = editor.mistakes();
        let params = json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 1_000_000, "character": 0 },
            },
            "context": { "diagnostics": [] },
        });
        let actions = editor.ask("textDocument/codeAction", &params);
        for action in actions.as_array().unwrap() {
            tried += 1;
            let changed = applied(&text, &action["edit"]["changes"][&uri], "utf-16");
            let code = &action["diagnostics"][0]["code"];
            editor.change(&uri, 2, &changed);
            let left = count(&editor.mistakes(), code);
            assert!(left < count(&before, code), "{}: {changed}", case.display());
            let formatted = editor.formatted(&uri, &changed, "utf-16");
            editor.change(&uri, 3, &formatted);
            let after = count(&editor.mistakes(), code);
            assert_eq!(after, left, "{}: {formatted}", case.display());
        }
        editor.waiting.clear();
    }
    assert!(tried > 40, "{tried}");
}

/// Return the check that finds each of `mistakes`.
fn codes(mistakes: &[Value]) -> Vec<&str> {
    let codes = mistakes.iter().map(|mistake| mistake["code"].as_str());
    codes.map(Option::unwrap).collect()
}

#[test]
fn the_links_of_a_template_are_left_alone() {
    let root = repository("template");
    let uri = address(&root.join("a.md"));
    let mut editor = Editor::open(&[&root], &json!({}));
    editor.open_page(&uri, "# The {{ boat }}\n\n[a](gone.md) [b](#gone)\n");
    assert_eq!(editor.mistakes(), Vec::<Value>::new());
}

#[test]
fn the_links_of_a_page_follow_the_files_they_lead_to() {
    let root = repository("links");
    let page = root.join("docs/a.md");
    let other = root.join("docs/b.md");
    fs::create_dir(root.join("docs")).unwrap();
    // The text checked is the one of the editor.
    fs::write(&page, "[a](one.md) [b](two.md)\n").unwrap();
    let uri = address(&page);
    let mut editor = Editor::open(&[&root], &json!({}));
    editor.open_page(&uri, "[b](b.md#times) [a](a.md#here)\n\n# Here\n");
    let mistakes = editor.mistakes();
    assert_eq!(codes(&mistakes), ["link-file"]);
    assert!(
        mistakes[0]["message"]
            .as_str()
            .unwrap()
            .contains("docs/b.md")
    );
    // The files read are kept from a key to the next, up to a save.
    fs::write(&other, "# B\n").unwrap();
    editor.change(
        &uri,
        2,
        "[b](b.md#times) [a](a.md#here)\n\n# Here\n\nMore.\n",
    );
    assert_eq!(codes(&editor.mistakes()), ["link-file"]);
    editor.tell("textDocument/didSave", &about(&uri));
    assert_eq!(codes(&editor.mistakes()), ["link-anchor"]);
    fs::write(&other, "# Times\n").unwrap();
    let change = json!({ "changes": [{ "uri": address(&other), "type": 2 }] });
    editor.tell("workspace/didChangeWatchedFiles", &change);
    assert_eq!(editor.mistakes(), Vec::<Value>::new());
    fs::remove_file(&other).unwrap();
    editor.tell("textDocument/didSave", &about(&uri));
    assert_eq!(codes(&editor.mistakes()), ["link-file"]);
}

#[test]
fn a_page_is_checked_wherever_it_is() {
    let root = repository("links-places");
    let text = "[b](gone.md) [c](#gone)\n";
    let mut editor = Editor::open(&[&root], &json!({}));
    // No path: the links to files are not checked, as on the standard input.
    editor.open_page("untitled:Untitled-1", text);
    assert_eq!(codes(&editor.mistakes()), ["link-anchor"]);
    // As the command does when a page of a folder it skips is named.
    editor.open_page(&address(&root.join(".github/a.md")), text);
    assert_eq!(codes(&editor.mistakes()), ["link-file", "link-anchor"]);
    editor.open_page(&address(&root.join("node_modules/a/b.md")), text);
    assert_eq!(codes(&editor.mistakes()), ["link-anchor"]);
    // Outside a repository, in a folder that is there and in one that is not.
    let outside = std::env::temp_dir().join(format!("markmot-{}-outside", std::process::id()));
    fs::create_dir(&outside).unwrap();
    editor.open_page(&address(&outside.join("a.md")), text);
    let mistakes = editor.mistakes();
    fs::remove_dir(&outside).unwrap();
    assert_eq!(codes(&mistakes), ["link-file", "link-anchor"]);
    for uri in ["file:///nowhere/a.md", "file:///", "file:///a%FF/b.md"] {
        editor.open_page(uri, text);
        assert!(codes(&editor.mistakes()).contains(&"link-anchor"), "{uri}");
    }
    assert_eq!(editor.texts("window/logMessage"), Vec::<String>::new());
}

#[test]
fn an_action_leaves_out_a_link_to_another_file() {
    let root = repository("links-actions");
    fs::write(root.join("b.md"), "# B\n").unwrap();
    let uri = address(&root.join("a.md"));
    let mut editor = Editor::open(&[&root], &json!({}));
    for (link, check) in [("gone.md", "link-file"), ("b.md#gone", "link-anchor")] {
        let text = format!("# A\n\n[b]({link})\n\n[c](none.md)\n");
        editor.open_page(&uri, &text);
        assert_eq!(codes(&editor.mistakes()), [check, "link-file"]);
        let actions = editor.actions(&uri, 2);
        assert_eq!(actions.len(), 1);
        let title = format!("Leave out {check} in this block");
        assert_eq!(actions[0]["title"], title);
        let text = applied(&text, &actions[0]["edit"]["changes"][&uri], "utf-16");
        editor.change(&uri, 2, &text);
        assert_eq!(codes(&editor.mistakes()), ["link-file"], "{text}");
    }
}

#[test]
fn a_page_has_the_settings_of_its_place() {
    // Outside a repository, as the target folder of a build may be in one.
    let root = std::env::temp_dir().join(format!("markmot-{}-places", std::process::id()));
    let (site, notes) = (root.join("my site é"), root.join("notes"));
    let pages = site.join("docs/new#1");
    fs::create_dir_all(&pages).unwrap();
    fs::create_dir_all(&notes).unwrap();
    for (folder, bullet) in [(&root, '+'), (&site, '-')] {
        let settings = format!("bullet = \"{bullet}\"\n");
        fs::write(folder.join("markmot.toml"), settings).unwrap();
    }
    let text = "* a\n";
    let mut editor = Editor::open(&[&site, &notes], &json!({}));
    for (uri, expected) in [
        // Not saved yet, in a folder that does not exist either.
        (address(&pages.join("later/a.md")), "- a\n"),
        (address(&site.join("a.md")), "- a\n"),
        // The search stops at the folder open in the editor.
        (address(&notes.join("a.md")), "* a\n"),
        // Never saved: a page of the first folder.
        ("untitled:Untitled-1".to_owned(), "- a\n"),
    ] {
        editor.open_page(&uri, text);
        assert_eq!(editor.formatted(&uri, text, "utf-16"), expected, "{uri}");
    }
    let folders = |folders: &[&Path]| -> Vec<Value> {
        let folders = folders.iter();
        folders
            .map(|folder| json!({ "uri": address(folder), "name": "a" }))
            .collect()
    };
    let event = json!({ "added": [], "removed": folders(&[&site]) });
    editor.tell(
        "workspace/didChangeWorkspaceFolders",
        &json!({ "event": event }),
    );
    // Outside every open folder: its own folder alone is read.
    let uri = address(&pages.join("a.md"));
    editor.open_page(&uri, "- a\n");
    assert_eq!(editor.formatted(&uri, "- a\n", "utf-16"), "* a\n");
    assert_eq!(
        editor.formatted("untitled:Untitled-1", text, "utf-16"),
        "* a\n"
    );
    assert_eq!(editor.texts("window/showMessage"), Vec::<String>::new());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_page_in_another_language_is_left_alone() {
    let mut editor = Editor::open(&[], &json!({}));
    let document = json!({
        "uri": "untitled:a", "languageId": "plaintext", "version": 1, "text": WRONG,
    });
    editor.tell("textDocument/didOpen", &json!({ "textDocument": document }));
    let edits = editor.ask("textDocument/formatting", &about("untitled:a"));
    assert_eq!(edits, json!([]));
    assert_eq!(editor.waiting, Vec::<Value>::new());
}

#[test]
fn a_message_that_cannot_be_read_never_leads_to_an_edit_of_an_old_text() {
    let uri = "untitled:a";
    let text = "a   b\n";
    // Half a character, which JSON may hold and no text does.
    let half = r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":
        {"uri":"untitled:a","version":2},"contentChanges":[{"text":"\ud83d   b"}]}}"#;
    let part = r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":
        {"uri":"untitled:a","version":2},"contentChanges":[{"text":"c","range":{}}]}}"#;
    let wrong = r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":[]}"#;
    for (message, code) in [
        (half, Some(-32700)),
        ("{", Some(-32700)),
        (part, None),
        (wrong, None),
    ] {
        let mut editor = Editor::open(&[], &json!({}));
        editor.open_page(uri, text);
        editor.mistakes();
        editor.send(message);
        let edits = editor.ask("textDocument/formatting", &about(uri));
        assert_eq!(edits, json!([]), "{message}");
        if let Some(code) = code {
            let error = editor
                .waiting
                .iter()
                .find(|sent| sent.get("error").is_some());
            let error = error.unwrap();
            assert_eq!(
                (&error["id"], &error["error"]["code"]),
                (&Value::Null, &json!(code))
            );
        }
        editor.change(uri, 3, text);
        assert_eq!(editor.formatted(uri, text, "utf-16"), "a b\n");
    }
}

#[test]
fn a_message_that_is_no_request_is_an_error_and_the_server_goes_on() {
    let mut editor = Editor::open(&[], &json!({}));
    for message in ["[]", "1", r#"{"method": 1}"#] {
        editor.send(message);
        let error = editor.messages.recv_timeout(PATIENCE).unwrap();
        assert_eq!(error["error"]["code"], -32600, "{message}");
    }
    editor.open_page("untitled:a", WRONG);
    assert_eq!(editor.mistakes().len(), 1);
    // Nothing gives the start of the next message.
    editor.write(b"Length: 2\r\n\r\n{}");
    let error = editor.messages.recv_timeout(PATIENCE).unwrap();
    assert_eq!(error["error"]["code"], -32700);
    assert_eq!(editor.child.wait().unwrap().code(), Some(1));
}
