# markmot

A Markdown formatter with one promise: a file renders the same before and after, on GitHub, on
GitLab and in plain CommonMark, and it is laid out the way MkDocs reads it too. A block whose render
would change is kept as written with the ones beside it, and a warning names it. A page that would
change even then is left untouched, and the warning names the line and the renderer.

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

A block kept as written because its render would change is named on the standard error, once for
each page, at each run and under `--check` too. The exit code stays that of the page:

```text
markmot: docs/a.md:12: 2 blocks left as written: formatting them would change the render
```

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

The page [The style] lists what is written for each block.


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
`format_page` returns the text with the lines of each block kept as written, which the command
names.

A `Settings` is built from its default and a `Flavor` from the text of a `mkdocs.yml`, or from
`Flavor::plain()` and the extensions a page may use.

The command is part of the crate, behind the feature `cli`, which is on by default.
A program that formats text alone leaves it out, with the crates it needs:

```toml
[dependencies]
markmot = { version = "0.1.0", default-features = false }
```


## Python

`markmot.format` formats a text in the process, for a site that lays out the pages its users write.
No command is started and no file is read or written. It installs from a clone of the repository,
with Python 3.14 or later and Rust 1.97 or later:

```sh
pip install .
```

The package brings the command `markmot` as well.

```python
import markmot


def formatted(text: str) -> str:
    """Return the text to save: formatted, or as typed when markmot refuses it."""
    try:
        return markmot.format(text)
    except markmot.RefusedError as refusal:
        print(f'line {refusal.line}: {refusal}')
        return text
```

| Argument                     | Takes                                       | Default |
|------------------------------|---------------------------------------------|---------|
| `line_width`                 | A number from 20 up, `None`: lines as typed | `100`   |
| `bullet`                     | `'*'`, `'-'`                                | `'*'`   |
| `blank_lines_before_heading` | `1`, `2`                                    | `2`     |
| `mkdocs`                     | The text of a `mkdocs.yml`                  | `None`  |

* The arguments are given by name. No `markmot.toml` is read.
* `RefusedError` is a `ValueError`. Its `line` is counted from 1, `None` when it is not known.
  A text holding a surrogate alone is refused too, and so is one that makes the formatter panic: the
  message of the panic is printed on the standard error as well.
* A setting that is wrong, a `mkdocs.yml` among them, raises a plain `ValueError`.
* The GIL is released while a text is formatted: the other threads of the process run.
* Isolated subinterpreters (`concurrent.interpreters`, `InterpreterPoolExecutor`) are not supported:
  the import raises an `ImportError` there. Threads and processes are.

| Text   | Typed by hand | Already formatted |
|--------|---------------|-------------------|
| 2 kB   | 0.3 ms        | 0.07 ms           |
| 100 kB | 15 ms         | 3 ms              |
| 1 MB   | 115 ms        | 20 ms             |

Each figure is the median time of a call of `markmot.format` with its defaults, over 2000, 100 and
15 calls, on one core of an Intel Core i9-13900HX. The text is this page and `docs/style.md` without
their braces, repeated to the size. Typed by hand, its lists open on `-`, which is written `*`.

No text is refused for its size: a site sets the largest it accepts, and checks it before the call.
1 MB is a fair bound. On that processor, the slowest of some thirty texts of that size, most of them
written to be slow, took 3.4 s and the largest took 460 MB of memory. The work has a bound: a text
the formatter and the check would read over 32 times is refused. The text returned is at most ten
times as long as the one given, and 64 kB more: a longer one is refused.

One wheel serves Python 3.14 and every later one, the free-threaded builds aside.
Build it for Linux with glibc 2.17 or later, then test it and the source distribution, each in an
environment of its own, with [maturin](https://www.maturin.rs/) and
[uv](https://docs.astral.sh/uv/). The flag keeps the path of your home folder, where Rust is
installed, out of the wheel:

```sh
pip install "maturin[zig]"
export RUSTFLAGS="--remap-path-prefix=${HOME}="
maturin build --zig --compatibility manylinux_2_17
sh scripts/test_wheel.sh target/wheels/markmot-*.whl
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


## Contributing

[CONTRIBUTING.md] covers how to report a page and to test a change, and [SECURITY.md] where to write
about a text that ends the process or takes it too long.


## Licence

[MIT] or [Apache 2.0], as you choose.

The command and the Python package are linked with crates under licences of their own, which ask for
their text beside a compiled copy: `LICENSE-THIRD-PARTY.txt` holds them, and the package brings it.
It is written from `Cargo.lock` with [cargo-about](https://github.com/EmbarkStudios/cargo-about),
whose release continuous integration installs to run the check:

```sh
cargo install --locked --features cli --version 0.9.3 cargo-about
cargo fetch --locked
python scripts/licences.py            # write the file
python scripts/licences.py --check    # exit with 1 when it is behind Cargo.lock
```

<!-- TODO: the address of the public repository, the one `Cargo.toml` holds. -->

[Apache 2.0]: https://example.org/markmot/blob/main/LICENSE-APACHE
[CONTRIBUTING.md]: https://example.org/markmot/blob/main/CONTRIBUTING.md
[MIT]: https://example.org/markmot/blob/main/LICENSE-MIT
[SECURITY.md]: https://example.org/markmot/blob/main/SECURITY.md
[The style]: https://example.org/markmot/blob/main/docs/style.md
