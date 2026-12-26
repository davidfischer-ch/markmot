# Find mistakes

`markmot check` reports the mistakes of a page: a link to a file that does not exist, an image
without a description, a code block that is never closed. It changes no file.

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

| Check               | Code  | Default | What it finds                                               |
|---------------------|-------|---------|-------------------------------------------------------------|
| `heading-level`     | MD001 | on      | A heading skips a level                                     |
| `one-title`         | MD025 | on      | The page has a second heading of level 1                    |
| `heading-space`     | MD018 | on      | A heading has no space after its `#`                        |
| `link-reversed`     | MD011 | on      | The brackets of a link are the wrong way round              |
| `link-empty`        | MD042 | on      | A link has no address                                       |
| `reference-missing` | MD052 | on      | A link uses a label the page does not define                |
| `link-anchor`       | MD051 | on      | A link leads to an anchor the page does not have            |
| `link-file`         | MD057 | on      | A link or an image leads to a file that does not exist      |
| `anchor-shared`     | MD080 | on      | Two entries of a table of contents lead to the same heading |
| `look-alike`        | MD095 | on      | An address has a letter that only looks like a Latin one    |
| `nav-page`          | MD074 | on      | The menu of a MkDocs site names a page that does not exist  |
| `footnote-missing`  | MD066 | on      | A footnote is used but not defined                          |
| `footnote-empty`    | MD068 | on      | A footnote has no text                                      |
| `table-cells`       | MD056 | on      | A table row has more or fewer cells than the header         |
| `table-row-apart`   | MD075 | on      | A blank line separates rows from their table                |
| `fence-unclosed`    |       | on      | A code block is never closed                                |
| `fence-nested`      | MD070 | on      | A code block inside another one closes it                   |
| `comment-unclosed`  | MD086 | on      | A comment is never closed                                   |
| `html-markdown`     | MD091 | on      | Markdown inside HTML is shown as typed                      |
| `image-description` | MD045 | on      | An image has no description                                 |
| `emphasis-spaces`   | MD037 | on      | A space inside `**` or `__` stops the bold                  |
| `merge-marks`       | MD092 | on      | The marks of a merge conflict are still in the page         |
| `broken-characters` | MD083 | on      | Characters were damaged by a wrong encoding                 |
| `bare-address`      | MD034 | MkDocs  | An address is not a link on MkDocs                          |
| `ignore-unknown`    |       | on      | A markmot-ignore comment names no known check               |
| `code-language`     | MD040 | off     | A code block does not name its language                     |
| `first-title`       | MD041 | off     | The page does not start with a heading of level 1           |
| `bold-title`        | MD036 | off     | A line in bold or italics is used as a heading              |
| `same-heading`      | MD024 | off     | Two headings of a section have the same text                |

In the third column, `MkDocs` means that the check runs only on the pages of a MkDocs site that does
not use `pymdownx.magiclink`. GitHub and GitLab make a link of the address, and MkDocs does not.

A page belongs to the site when it is in the folder that `docs_dir` names in `mkdocs.yml`, or in
`docs` when `docs_dir` is not set. A `README.md` beside `mkdocs.yml` does not: markmot checks it as
GitHub shows it.

markmot does not check that a link to a website works.


## Links to files

`link-file` checks the links and the images that lead to a file or a folder of the repository.
`link-anchor` checks that the other page has the anchor. Both also read the `<a href>` and the
`<img src>` of raw HTML.

GitHub, GitLab and MkDocs do not read every address in the same way. A link is reported only when it
is wrong for all those that may show the page. A symbolic link does not count: when `docs/index.md`
leads to `../README.md`, markmot checks `README.md` as GitHub shows it, and not as a page of the
site.

This is where each address leads:

| Address                | GitHub and GitLab                           | A page of a MkDocs site                                 |
|------------------------|---------------------------------------------|---------------------------------------------------------|
| `other.md`, `a.png`    | From the folder of the page                 | From the folder of the page                             |
| `<img src="../a.png">` | From the folder of the page                 | From that folder, or from the address of the page       |
| `/other.md`            | From the root of the repository             | From the folder of the pages, or from the root          |
| `/a.png`               | From the root of the repository             | Only with `validation.absolute_links: relative_to_docs` |
| `folder/`, `LICENSE`   | Checked, except a single word such as `docs` or `Makefile` | Not checked: it may be an address of the site           |
| `page.html`            | Not checked: a build may make it            | Not checked                                             |

markmot ignores the part after a `?`, and the line number in `main.rs:12`. Capital letters count, on
macOS and Windows too: on GitHub, a link to `readme.md` does not lead to `README.md`.

markmot does not report a missing file in these cases:

* a `.gitignore` of the repository names the file, or it is in a submodule or a folder such as
  `build` or `target`;
* its source is there, such as `page.md.j2` for `page.md`;
* a plugin of the site may make it, such as mkdocs-gen-files. A hook or a plugin that markmot does
  not know counts as one. So does a plugin of a larger site around this one;
* the file exists in another language, on a site with the `i18n` plugin;
* it comes with a theme, such as `img/favicon.ico`;
* the address leaves the repository, as `../../issues` does;
* a `.gitignore` is over 64 kB, or a `.gitignore` or a `.gitmodules` cannot be read;
* the path has more than 64 parts, or the lists of ignored files are too long to compare.

Some pages are shown in another place than their own folder, or only hold examples.
markmot does not check their links to files:

* the templates of issues and of pull requests, and the pages of a wiki;
* the pages in a folder such as `includes`, `snippets`, `templates` or `vendor`;
* a page or a folder whose name starts with `_`;
* a page with a Jinja tag such as `{{ name }}` outside its code, unless it belongs to a site with
  the `macros` plugin: a tool makes another page of it, often in another repository;
* the pages that `exclude_docs` or `draft_docs` names in `mkdocs.yml`;
* the pages in a subfolder of `tests`, and a `SUMMARY.md`, whose pages mdBook can make.

A page may also belong to a site that MkDocs does not build. markmot assumes so when the page has a
front matter, or when it finds the settings of Docusaurus, Hugo, Jekyll, Sphinx or a similar tool.
It then checks only the links that end in `.md`. The README at the root of the repository is checked
in full, unless it has a front matter: GitHub shows it.

The anchor of another page is not checked when a tool may change it: on a site with several
languages, on one with a plugin that may make pages, and on one where markmot finds the settings of
another tool, such as Docusaurus.

markmot looks for the file on your disk. A file that is there is never reported, even if git ignores
it. markmot also reads `.git/info/exclude`. It does not read the list that git keeps for all your
repositories: when only that list names a missing file, the link is reported.

Standard input has no path, so its links to files are not checked.


## The menu of a site

`nav-page` reads the `nav` of `mkdocs.yml`, and reports each page that does not exist.
It runs when you give markmot a folder that holds all the pages of the site, such as `docs` or `.`.
It does not run when you name each file, as a pre-commit hook does, nor in `markmot hook` or in an
editor.

To leave an entry out, write a comment on its line, or alone on the line above:

```yaml
nav:
  - Home: index.md
  # markmot-ignore nav-page
  - Timetable: timetable.md
```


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

Some pages bring in text from elsewhere, with a Jinja tag, a snippet or mkdocstrings.
Missing anchors, labels and footnotes are not reported anywhere on such a page: the other text may
define them.


## JSON

`--format json` prints one array, empty when there is no mistake. Each mistake is an object:

| Key       | Value                                                     |
|-----------|-----------------------------------------------------------|
| `path`    | The path of the page or of the `mkdocs.yml`, or `<stdin>` |
| `line`    | The line number                                           |
| `column`  | The column, in characters                                 |
| `name`    | The name of the check                                     |
| `code`    | Its code, or `null` when it has none                      |
| `message` | What is wrong                                             |
| `fix`     | How to correct it                                         |


## Exit codes

| Code | Meaning                                                                          |
|------|----------------------------------------------------------------------------------|
| 0    | No page has a mistake                                                            |
| 1    | A page has a mistake                                                             |
| 2    | A file cannot be read, a setting or an argument is wrong, or the command crashed |

When one file cannot be read, markmot reports it and checks the others.

markmot checks the same files as `markmot fmt`. [The command](command.md#which-files-are-formatted)
lists the folders it skips.
