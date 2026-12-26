# What is left as written

markmot leaves a block as written when formatting it could change how it renders.
This page lists the common cases. You do not need it to use markmot: read it when a block does not
change and you want to know why.


## With a warning

If a block would render differently, markmot leaves it as written, with the blocks right next to it.
It formats the rest of the page and warns you:

```text
markmot: docs/a.md:12: 2 blocks left as written: formatting them would change the render
```

12 is the line of the first block. The exit code does not change.

markmot leaves the **whole page** as written, with a warning that gives the reason, when:

* the page would still render differently after five tries;
* the page would still change after being formatted four times;
* the page would become longer than ten times its size plus 64 kB;
* checking the page would take too much work;
* the page has a carriage return without a line feed. Most editors do not show it;
* the page has one of the characters U+E000 to U+E003, and markmot reads [Jinja](#jinja) on this
  page. It needs these characters for itself;
* the page has admonitions nested more than 32 levels deep, and something else to format;
* the site uses the macros plugin, and Jinja cannot read a tag of the page.


## Without a warning

### Blocks markmot does not format

* Front matter, in YAML (`---`), TOML (`+++`) or JSON (`;;;`).
* Code blocks, with a fence or indented by four spaces or a tab.
* Definition lists and footnotes.
* Blocks of math between `$$`, and quotes between `>>>`.
* A paragraph, a list or a table that touches the block above it, with no blank line between them.
* Blocks that start with `:::` or `///`.
* Admonitions and tabs, if the extension is not in your `mkdocs.yml`.

### Paragraphs

* A paragraph with a line that ends in a hard break (two spaces or `\`).
* A paragraph with a line that starts with HTML, `#` or `>`.
* A paragraph that holds a link definition, an abbreviation or a `--8<--` inclusion.
* A paragraph where spaces matter: in a `<pre>`, in an attribute written on several lines, or in
  math with a `%` comment.
* A paragraph indented so far that its lines have room for fewer than 20 characters.

### Lists

MkDocs and GitHub do not read every list in the same way. When they disagree, markmot keeps the list
as you typed it.

The whole list stays as written when one of its items:

* has its bullet alone on the line;
* starts with a code fence, an admonition or a content tab;
* has more than four spaces, or a tab, after its bullet;
* contains a line that starts with `:::` or `///`;
* has a tag such as `<br>` or `</span>` alone on the next line, not indented enough;
* has a second paragraph, or another block, that touches the next item. Add a blank line between
  them to have the list formatted.

A list with raw HTML that continues into the next item stays as written too, with a warning.

The list is formatted but keeps its own indentation when:

* it is numbered with `1)`. MkDocs does not read it as a list;
* four spaces would change its nesting. This happens to a list indented by two spaces under `1.`,
  which GitHub reads as a separate list;
* a block inside it has lines with different indentations.

Items indented by a tab stay as written, with their bullets. The items around them are formatted.

A line that starts with a bullet right under a paragraph is not always a list. MkDocs reads it as
more text, unless the paragraph ends with `:`. markmot keeps such lines as written.

### Tables

The rows of a table stay as written when:

* a column is wider than 200 characters;
* the aligned table would be longer than four times its size plus 4 kB.

The whole table stays as written when:

* it is in a list item or an admonition;
* one of its rows has more or fewer cells than the header;
* the header has outer pipes and the line under it does not, or the reverse;
* it has no outer pipes and is too wide to be aligned;
* a code block touches its last row;
* an inline code contains a `|`;
* one of its rows, except the last, ends with two spaces.

### Quotes and nested blocks

* A quote with no text, or with a tab after a `>`.
* A quote with a line that has no `>`, when GitHub does not read that line as part of the quote.
* Quotes and HTML nested more than 32 levels deep.

### Raw HTML

* An element with the attribute `markdown`, if a line of its content is indented or starts with `<`.
* The part of an element that follows a blank line, if it holds a list, a table or code.
* Text right under a tag that stands alone, such as `<a name="x" />`, or right after an end tag such
  as `</div>`. This goes on up to the next blank line.


## Jinja

markmot reads Jinja tags if your `mkdocs.yml` has the macros plugin, or if there is no `mkdocs.yml`.
Otherwise it treats the braces as text. It does the same for a page that the plugin does not render,
for instance one with `render_macros: false` in its front matter.

In Jinja, `{#` starts a comment. If you use the macros plugin and give a heading an id, write
`{: #id }` rather than `{#id}`.

A page without a `mkdocs.yml` can hold up to 100 braces that Jinja cannot read. Beyond that, the
whole page is left as written.
