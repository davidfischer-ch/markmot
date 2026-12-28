# markmot

<img src="https://raw.githubusercontent.com/davidfischer-ch/markmot/main/docs/images/logo.svg" alt="A marmot holding a page with a nested list" width="180">

**markmot formats the Markdown that AI agents write, and reports what is left to correct.**
What your pages show on GitHub, GitLab and MkDocs does not change, except for two kinds of lists.
markmot repairs the lists that MkDocs shows wrong, and removes the blank lines between short items.

You can also run it yourself, in your editor, before a commit or in a pipeline.


## What an agent gets

An agent such as Claude Code writes this page:

```markdown
Pack the car:
- the tent
  - its pegs
- the stove

![](car.png)
```

markmot runs right after the edit, and formats the page:

```markdown
Pack the car:

* the tent
    * its pegs
* the stove

![](car.png)
```

The agent then reads what is left to correct, and corrects it:

```text
Correct the mistakes in the text you have just written, and leave the others:
/site/docs/trip.md:7:1: image-description: the image has no description; fix: write between the brackets what it shows
```

[Run markmot automatically] has the settings to copy for Claude Code, Codex, Cursor, Gemini CLI and
opencode.


## Made for agents

* **Each mistake comes with its fix.** The agent reads where the mistake is, what is wrong and how
  to correct it.
* **A page is not broken behind your back.** markmot compares what GitHub and GitLab show before and
  after. If a block would look different, it leaves that block as written and warns you.
* **No false alarm, as far as possible.** An agent would try to correct a mistake that is not one.
  markmot reports a mistake only when it is certain. When nothing is wrong, the agent reads nothing.
* **Formatting is idempotent.** Formatting a page again changes nothing. Once your pages are
  formatted, an agent can edit one ten times, and your diff only shows its real changes.
* **It is fast, and it is one program.** `markmot fmt --check` reads the 185 pages that document
  MkDocs, Material for MkDocs and uv in 0.4 s on a laptop. There is no plugin to install.


## For GitHub, GitLab and MkDocs

The page of the example looks right on GitHub and wrong on MkDocs, for two reasons:

* MkDocs needs a blank line above a list. Without it, the list is shown as text: "Pack the car: -
  the tent - its pegs - the stove".
* MkDocs only nests a list indented by four spaces. With two, "its pegs" is at the same level as
  "the tent".

After `markmot fmt`, the list is right on all three.

markmot keeps what these sites need:

* **A line break made with two spaces stays.** It works on all three.
* **Link definitions stay where you wrote them.** A line such as `[map]: https://example.org` does
  not move.
* **Jinja tags stay out of your lists** if your site uses mkdocs-macros. An `{% endif %}` right
  after a list is still after the list.
* **Unusual blocks are safe.** markmot leaves footnotes, definition lists and anything it is unsure
  of as you wrote them, and formats the rest of the page.


## Install

```sh
uv tool install --python 3.14 markmot   # ready to run, with uv
pip install markmot                     # ready to run, with Python 3.14 or later
cargo install --locked markmot          # built on your computer, with Rust 1.97 or later
```

The first two lines are ready to run on Linux and macOS, and on Windows with an x64 processor.
On Alpine Linux and on Windows on ARM, they compile markmot, and need Rust 1.97 or later.

The extension for VS Code contains markmot: [Editors] explains how to install it.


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

After each edit of an AI agent, its tool runs `markmot hook`. The page is formatted, and the agent
reads the mistakes that are left. In Cursor and opencode, the page is only formatted.

[Run markmot automatically] also has the settings for pre-commit, GitHub Actions and GitLab CI.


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
markmot = { version = "0.1", default-features = false }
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

Choose markmot if AI agents write your pages, or if your pages are read on MkDocs as well as on
GitHub or GitLab. Choose rumdl if you want as many rules as possible, and mdformat if you need its
plugins.


## Contributing

[Contributing] explains how to report a page and how to test a change. To report a crash or a very
slow page, read [Security].


## Licence

[MIT] or [Apache 2.0], as you choose. `LICENSE-THIRD-PARTY.txt` holds the licences of the libraries
markmot is built with.

[Apache 2.0]: https://github.com/davidfischer-ch/markmot/blob/main/LICENSE-APACHE
[Contributing]: https://github.com/davidfischer-ch/markmot/blob/main/CONTRIBUTING.md
[Editors]: https://davidfischer-ch.github.io/markmot/editors/
[Find mistakes]: https://davidfischer-ch.github.io/markmot/check/
[MIT]: https://github.com/davidfischer-ch/markmot/blob/main/LICENSE-MIT
[Run markmot automatically]: https://davidfischer-ch.github.io/markmot/automate/
[Security]: https://github.com/davidfischer-ch/markmot/blob/main/SECURITY.md
[The Python package]: https://davidfischer-ch.github.io/markmot/python/
[The command]: https://davidfischer-ch.github.io/markmot/command/
[The style]: https://davidfischer-ch.github.io/markmot/style/
