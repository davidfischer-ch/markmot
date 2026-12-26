//! What an agent's tool sends to its hook, and what it reads back.
//!
//! The JSON alone identifies the tool. Each agent's tool has its own name for the event, but for
//! `PostToolUse`: there, the tool call of Codex is named `apply_patch`, and Cursor, which runs the
//! hooks of Claude Code too, gives its version.

use std::env;
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use super::Report;
use crate::BYTE_ORDER_MARK;
use crate::cli::output::{print, warn, write_lines};
use crate::cli::{FAILURE, SUCCESS};

/// The exit code on which Claude Code gives Claude the standard error. The edit is done by then:
/// nothing is blocked.
const SHOW_TO_CLAUDE: u8 = 2;
/// The lines of a Codex patch that name a file it writes.
const PATCHED: [&str; 3] = ["*** Add File: ", "*** Update File: ", "*** Move to: "];

/// The JSON of a hook, the keys markmot does not use left out.
#[derive(Debug, Deserialize)]
struct Sent {
    /// The event.
    hook_event_name: String,
    /// The folder the agent works in.
    cwd: Option<PathBuf>,
    /// The folders open in Cursor.
    workspace_roots: Option<Vec<PathBuf>>,
    /// The version of Cursor, which it sends with every event.
    cursor_version: Option<IgnoredAny>,
    /// The file Cursor's agent has edited.
    file_path: Option<PathBuf>,
    /// The name of the tool call that edited a file.
    tool_name: Option<String>,
    /// The arguments of the tool call.
    tool_input: Option<Arguments>,
}

/// The arguments of a tool call that markmot uses. The text of the page, among the others, can hold
/// half a character, which no string of Rust holds.
#[derive(Debug, Deserialize)]
struct Arguments {
    /// The file it writes.
    file_path: Option<Value>,
    /// The patch, for Codex.
    command: Option<Value>,
}

/// An agent's tool that runs `markmot hook`, and the event it runs it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    /// Claude Code, on `PostToolUse`.
    ClaudeCode,
    /// Codex, on `PostToolUse`.
    Codex,
    /// Cursor, on `afterFileEdit`, whose hook has no way to give the agent a message.
    Cursor,
    /// Gemini CLI, on `AfterTool`.
    Gemini,
}

impl Tool {
    /// Return the agent's tool that sends `sent`, or a message when markmot supports none for its
    /// event.
    fn of(sent: &Sent) -> Result<Self, String> {
        let is_cursor = sent.cursor_version.is_some();
        match sent.hook_event_name.as_str() {
            "afterFileEdit" => Ok(Self::Cursor),
            // It documents no key for the path here, and reads the exit code 2 as a refusal.
            "postToolUse" | "PostToolUse" if is_cursor => Ok(Self::Cursor),
            "PostToolUse" if sent.tool_name.as_deref() == Some("apply_patch") => Ok(Self::Codex),
            "PostToolUse" => Ok(Self::ClaudeCode),
            "AfterTool" => Ok(Self::Gemini),
            event => Err(format!("markmot does not support the event {event}")),
        }
    }

    /// Return the environment variable that holds the folder of the project, if the agent's
    /// tool sets one.
    fn variable(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode => Some("CLAUDE_PROJECT_DIR"),
            Self::Codex => None,
            Self::Cursor => Some("CURSOR_PROJECT_DIR"),
            Self::Gemini => Some("GEMINI_PROJECT_DIR"),
        }
    }

    /// Write `report` where the agent's tool takes it for the agent, and return the exit code it
    /// reads. Where no message goes to the agent, the errors alone go to the user.
    pub(super) fn answer(self, report: &Report) -> u8 {
        let Some(message) = report.message() else {
            return SUCCESS;
        };
        let context = |event: &str| {
            let output = json!({ "hookEventName": event, "additionalContext": message });
            json!({ "hookSpecificOutput": output })
        };
        let answer = match self {
            Self::ClaudeCode => {
                write_lines(&message);
                return SHOW_TO_CLAUDE;
            }
            Self::Cursor => {
                for error in &report.errors {
                    warn(error);
                }
                return if report.errors.is_empty() {
                    SUCCESS
                } else {
                    FAILURE
                };
            }
            Self::Codex => context("PostToolUse"),
            Self::Gemini => context("AfterTool"),
        };
        match print(&format!("{answer}\n")) {
            Ok(()) => SUCCESS,
            Err(error) => {
                warn(&error);
                FAILURE
            }
        }
    }
}

/// A call of the hook.
#[derive(Debug)]
pub(super) struct Call {
    /// The agent's tool that makes it.
    pub(super) tool: Tool,
    /// The files the agent has edited.
    pub(super) pages: Vec<PathBuf>,
    /// The folders the agent works in, each a project or a part of one.
    pub(super) folders: Vec<PathBuf>,
}

impl Call {
    /// Return the call `text` holds, or a message when it is not the JSON of an agent's tool
    /// markmot supports.
    pub(super) fn read(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text);
        let sent: Sent = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let tool = Tool::of(&sent)?;
        let edited = edited(&sent);
        // Claude Code gives the folder of a git worktree in `cwd` alone.
        let folders: Vec<PathBuf> = tool
            .variable()
            .and_then(env::var_os)
            .map(PathBuf::from)
            .into_iter()
            .chain(sent.workspace_roots.unwrap_or_default())
            .chain(sent.cwd.clone())
            .collect();
        if folders.is_empty() {
            return Err("it names no folder of the project".to_owned());
        }
        let cwd = sent.cwd.unwrap_or_default();
        Ok(Self {
            tool,
            pages: edited.iter().map(|path| cwd.join(path)).collect(),
            folders,
        })
    }
}

/// Return the paths of the files `sent` says are edited, as it holds them.
fn edited(sent: &Sent) -> Vec<PathBuf> {
    let arguments = sent.tool_input.as_ref();
    let path = arguments.and_then(|arguments| arguments.file_path.as_ref());
    let command = arguments.and_then(|arguments| arguments.command.as_ref());
    if let Some(path) = &sent.file_path {
        return vec![path.clone()];
    }
    if let Some(path) = path.and_then(Value::as_str) {
        return vec![PathBuf::from(path)];
    }
    if sent.tool_name.as_deref() != Some("apply_patch") {
        return Vec::new();
    }
    // A line of a file starts with a sign or a space, and none of these three.
    let command = command.and_then(Value::as_str).unwrap_or_default();
    command
        .lines()
        .filter_map(|line| {
            PATCHED
                .iter()
                .find_map(|marker| line.trim_end().strip_prefix(marker))
        })
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Return the call of `sent`, made from the folder of the crate.
    fn call(mut sent: Value) -> Call {
        sent["cwd"] = json!(env!("CARGO_MANIFEST_DIR"));
        Call::read(&sent.to_string()).unwrap()
    }

    #[test]
    fn a_path_of_windows_is_kept_as_it_is() {
        let sent = r#"{
            "hook_event_name": "PostToolUse",
            "cwd": "C:\\my project",
            "tool_name": "Write",
            "tool_input": { "file_path": "C:\\my project\\docs\\index.md" }
        }"#;
        let call = Call::read(sent).unwrap();
        let page = &call.pages[0];
        assert!(page.ends_with(r"C:\my project\docs\index.md"), "{page:?}");
    }

    #[test]
    fn the_json_alone_identifies_the_tool() {
        for (sent, tool) in [
            (
                json!({ "hook_event_name": "PostToolUse", "tool_name": "Edit" }),
                Tool::ClaudeCode,
            ),
            (
                json!({ "hook_event_name": "PostToolUse", "tool_name": "apply_patch" }),
                Tool::Codex,
            ),
            (json!({ "hook_event_name": "afterFileEdit" }), Tool::Cursor),
            (
                json!({ "hook_event_name": "PostToolUse", "cursor_version": "1.7.2" }),
                Tool::Cursor,
            ),
            (json!({ "hook_event_name": "AfterTool" }), Tool::Gemini),
        ] {
            assert_eq!(call(sent.clone()).tool, tool, "{sent}");
        }
    }

    #[test]
    fn a_patch_names_the_files_it_writes() {
        let patch = "*** Begin Patch\n*** Add File: a.md\n+*** Add File: no.md\n\
                     *** Update File: my docs/b.md\n*** Move to: c.md\n@@\n *** Move to: no.md\n\
                     -d\n+e\n*** Delete File: d.md\n*** End Patch\n";
        let call = call(json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "apply_patch",
            "tool_input": { "command": patch },
        }));
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let expected = ["a.md", "my docs/b.md", "c.md"].map(|page| folder.join(page));
        assert_eq!(call.pages, expected);
    }

    #[test]
    fn a_call_without_a_file_names_none() {
        for input in [json!(null), json!({}), json!({ "command": ["ls"] })] {
            let sent = json!({
                "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": input,
            });
            assert_eq!(call(sent).pages, Vec::<PathBuf>::new());
        }
    }
}
