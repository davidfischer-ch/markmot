# Changelog


## Unreleased

The first version.

* The command `markmot fmt` formats files, folders or standard input. `--check` lists what would
  change, and `--diff` shows it.
* Each page is compared before and after, as CommonMark, GitHub and GitLab read it.
  A block that would render differently stays as written, and the command gives its line.
* Lists and nested blocks follow the rules of MkDocs. The Jinja tags of mkdocs-macros are kept.
* Three settings: `line-width`, `bullet` and `blank-lines-before-heading`.
* The Rust library has three functions. `format` formats a text. `format_page` also gives the lines
  left as written. `compare` only compares two texts.
* `docs/automate.md` has files to copy for AI agents, pre-commit, GitHub Actions and GitLab CI.
* The Python package, for Python 3.14 and later: `markmot.format` and the command.
