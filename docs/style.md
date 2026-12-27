# The style

This page shows what `markmot fmt` writes, with the default settings. When a block does not look
like you expected, read [What is left as written](exceptions.md).


## At a glance

| Block                     | What markmot writes                                                 |
|---------------------------|---------------------------------------------------------------------|
| Heading                   | Two blank lines above `#` and `##`, one above the others, one below |
| List                      | `*` as the bullet, four spaces for each level                       |
| Paragraph                 | Lines of up to 100 characters                                       |
| Table                     | Columns aligned, if the table fits in the width                     |
| Quote                     | Its content is formatted                                            |
| Admonition or content tab | Its content is formatted                                            |
| Raw HTML                  | Long lines of text are broken, nothing else changes                 |
| Anything else             | Nothing changes                                                     |


## Settings

| Setting                      | Values                           | Default |
|------------------------------|----------------------------------|---------|
| `line-width`                 | A number, 20 or more, or `false` | `100`   |
| `bullet`                     | `"*"`, `"-"`                     | `"*"`   |
| `blank-lines-before-heading` | `1`, `2`                         | `2`     |

With `line-width = false`, markmot keeps the line breaks you typed. It still removes the spaces at
the start and the end of a line, except in a paragraph with a hard break. It also aligns wide
tables. Use it if you write one sentence per line.


## Blank lines

* Blocks are separated by one blank line.
* A heading always gets its blank lines.
* A list right under a paragraph gets a blank line above it. MkDocs then shows a list, and GitHub
  and GitLab show the page as before. When this is not certain, the lines
  [stay as written](exceptions.md#lists).
* If two other blocks touch, markmot does not add a blank line between them. It could change what
  they mean.
* The page ends with a single line break. All line breaks take the form of the first one (LF or
  CRLF).


## Headings

Spaces at the end of a heading are removed. A heading underlined with `===` or `---` stays as it is.


## Paragraphs

A paragraph is refilled: each line takes as many words as fit in the width.

Before:

```markdown
The boat leaves at nine. Bring a coat,
the wind is cold on the lake even in summer, and there is no shelter on the upper deck before the first stop.
```

After:

```markdown
The boat leaves at nine. Bring a coat, the wind is cold on the lake even in summer, and there is no
shelter on the upper deck before the first stop.
```

**Where a line ends.** If a sentence ends within the last 20 characters of the width, the line stops
there. Dots in abbreviations such as `e.g.` do not count.

**What is never split:**

* inline code, a link, inline math, an HTML tag;
* a Jinja tag, or attributes such as `{ .md-button }`;
* a number and a common unit (`19 °C`), or its groups of digits (`18 000`);
* a short label and the URL after it, when they are alone on their line (`Source: https://…`);
* a French quotation mark and its word, or a word and the `:`, `;`, `!` or `?` after it.

**What never starts a line:** a word that Markdown would read as the start of a list, a heading, a
quote or a table, such as `-`, `#`, `1.`, `>` or `|`.

**What starts a new line:** a label in bold at the start of a line, such as `**Note:**`.
The lines after it are joined to it.

**What keeps its own line:** attributes alone on their line, `[!NOTE]` and `[TOC]`.

A paragraph written as a list of entries keeps its line breaks. Examples are lines of `key: value`,
or short lines that all start with a capital letter.


## Lists

Each level is indented by four spaces, under `1.` too. MkDocs needs four spaces to nest a list.
GitHub and GitLab accept them.

Before:

```markdown
1. Take the train:
   - the red line
   - then the ferry
2. Walk to the hut.
```

After:

```markdown
1. Take the train:
    * the red line
    * then the ferry
2. Walk to the hut.
```

* A code block or a table inside an item moves with the item, and its content does not change.
  A quote moves too, and its content is formatted.
* Numbers stay as you typed them.
* If each item is a single paragraph, blank lines between the items are removed. Otherwise they
  stay.
* If two lists follow each other with different bullets, they keep their own bullets.
  With the same bullet, they would become one list.


## Tables

Before:

```markdown
| Stop | Time |
|--|--:|
| Harbour | 9:00 |
| Castle | 9:25 |
```

After:

```markdown
| Stop    | Time |
|---------|-----:|
| Harbour | 9:00 |
| Castle  | 9:25 |
```

If the aligned table is wider than the line width, the rows stay as they are. Only the line under
the header is lengthened to match the header. An emoji counts as two characters.


## Quotes, admonitions and tabs

The content is formatted like a page of its own. The first line of an admonition or a content tab
does not change.

If a line of a quote has no `>`, markmot adds it.


## Raw HTML

Lines of text longer than the width are broken at a space. Lines in `<pre>`, `<code>`, `<script>`,
`<style>` and `<textarea>` do not change.

An element with the attribute `markdown` has its content formatted, if your site uses `md_in_html`.


## Jinja

Sites that use mkdocs-macros can have Jinja tags in their pages.

* A tag inside a sentence is treated as one word. It is never split.
* A tag alone on its line keeps its line.
* A tag that takes several lines keeps them.


## How the render is checked

markmot compares the page before and after, as CommonMark, GitHub and GitLab read it.
It uses the library [comrak](https://github.com/kivikakk/comrak).

The comparison ignores differences in:

* line breaks and extra spaces inside a paragraph;
* the bullets;
* the numbers of a list, after the first one;
* the spaces in a table or in raw HTML;
* the space between the items of a list, when each is a single paragraph.

Everything else must be the same: the words, the code, the links, the math, the HTML, the Jinja
tags, and how blocks are nested.

markmot does not run MkDocs. It follows the way MkDocs reads lists, blocks and tables, but it cannot
check the result.
