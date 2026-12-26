# Find mistakes

`markmot check` reports the mistakes of a page: a link without an address, an image without a
description, a code block that is never closed. It changes no file.

```sh
markmot check docs README.md         # check a folder and a file
markmot check --format json docs     # write JSON, for a program to read
markmot check - < page.md            # check standard input
markmot explain image-description    # show why it is a mistake, with an example
```

It prints one line for each mistake:

```text
docs/a.md:12:3: image-description: the image has no description; fix: write between the brackets what it shows
```

The line holds the path, the line number, the column, the name of the check, what is wrong, and how
to correct it. Lines and columns start at 1.

Nothing is reported when a mistake is not certain. markmot does not look inside code, front matter
or Jinja tags, nor in an admonition whose text is indented with tabs.


## The checks

`markmot explain` prints this list. `markmot explain NAME` gives the reason of one check, with an
example of the mistake and the same page corrected.

The code is the one that markdownlint and rumdl use for the same mistake. You can write it instead
of the name everywhere.

| Check               | Code  | Default | What it finds                                       |
|---------------------|-------|---------|-----------------------------------------------------|
| `heading-level`     | MD001 | on      | A heading skips a level                             |
| `one-title`         | MD025 | on      | The page has a second heading of level 1            |
| `heading-space`     | MD018 | on      | A heading has no space after its `#`                |
| `link-reversed`     | MD011 | on      | The brackets of a link are the wrong way round      |
| `link-empty`        | MD042 | on      | A link has no address                               |
| `reference-missing` | MD052 | on      | A link uses a label the page does not define        |
| `link-anchor`       | MD051 | on      | A link leads to an anchor the page does not have    |
| `footnote-missing`  | MD066 | on      | A footnote is used but not defined                  |
| `footnote-empty`    | MD068 | on      | A footnote has no text                              |
| `table-cells`       | MD056 | on      | A table row has more or fewer cells than the header |
| `table-row-apart`   | MD075 | on      | A blank line separates rows from their table        |
| `fence-unclosed`    |       | on      | A code block is never closed                        |
| `fence-nested`      | MD070 | on      | A code block inside another one closes it           |
| `comment-unclosed`  | MD086 | on      | A comment is never closed                           |
| `html-markdown`     | MD091 | on      | Markdown inside HTML is shown as typed              |
| `image-description` | MD045 | on      | An image has no description                         |
| `emphasis-spaces`   | MD037 | on      | A space inside `**` or `__` stops the bold          |
| `merge-marks`       | MD092 | on      | The marks of a merge conflict are still in the page |
| `broken-characters` | MD083 | on      | Characters were damaged by a wrong encoding         |
| `bare-address`      | MD034 | MkDocs  | An address is not a link on MkDocs                  |
| `ignore-unknown`    |       | on      | A markmot-ignore comment names no known check       |
| `code-language`     | MD040 | off     | A code block does not name its language             |
| `first-title`       | MD041 | off     | The page does not start with a heading of level 1   |
| `bold-title`        | MD036 | off     | A line in bold or italics is used as a heading      |
| `same-heading`      | MD024 | off     | Two headings of a section have the same text        |

In the third column, `MkDocs` means that the check runs only on the pages of a MkDocs site that does
not use `pymdownx.magiclink`. GitHub and GitLab make a link of the address, and MkDocs does not.

A page belongs to the site when it is in the folder that `docs_dir` names in `mkdocs.yml`, or in
`docs` when `docs_dir` is not set. A `README.md` beside `mkdocs.yml` does not: markmot checks it as
GitHub shows it.

markmot reads one page at a time. It does not check that a link to another page or to a website
works.


## Turn a check on or off

Add a `[check]` table to your `markmot.toml`:

```toml
[check]
enable = ["code-language"]
disable = ["one-title", "MD045"]
```

In a `pyproject.toml`, the table is `[tool.markmot.check]`.

The other checks keep their default. A name that no check has is an error, and so is a check that is
in both lists. [The command](command.md#where-settings-come-from) explains which file markmot reads.


## Leave out a mistake in a page

A comment leaves out a check for the next block: a paragraph, a list, a table, an admonition.

```markdown
<!-- markmot-ignore image-description -->

![](line.png)
```

This one leaves it out for the whole page, wherever you write it:

```markdown
<!-- markmot-ignore-page image-description -->
```

* Write the comment on a line of its own.
* It can hold several names, separated by spaces or commas.
* A comment that names no known check is reported, as `ignore-unknown`.


## When the page cannot be read further

A code block that is never closed takes the rest of the page as code. markmot reports it, and
nothing below it. Correct it, then run the command again.

markmot also stops looking for missing anchors, labels and footnotes on the whole page, above this
line too.

Some pages bring in text from elsewhere, with a Jinja tag alone on its line, a snippet or
mkdocstrings. Missing anchors, labels and footnotes are not reported anywhere on such a page: the
other text may define them.


## JSON

`--format json` prints one array, empty when there is no mistake. Each mistake is an object:

| Key       | Value                                |
|-----------|--------------------------------------|
| `path`    | The path of the page, or `<stdin>`   |
| `line`    | The line number                      |
| `column`  | The column, in characters            |
| `name`    | The name of the check                |
| `code`    | Its code, or `null` when it has none |
| `message` | What is wrong                        |
| `fix`     | How to correct it                    |


## Exit codes

| Code | Meaning                                                                          |
|------|----------------------------------------------------------------------------------|
| 0    | No page has a mistake                                                            |
| 1    | A page has a mistake                                                             |
| 2    | A file cannot be read, a setting or an argument is wrong, or the command crashed |

When one file cannot be read, markmot reports it and checks the others.

markmot checks the same files as `markmot fmt`. [The command](command.md#which-files-are-formatted)
lists the folders it skips.
