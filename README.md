# markmot

<img src="https://raw.githubusercontent.com/davidfischer-ch/markmot/main/docs/images/logo.svg" alt="A marmot holding a page with a nested list" width="180">

markmot formats Markdown files without changing how they render on GitHub and GitLab.
It also writes lists the way MkDocs needs them, and repairs those that MkDocs shows as text.

It also finds mistakes, such as a code block that is never closed.

markmot compares each page before and after formatting. If a block would render differently, markmot
leaves that block as written and warns you.


## Why

Many Markdown pages look right on GitHub and wrong on MkDocs. This one does:

```markdown
Pack the car:

- the tent
  - its pegs
- the stove
```

MkDocs shows three items at the same level: the tent, its pegs, the stove. It only nests a list
indented by four spaces.

`markmot fmt` writes:

```markdown
Pack the car:

* the tent
    * its pegs
* the stove
```

Now "its pegs" is under "the tent" everywhere.

MkDocs also needs a blank line above a list. Without it, the list is shown as text: "Pack the car: -
the tent - the stove". `markmot fmt` adds that line.


## Strengths

* **Nested lists suit GitHub, GitLab and MkDocs.** markmot indents each level by four spaces, which
  all three understand.
* **A list under a paragraph is a list on MkDocs too.** markmot adds the blank line it needs.
* **A line break made with two spaces stays.** markmot keeps the two spaces, which GitHub, GitLab
  and MkDocs all understand.
* **Link definitions stay where you wrote them.** A line such as `[map]: https://example.org` does
  not move.
* **Jinja tags stay out of your lists** if your site uses mkdocs-macros. An `{% endif %}` right
  after a list is still after the list.
* **Unusual blocks are safe.** markmot leaves footnotes, definition lists and anything it is unsure
  of as you wrote them, and formats the rest of the page.
* **One difficult page does not stop the others.** markmot reports it and goes on.
* **Once is enough.** Formatting a page again changes nothing.
* **It is fast.** `markmot fmt --check` reads the 185 pages that document MkDocs, Material for
  MkDocs and uv in 0.3 s on a laptop.
* **It is one program**, with no plugin to install. You can also call it from Python and Rust.


## Install

markmot is not on crates.io or PyPI yet. Install the command from GitHub, with Rust 1.97 or later:

```sh
cargo install --locked --git https://github.com/davidfischer-ch/markmot markmot
```


## Use

```sh
markmot fmt docs README.md    # format a folder and a file
markmot fmt --check docs      # list the pages that would change
markmot fmt --diff docs       # show what would change
markmot fmt - < page.md       # read standard input, write standard output
```

`--check` and `--diff` write nothing. They exit with 1 when a page would change or cannot be
formatted.

In a folder, markmot formats the `.md` and `.markdown` files. It skips `.git`, `.github`, `.gitlab`,
`.venv`, `venv`, `node_modules` and `target`.

[The command] lists the exit codes, and describes how a file is replaced.


## Find mistakes

```sh
markmot check docs            # report the mistakes, and change nothing
markmot explain link-empty    # show why it is a mistake, with an example
```

`markmot check` reports what is most likely wrong in a page: a link to a file or a heading that does
not exist, an image without a description, a code block that is never closed, a table row with a
cell too many. Each line says how to correct it. Nothing is reported when a mistake is not certain.

[Find mistakes] lists the checks, and explains how to turn one off.


## Settings

Three settings choose the style. These are the defaults:

```toml
line-width = 100                # false keeps the line breaks you typed
bullet = "*"                    # or "-"
blank-lines-before-heading = 2  # or 1; for headings of level 1 and 2
```

Put them in a `markmot.toml` at the root of your repository, or in your `pyproject.toml` under
`[tool.markmot]`. A folder can have its own file. The pages of that folder then use it instead.

You can also give a setting on the command line: `markmot fmt --line-width 80 docs`.

[The style] shows what markmot writes for each kind of block.


## Run it automatically

An AI agent's pages can be formatted as it writes them. After each edit, its tool runs
`markmot hook`. The page is formatted, and the agent reads the mistakes that are left, to correct
them. In Cursor and opencode, the page is only formatted.

[Run markmot automatically] has the settings to copy for Claude Code, Codex, Cursor, Gemini CLI and
opencode, and for pre-commit, GitHub Actions and GitLab CI.


## Use it in your editor

`markmot server` formats the page open in your editor, and shows its mistakes as you type.
[Editors] explains how to use it in VS Code, Neovim, Helix, Sublime Text and Zed.


## MkDocs

markmot reads your `mkdocs.yml` to find out which extensions your site uses. It supports
admonitions, content tabs, `md_in_html`, and the Jinja tags of
[mkdocs-macros](https://mkdocs-macros-plugin.readthedocs.io/). There is nothing to set up.


## Python

`markmot.format` formats a string. It suits a site that formats the text its users type.

```python
import markmot

markmot.format('- one\n- two\n')  # '* one\n* two\n'
```

A text of 2 kB takes 0.3 ms. [The Python package] covers the installation, the arguments and the
errors.


## Rust

```rust
use markmot::{Flavor, Settings, format};

let formatted = format("- one\n", &Settings::default(), &Flavor::default());
assert_eq!(formatted.unwrap(), "* one\n");
```

The command comes with the crate. To use the library alone, turn the default features off:

```toml
[dependencies]
markmot = { git = "https://github.com/davidfischer-ch/markmot", default-features = false }
```


## What it does not do

* **It does not visit websites.** It checks the links to the files of your repository, and not those
  to other sites.
* **It corrects no mistake itself.** `markmot check` only reports it.
* **It repairs little.** On MkDocs, it repairs nested lists and lists right under a paragraph.
  Any other page that renders wrong still does afterwards.
* **It does not run MkDocs.** It follows the rules of MkDocs, but only checks the result for GitHub,
  GitLab and CommonMark.
* **It does not format code**, front matter, footnotes or definition lists.
* **It is not made for the text of issues and comments.** GitHub and GitLab show every line break
  there, and markmot moves the line breaks of a paragraph.

Two things may look different afterwards. A list with blank lines between short items gets tighter.
In plain CommonMark, which has no tables, the spaces inside a table change.


## Other tools

* **[mdformat](https://mdformat.readthedocs.io/)** is written in Python and also checks that a page
  renders the same. It has plugins for more syntaxes, and can format code blocks.
* **[mdformat-mkdocs](https://github.com/KyleKing/mdformat-mkdocs)** is its plugin for MkDocs.
  It covers more of the MkDocs syntax than markmot does.
* **[rumdl](https://rumdl.dev/)** is written in Rust and checks your pages against more rules than
  markmot does. It has an extension for VS Code. Some of its fixes change how a page renders.

Choose markmot if your pages are read on GitHub or GitLab as well as on MkDocs, or if you use
mkdocs-macros.


## Contributing

[Contributing] explains how to report a page and how to test a change. To report a crash or a very
slow page, read [Security].


## Licence

[MIT] or [Apache 2.0], as you choose. `LICENSE-THIRD-PARTY.txt` holds the licences of the libraries
markmot is built with.

[Apache 2.0]: https://github.com/davidfischer-ch/markmot/blob/main/LICENSE-APACHE
[Contributing]: https://github.com/davidfischer-ch/markmot/blob/main/CONTRIBUTING.md
[Editors]: https://github.com/davidfischer-ch/markmot/blob/main/docs/editors.md
[Find mistakes]: https://github.com/davidfischer-ch/markmot/blob/main/docs/check.md
[MIT]: https://github.com/davidfischer-ch/markmot/blob/main/LICENSE-MIT
[Run markmot automatically]: https://github.com/davidfischer-ch/markmot/blob/main/docs/automate.md
[Security]: https://github.com/davidfischer-ch/markmot/blob/main/SECURITY.md
[The Python package]: https://github.com/davidfischer-ch/markmot/blob/main/docs/python.md
[The command]: https://github.com/davidfischer-ch/markmot/blob/main/docs/command.md
[The style]: https://github.com/davidfischer-ch/markmot/blob/main/docs/style.md
