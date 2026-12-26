# Changelog


## Unreleased

The first version.

* The command `markmot fmt` formats files, folders or standard input. `--check` lists what would
  change, and `--diff` shows it.
* The command `markmot check` reports the mistakes of a page, such as an empty link or a code block
  that is never closed. Some checks are off by default. `--format json` writes them for a program.
  `markmot explain` describes each check.
* It also reports a link to a missing file, a link to a heading that another page does not have, and
  an entry of a MkDocs menu whose page does not exist. It finds a table of contents with two entries
  for one heading, and an address with a letter that only looks like a Latin one.
* The command `markmot hook` formats the page an AI agent has just edited, and reports the mistakes
  that are left to the agent. It supports Claude Code, Codex and Gemini CLI. In Cursor, it only
  formats.
* The command `markmot server` is a language server. It formats the page open in your editor, and
  shows its mistakes as you type. `docs/editors.md` has the settings for Neovim, Helix, Sublime Text
  and Zed.
* A `[check]` table in the settings file turns checks on and off. A comment such as
  `<!-- markmot-ignore image-description -->` leaves a check out for the next block.
* Each page is compared before and after, as CommonMark, GitHub and GitLab read it.
  A block that would render differently stays as written, and the command gives its line.
* Lists and nested blocks follow the rules of MkDocs. The Jinja tags of mkdocs-macros are kept.
* Three settings: `line-width`, `bullet` and `blank-lines-before-heading`.
* The Rust library has four functions. `check` returns the mistakes of a text. `format` formats a
  text. `format_page` also gives the lines left as written. `compare` only compares two texts.
  `Repository` also checks the links between files. It reads the files through the `Files` you give
  it.
* `docs/automate.md` has settings to copy for AI agents, pre-commit, GitHub Actions and GitLab CI.
* The extension for VS Code shows the mistakes of the page as you type, and formats the page.
  It contains markmot, and needs VS Code 1.91 or later.
* The Python package, for Python 3.14 and later: `markmot.format` and the command.
