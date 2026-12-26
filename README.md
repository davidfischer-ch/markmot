# markmot

A Markdown formatter with one promise: a file renders the same before and after, on GitHub, on
GitLab and in plain CommonMark, and it is laid out the way MkDocs reads it too. A block whose render
would change is kept as written with the ones beside it. A page that would change even then is left
untouched, and the warning names the line and the renderer.

Two differences are let through:

* a list whose items hold one paragraph each loses the blank lines between them, and renders with
  less space;
* a table is text to plain CommonMark, which has none: the pipes and the dashes that text shows
  change with the padding.

The promise is about files. GitHub and GitLab show each line break of an issue, a merge request or a
comment, and prose refilled to another width breaks elsewhere there. The folders `.github` and
`.gitlab`, which hold their templates, are not entered. One of their pages is formatted when it is
named itself, which a hook does with each page of a commit: a pre-commit configuration leaves them
out with

```yaml
exclude: ^\.(github|gitlab)/
```


## The page MkDocs breaks

This page is right on GitHub and on GitLab. The same source on MkDocs, which renders with
Python-Markdown, loses its sub-list:

```markdown
Pack the car:

- the tent
  - its pegs
- the stove
```

| Rendered by                 | What the reader gets                                    |
|-----------------------------|---------------------------------------------------------|
| GitHub, GitLab, CommonMark  | "its pegs" nested under "the tent"                      |
| MkDocs, before              | Three items at one level: the tent, its pegs, the stove |
| MkDocs, after `markmot fmt` | "its pegs" nested under "the tent"                      |

`markmot fmt` writes:

```markdown
Pack the car:

* the tent
    * its pegs
* the stove
```

Python-Markdown nests a block from four spaces on, where CommonMark takes the column of the item's
text. Four spaces a level nest it for both.


## Install

Not published yet. From a clone of the repository, with Rust 1.97 or later:

```sh
cargo install --path crates/markmot
```


## Use

```sh
markmot fmt docs README.md    # format pages in place, and those of a folder
markmot fmt --check docs      # list the pages that would change, write nothing
markmot fmt --diff docs       # print the change as a diff, write nothing
markmot fmt - < page.md       # read the standard input, write the standard output
```

| Exit code | Meaning                                                                            |
|-----------|------------------------------------------------------------------------------------|
| 0         | Every page is formatted, or left as written with a warning                         |
| 1         | A page would change, or cannot be formatted, under `--check` or `--diff`           |
| 1         | The page of the standard input cannot be formatted: the standard output is empty   |
| 1         | Another program changed a page while it was being formatted: the page is left      |
| 2         | A file or a folder cannot be read or written, or a setting or an argument is wrong |
| 2         | The command stopped on a panic                                                     |

A path that cannot be read is reported, and the other pages are formatted all the same.

A folder gives its `.md` and `.markdown` pages. Links are not followed, `.gitignore` is not read,
and `.git`, `.github`, `.gitlab`, `.venv`, `venv`, `node_modules` and `target` are not entered, but
when one of them is the folder named.

A page is replaced whole, by the rename of a new file:

* the page keeps its owner, its group, its permissions and, on Linux and macOS, its extended
  attributes, Linux's access control lists among them. When the user running the command cannot give
  the new file one of these, the page is left as it is, an error naming it;
* a page with several hard links is left as it is, an error naming it: the rename would part them.


## Settings

In a `markmot.toml`:

```toml
line-width = 100                # or false: keep the lines of each paragraph as typed
bullet = "*"                    # or "-"
blank-lines-before-heading = 2  # or 1, above a heading of level 1 or 2
```

or in a `pyproject.toml`, under `[tool.markmot]`. The values above are the defaults.

The file nearest above the page sets them, up to the root of its repository, `markmot.toml` first
when a folder holds both. Outside a repository, the search ends at the current folder when it holds
the page, else at the folder named. Each setting is an option of the command as well
(`--line-width 80`), which takes precedence over the file.

The delimiters of [mkdocs-macros](https://mkdocs-macros-plugin.readthedocs.io/) and the extensions a
page may use (`admonition`, `pymdownx.details`, `pymdownx.tabbed`, `md_in_html`) are read from the
nearest `mkdocs.yml` or `mkdocs.yaml`, and from the files its `INHERIT` names. Outside a repository,
every folder above the page is searched for it. No environment variable is read: a value given as
`!ENV [NAME, default]` is its default, and one without a default is an error when the page depends
on it. Without a `mkdocs.yml`, a page is read with all of them and with Jinja's default delimiters,
and a `{{`, `{%` or `{#` that opens no Jinja tag is text. Under a `mkdocs.yml` with the macros
plugin, a page holding one is left as written.

A file of settings that is wrong is reported once, with the line at fault when it is known.
The pages it governs are left as written, the others are formatted, and the command exits with 2.
An unknown key, a value of another shape than the key takes, a dangling link, and a file outside the
repository, reached through a link or `INHERIT`, are errors.

The page [The style](docs/style.md) lists what is written for each block.


## The library

```rust
use markmot::{Flavor, Settings, format};

let page = "- one\n  - nested\n";
match format(page, &Settings::default(), &Flavor::default()) {
    Ok(formatted) => assert_eq!(formatted, "* one\n    * nested\n"),
    Err(refusal) => eprintln!("{:?}: {refusal}", refusal.line()),
}
```

It reads no file, and returns a panic as a refusal, unless built with `panic = "abort"`.
A page that would be over ten times as long once formatted, and 64 kB more, is a refusal as well.

A `Settings` is built from its default and a `Flavor` from the text of a `mkdocs.yml`, or from
`Flavor::plain()` and the extensions a page may use.

The command is part of the crate, behind the feature `cli`, which is on by default.
A program that formats text alone leaves it out, with the crates it needs:

```toml
[dependencies]
markmot = { version = "0.1.0", default-features = false }
```


## What it does not do

* **Lint.** It reports no broken link and no heading out of order.
* **Repair.** A page that renders wrong everywhere keeps rendering wrong.
* **Check Python-Markdown.** The render check covers CommonMark, GitHub and GitLab, as
  [comrak](https://crates.io/crates/comrak) reads them. The layout follows Python-Markdown's rules
  for lists, blocks and tables, and no check proves it page by page. `scripts/render_sweep.py`
  compares the HTML Python-Markdown makes of a folder's pages before and after.
* **Replace tabs.** A list or a block set by a tab is kept as written, tab included, and the rest of
  its page is formatted.
* **Format the code of a fence**, front matter, footnotes, definition lists, and the blocks opening
  on `:::` or `///`: they are kept as written.
* **Offer more settings.** Three are all there is.


## Other tools

* **[mdformat](https://mdformat.readthedocs.io/)**, in Python, checks that the HTML of a page is
  unchanged too, and leaves a page that would change. Its plugins add syntaxes and format the code
  of fences, which markmot never touches. It comes with a pre-commit hook, and it keeps the line
  breaks of prose unless told otherwise.
* **[mdformat-mkdocs](https://github.com/KyleKing/mdformat-mkdocs)**, its plugin for MkDocs, indents
  lists by four spaces too, and handles admonitions and content tabs. It covers more of the syntax
  of MkDocs than markmot does, definition lists, abbreviations and captions among it, and preserves
  the `:::` blocks of mkdocstrings with their options.
* **[rumdl](https://rumdl.dev/)**, in Rust, is a linter with many more rules, and `rumdl fmt`
  applies their fixes. It has a flavor for MkDocs and for several other tools, a configuration rule
  by rule, checks of broken links, a language server and an extension for VS Code.
  Its documentation states that some fixes change how a page renders. Take it to have a page checked
  for more than its layout.

What markmot adds is narrow: it checks each page against three renderers rather than one, and reads
the Jinja of mkdocs-macros.


## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you choose.
