# markmot

markmot formats Markdown files without changing how they render on GitHub and GitLab.
It also writes lists the way MkDocs needs them.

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


## Install

markmot is not published yet. Install it from a clone of the repository, with Rust 1.97 or later:

```sh
cargo install --path crates/markmot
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


## Settings

There are three. These are the defaults:

```toml
line-width = 100                # false keeps the line breaks you typed
bullet = "*"                    # or "-"
blank-lines-before-heading = 2  # or 1; for headings of level 1 and 2
```

Put them in a `markmot.toml` at the root of your repository, or in your `pyproject.toml` under
`[tool.markmot]`. A folder can have its own file. The pages of that folder then use it instead.

You can also give a setting on the command line: `markmot fmt --line-width 80 docs`.

[The style] shows what markmot writes for each kind of block.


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
markmot = { version = "0.1.0", default-features = false }
```


## What it does not do

* **It finds no mistakes.** It does not report a broken link or a skipped heading level.
* **It repairs little.** Apart from nested lists on MkDocs, a page that renders wrong still does
  afterwards.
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
* **[rumdl](https://rumdl.dev/)** is written in Rust and checks your pages against many rules.
  It has an extension for VS Code. Some of its fixes change how a page renders.

Choose markmot if your pages are read on GitHub or GitLab as well as on MkDocs, or if you use
mkdocs-macros.


## Contributing

[Contributing] explains how to report a page and how to test a change. To report a crash or a very
slow page, read [Security].


## Licence

[MIT] or [Apache 2.0], as you choose. `LICENSE-THIRD-PARTY.txt` holds the licences of the libraries
markmot is built with.

<!-- TODO: the address of the public repository, the one `Cargo.toml` holds. -->

[Apache 2.0]: https://example.org/markmot/blob/main/LICENSE-APACHE
[Contributing]: https://example.org/markmot/blob/main/CONTRIBUTING.md
[MIT]: https://example.org/markmot/blob/main/LICENSE-MIT
[Security]: https://example.org/markmot/blob/main/SECURITY.md
[The Python package]: https://example.org/markmot/blob/main/docs/python.md
[The command]: https://example.org/markmot/blob/main/docs/command.md
[The style]: https://example.org/markmot/blob/main/docs/style.md
