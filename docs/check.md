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
of the name in `enable`, in `disable` and in a comment.

| Check                  | Code  | Default  | What it finds                                               |
|------------------------|-------|----------|-------------------------------------------------------------|
| `heading-level`        | MD001 | on       | A heading skips a level                                     |
| `one-title`            | MD025 | on       | The page has a second heading of level 1                    |
| `heading-space`        | MD018 | on       | A heading has no space after its `#`                        |
| `link-reversed`        | MD011 | on       | The brackets of a link are the wrong way round              |
| `link-empty`           | MD042 | on       | A link has no address                                       |
| `reference-missing`    | MD052 | on       | A link uses a label the page does not define                |
| `link-anchor`          | MD051 | on       | A link leads to an anchor the page does not have            |
| `link-file`            | MD057 | on       | A link or an image leads to a file that does not exist      |
| `anchor-shared`        | MD080 | on       | Two entries of a table of contents lead to the same heading |
| `look-alike`           | MD095 | on       | An address has a letter that only looks like a Latin one    |
| `nav-page`             | MD074 | on       | The menu of a MkDocs site names a page that does not exist  |
| `footnote-missing`     | MD066 | on       | A footnote is used but not defined                          |
| `footnote-empty`       | MD068 | on       | A footnote has no text                                      |
| `table-cells`          | MD056 | on       | A table row has more or fewer cells than the header         |
| `table-row-apart`      | MD075 | on       | A blank line separates rows from their table                |
| `fence-unclosed`       |       | on       | A code block is never closed                                |
| `fence-nested`         | MD070 | on       | A code block inside another one closes it                   |
| `comment-unclosed`     | MD086 | on       | A comment is never closed                                   |
| `html-markdown`        | MD091 | on       | Markdown inside HTML is shown as typed                      |
| `blank-line-missing`   |       | on       | MkDocs needs a blank line above a list or a table           |
| `list-number`          |       | on       | A list starts at 2 or more, and MkDocs numbers it from 1    |
| `marks-shown`          |       | on       | Marks such as `[!NOTE]` or `~~` are shown as text           |
| `image-description`    | MD045 | on       | An image has no description                                 |
| `emphasis-spaces`      | MD037 | on       | A space inside `**` or `__` stops the bold                  |
| `merge-marks`          | MD092 | on       | The marks of a merge conflict are still in the page         |
| `broken-characters`    | MD083 | on       | Characters were damaged by a wrong encoding                 |
| `bare-address`         | MD034 | MkDocs   | An address is not a link on MkDocs                          |
| `ignore-unknown`       |       | on       | A markmot-ignore comment names no known check               |
| `code-language`        | MD040 | off      | A code block does not name its language                     |
| `first-title`          | MD041 | off      | The page does not start with a heading of level 1           |
| `bold-title`           | MD036 | off      | A line in bold or italics is used as a heading              |
| `same-heading`         | MD024 | off      | Two headings of a section have the same text                |
| `heading-punctuation`  | MD026 | off      | A heading ends with a full stop, a comma or a colon         |
| `section-empty`        | MD082 | off      | A section has no content                                    |
| `heading-bold`         | MD093 | off      | A whole heading is in bold                                  |
| `link-text`            | MD059 | off      | The text of a link does not show where it leads             |
| `definition-unused`    | MD053 | off      | The definition of a link or a footnote is never used        |
| `footnote-order`       | MD067 | off      | The footnotes are not defined in the order of their use     |
| `contents-outdated`    | MD073 | off      | A table of contents does not have all the headings          |
| `bold-amount`          | MD081 | off      | The page has too much bold                                  |
| `invisible-characters` | MD084 | off      | The page has a character that nobody sees                   |
| `html-element`         | MD033 | settings | The page has an HTML element that is not allowed            |
| `page-headings`        | MD043 | settings | The page does not have the required headings                |
| `name-spelling`        | MD044 | settings | A name is written with the wrong capitals                   |
| `word-forbidden`       | MD061 | settings | The page has a forbidden word                               |
| `folder-link`          | MD102 | settings | A link leads to a folder that must stay apart               |

In the third column, `MkDocs` means that the check runs only on the pages of a MkDocs site that does
not use `pymdownx.magiclink`. GitHub and GitLab make a link of the address, and MkDocs does not.
`off` means that the check runs once you [turn it on](#turn-a-check-on-or-off). `settings` means
that it runs once [its table](#checks-that-need-settings) is in your settings file.

A page belongs to the site when it is in the folder that `docs_dir` names in `mkdocs.yml`, or in
`docs` when `docs_dir` is not set. A `README.md` beside `mkdocs.yml` does not: markmot checks it as
GitHub shows it.

`blank-line-missing` and `list-number` run only on the pages of a MkDocs site. `marks-shown` reports
marks that one side reads and the other does not:

* On a page of a MkDocs site, it reports `> [!NOTE]`, `~~text~~`, `- [ ]`, `[^1]`, a list written
  `1)`, a `\` at the end of a line, and a code block whose first line MkDocs does not read.
  It reports a mark only when `mkdocs.yml` does not have the extension that reads it.
* Elsewhere, it reports `!!! note` with its text indented, which GitHub and GitLab show as text.
  It does this in a page at the root of a repository, and in a `README.md`. Any other page may
  belong to a site whose settings are in another folder. So may a `README.md` in a folder named
  `docs`, `doc`, `documentation`, `content` or `pages`: nothing is reported there either.

These three checks report nothing on a site with an extension, a plugin or a hook that markmot does
not know, because it may read these marks.

markmot does not check that a link to a website works.


## Checks that are off

Some of them follow a rule that you can only guess from the list above:

* `heading-punctuation` reports a full stop, a comma, a colon or a semicolon at the end of a
  heading. A question mark and an exclamation mark are right. So is a full stop after a number, or
  after a word that may be an abbreviation. Such a word has four letters or less, as in `etc.`, or
  the text of the page never has it without a full stop, as in `Bahnhofstr.`.
* `section-empty` does not report the title that opens the page, the last section, a heading with a
  link, nor a heading with a version number. A comment under a heading counts as content, and so
  does `[//]: # (a note)`.
* `heading-bold` does not report a heading in italics, which may be the title of a book.
* `link-text` knows these texts, in English and in French, and no other language: here, click, click
  here, click this link, find out more, learn more, link, read more, see here, this link;
  ce lien, cliquer ici, cliquez ici, en savoir plus, ici, lien, lire la suite.
* `definition-unused` does not report a definition used as a comment, such as `[//]: # (a note)`,
  nor a page that only holds definitions for other pages to include.
* `contents-outdated` reads a list as a table of contents when it has three entries or more, each
  one a link to a heading below it, in the order of the page. Most of the entries have the text of
  their heading. A heading is missing when the list names other headings of the same level in the
  same section, and no other link of the section that holds the list leads to it.
  To leave a heading out, write `<!-- omit in toc -->` on its line, or above it. When many headings
  are missing, or when the list also leads to other pages, nothing is reported: the list is then a
  choice.
* `bold-amount` counts the letters of the paragraphs and of the lists, in a page of 300 letters or
  more. It reports the page when more than 25 % of them are in bold.
* `invisible-characters` reports the zero width characters, the direction marks and the soft hyphen,
  outside code. It does not report them where an emoji or a script needs them, such as Arabic, Hindi
  or Thai, nor after an `@` or a `#`, where they stop a mention.


## Checks that need settings

Each of these checks has its own table, with the name of the check. It runs once the table is there:
you do not write it in `enable`. In a `pyproject.toml`, `[check.name-spelling]` is
`[tool.markmot.check.name-spelling]`.

`disable` turns the check off again, and a [comment](#leave-out-a-mistake-in-a-page) leaves it out
in a page, as for the others.

A path in these tables starts from the folder of the settings file. markmot does not check that it
exists.

### `html-element`

The elements that raw HTML may have. Any other one is reported.

```toml
[check.html-element]
allow = ["br", "details", "summary"]
```

`allow = []` allows none. A name that is no HTML element, such as `<file>`, is reported too: a
browser hides it. Write it between backticks.

### `page-headings`

The headings that the pages of a folder must have, with their `#`, in this order.

```toml
[check.page-headings.paths]
"docs/recipes" = ["## Ingredients", "## Steps"]
"docs/recipes/index.md" = []
```

* The key is a folder or a page. `"."` stands for the folder of the settings file.
* When several keys hold a page, markmot takes the longest one. An empty list asks for nothing.
* Write a heading as in a page. Bold, code and links make no difference: ``"## `foo`"`` and
  `"## foo"` are the same.
* The page can have other headings, before, between and after. Capitals do not count.
* A page is not checked when a Jinja tag or a snippet may bring in some headings.
* The mistake is about the whole page. To leave it out, write `markmot-ignore-page` in the comment.

### `name-spelling`

The names that have one spelling.

```toml
[check.name-spelling]
names = ["GitHub", "JavaScript", "Visual Studio Code"]
```

`Github` and `github` are then reported. These are not:

* a name in code, in an address, in the name of a file such as `github.md`, or in raw HTML;
* a part of a longer name, such as `github-cli` or `@github`;
* a name alone between quotation marks;
* a name in a title written all in capitals.

### `word-forbidden`

The words that your pages must not have. An entry can be several words.

```toml
[check.word-forbidden]
words = ["simply", "of course"]
```

Capitals do not count. A plural is another word: write it too. As for `name-spelling`, nothing is
reported in code, in an address, nor inside a longer word. A word alone between quotation marks is
not reported either.

### `folder-link`

The folders whose pages must not link to each other.

```toml
[check.folder-link]
folders = ["docs/en", "docs/fr"]
```

Give two folders or more. A link to an image or to another file of these folders is not reported.
Neither is a link in a page whose links are not checked, as [the next section](#links-to-files)
explains.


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

The other checks keep their default. A name that no check has is an error. So is a check that is in
both lists, and one in `enable` that [needs settings](#checks-that-need-settings) and has none.
[The command](command.md#where-settings-come-from) explains which file markmot reads.


## Leave out a mistake in a page

A comment leaves out a check for the next block: a paragraph, a list, a table, an admonition.
Above definitions of links, it leaves the check out for all of them, up to the next blank line.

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
