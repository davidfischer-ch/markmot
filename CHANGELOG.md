# Changelog


## 0.1.0 (2026-12-28)

The first version.

* The command `markmot fmt` formats files, folders or standard input. `--check` lists what would
  change, and `--diff` shows it.
* The command `markmot check` reports the mistakes of a page, such as an empty link or a code block
  that is never closed. Some checks are off by default. `--format json` writes them for a program.
  `markmot explain` describes each check.
* It also reports a link to a missing file, a link to a heading that another page does not have, and
  an entry of a MkDocs menu whose page does not exist. It finds a table of contents with two entries
  for one heading, and an address with a letter that only looks like a Latin one.
* Three checks find what GitHub and GitLab show and a MkDocs site does not:
    * `blank-line-missing`: a list or a table has no blank line above it, and MkDocs shows it as
      text.
    * `list-number`: a list starts at 2 or more, and MkDocs numbers it from 1.
    * `marks-shown`: marks such as `> [!NOTE]`, `~~text~~` or `- [ ]` are shown as text.
      It also finds `!!! note` where only GitHub or GitLab shows the page.
* On a MkDocs site, `html-markdown` also finds the Markdown after a blank line in `<details>` or
  `<div>`.
* Nine more checks are off by default:
    * `heading-punctuation`: a heading ends with a full stop, a comma or a colon.
    * `section-empty`: a section has no content.
    * `heading-bold`: a whole heading is in bold.
    * `link-text`: the text of a link is "here", "click here" or the like, in English or in French.
    * `definition-unused`: the definition of a link or a footnote is never used.
    * `footnote-order`: the footnotes are not defined in the order of their use.
    * `contents-outdated`: a table of contents does not have all the headings.
    * `bold-amount`: more than a quarter of the text is in bold.
    * `invisible-characters`: a zero width character, a direction mark or a soft hyphen.
* Five checks run once their table is in the settings file:
    * `html-element`: the HTML elements that a page may have.
    * `page-headings`: the headings that the pages of a folder must have.
    * `name-spelling`: the capitals of names, such as `GitHub`.
    * `word-forbidden`: the words to avoid.
    * `folder-link`: the folders whose pages must not link to each other.
* The command `markmot hook` formats the page an AI agent has just edited, and reports the mistakes
  that are left to the agent. It supports Claude Code, Codex and Gemini CLI. In Cursor, it only
  formats.
* The command `markmot server` is a language server. It formats the page open in your editor, and
  shows its mistakes as you type. `docs/editors.md` has the settings for Neovim, Helix, Sublime Text
  and Zed.
* A `[check]` table in the settings file turns checks on and off. A comment such as
  `<!-- markmot-ignore image-description -->` leaves a check out for the next block.
* `markmot fmt` adds the blank line that MkDocs needs between a paragraph and the list right under
  it.
* Each page is compared before and after, as CommonMark, GitHub and GitLab read it.
  A block that would render differently stays as written, and the command gives its line.
* Lists and nested blocks follow the rules of MkDocs. The settings of `mdx_truly_sane_lists` are
  read. The boxes of `callouts`, such as `>? NOTE: a`, are kept. The Jinja tags of mkdocs-macros are
  kept.
* Three settings: `line-width`, `bullet` and `blank-lines-before-heading`.
* The Rust library has four functions. `check` returns the mistakes of a text. `format` formats a
  text. `format_page` also gives the lines left as written. `compare` only compares two texts.
  `Repository` also checks the links between files. It reads the files through the `Files` you give
  it.
* `docs/automate.md` has settings to copy for AI agents, pre-commit, GitHub Actions and GitLab CI.
* The extension for VS Code shows the mistakes of the page as you type, and formats the page.
  It contains markmot, and needs VS Code 1.91 or later.
* The Python package, for Python 3.14 and later: `markmot.format` and the command.
