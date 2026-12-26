# The style

What `markmot fmt` writes, block by block. The settings are named by their key; the figures are
those of the defaults.

A page is cut into blocks line by line. A block of a kind listed here is rewritten.
Any other block is kept byte for byte, and only the blank lines around it change.
So is a block of these kinds that the renderers read otherwise than one another, or one whose render
would change ([The render check](#the-render-check)): the rest of the page is formatted.

| Block           | What is written                                                        |
|-----------------|------------------------------------------------------------------------|
| Any             | One blank line between two blocks that a blank line parts              |
| Heading         | Two blank lines above a `#` or `##`, one above a deeper one, one below |
| List            | `*` at every level, four spaces a level, ordered markers kept          |
| Prose           | Lines filled as late as possible up to 100 characters                  |
| Table           | Columns padded to their widest cell when the rows fit in the width     |
| Quote           | Its content formatted as a text of its own behind `> `                 |
| Admonition, tab | Its body formatted as a text of its own, four spaces in                |
| Raw HTML        | Its lines kept, a long line of text broken at its spaces               |
| Everything else | As written                                                             |


## Settings

| Key                          | Values                       | Default |
|------------------------------|------------------------------|---------|
| `line-width`                 | A number from 20 up, `false` | `100`   |
| `bullet`                     | `"*"`, `"-"`                 | `"*"`   |
| `blank-lines-before-heading` | `1`, `2`                     | `2`     |

* **`line-width = false`** keeps each line of a paragraph as typed. Only its indentation and its
  trailing spaces change. Lines of raw HTML are not broken, and a table is aligned however wide its
  rows are, up to 200 characters a column.

    Why: joining a paragraph into one line would rewrite every page wrapped by hand, and a page
    written one sentence a line would lose the breaks its author chose. Lines kept as typed change a
    text the least.

* **`bullet`**: a list the bullet would join to the one beside it keeps its own markers.
  `* a` right above `- b` is two lists to CommonMark.
* **`blank-lines-before-heading`** counts above a heading of level 1 or 2. A deeper heading takes
  one blank line.


## Blank lines

* Two blocks that touch, no blank line between them, keep touching, and the lower one is kept as
  written, next to a heading aside. A list under a line of text is more of that text to
  Python-Markdown and a list to CommonMark.
* In a list whose items each hold one paragraph, the blank lines between the items go: its items
  render as text rather than paragraphs. A list holding an item of more than one block (two
  paragraphs, a paragraph and a fence, a sub-list) keeps its blank lines, and none is added.
  A sub-list is tightened on its own.
* A heading loses its trailing spaces, after a closing run of `#` too. A setext heading, one with a
  line of `=` or `-` under it, is kept as written, one blank line above it whatever its level.
* A page ends on one line ending, unless a `<pre>` never closed holds its last blank lines.
  Its line endings are those of its first line, and a byte order mark stays.


## Prose

* **The end of a sentence**: a `.`, `?`, `!` or `;` within the last 20 characters ends the line.
  The `.` of an abbreviation (`e.g.`, `etc.`) or of an ellipsis ends nothing.
* **Never split**: a code span, a link, inline math, an HTML tag, an HTML comment, a Jinja tag on
  one line, and an `attr_list` attribute list (`{ .md-button }`, `{: #id }`), which stays with the
  element before it. A code span keeps its spaces.
* **Never at the start of a line**: a word that would open a block there, such as `-`, `#`, `1.`,
  `>`, `|`, `===`, `!!!` or `[name]:`. It stays on the line of the word before it.
* **French typography**: a guillemet stays with its word, and `:`, `;`, `!` and `?` with the word
  before them. A no-break space (U+00A0, U+2007, U+202F) binds the words around it.
* **A number** stays with the unit or the group of three digits after it: `18 000`, `19 °C`, `10 %`.
  The units are `%`, `‰`, `°C`, `°F`, a currency sign, `ms`, `s`, `min`, `h`, `kB`, `MB`, `GB`,
  `TB`, `W`, `kW`, `Wh`, `kWh`, `MWh`, `mm`, `cm`, `m`, `km`, `m²`, `m³`, `g` and `kg`.
* **A label and a URL** alone on a line (`Diff: https://…`) stay whole, however long.
  The label holds at most 3 words and 30 characters, its colon included. Past the first line of a
  paragraph, it opens on a capital letter: a lowercase one continues the sentence above it.
* **A line of its own**: a `**Label:**` line opens one, and an attribute list alone on its line, an
  alert's marker (`[!NOTE]`), `[TOC]` and `[[_TOC_]]` keep theirs.
* **One entry a line**: a paragraph written as a list of entries is kept as written.
  It holds two lines or more, all code spans, all names with an address in angle brackets, all
  `key: value` lines, or all short lines that open on a capital letter or a number.
  A line that could not take the first word of the next one was broken by the width, and is prose.
* **Kept as written**: a paragraph holding inline HTML at the start of a line, a hard line break, a
  link or abbreviation definition, a snippet inclusion (`--8<-- "file.md"`), a setext heading's
  underline, or a line opening on `#` or `>`. So is one whose spaces or line breaks show:
    * in a `<pre>`, `<textarea>`, `<script>` or `<style>`, up to its end tag;
    * in the quoted value of an attribute that spans lines;
    * in math whose `%`, unless escaped, opens a TeX comment that the end of its line ends.
* **Behind a deep indentation**, which leaves less than 20 characters of the width, the lines stay
  as typed.
* **A line breaks at a space or a tab** and nowhere else: an ideographic space (U+3000) or an em
  space is part of its word.


## Kept whole

* **Front matter** in YAML (`---`), TOML (`+++`) or JSON (`;;;`), when it opens the page, with the
  text right under it, up to a blank line. A heading right under it is formatted.
* **A block opening on `:::`**: a container up to the `:::` that closes it, or an identifier
  mkdocstrings documents, with its indented options.
* **A block opening on `///`**, as `pymdownx.blocks` reads one, up to the `///` that closes it.
* **A definition list**: its terms and each line of its `: ` descriptions.
* **Code indented by a tab**, as by four spaces, and any other block a tab indents that far.
* **A list that holds a line opening on `:::` or `///`**, or an element that keeps its spaces and
  closes in another block.


## Lists

Every item moves to four spaces a level, under `1. ` too. A block nested in an item (a paragraph, a
fence, a quote, a table) moves with it, and on to four spaces past the item's marker when it sits
short of them. Every line of a block moves by the same amount, which keeps a fence's code byte for
byte, and a table nested in an item moves without being aligned.

Why: Python-Markdown nests a block from four spaces on, where CommonMark takes the column of the
item's text. At four spaces, both nest it.

* **A list keeps its own indentation**, its blocks where they are, when the nesting would change it:
    * the list renders otherwise to CommonMark, GitHub or GitLab once nested: a sub-list two spaces
      under `1. `, short of the item's text, is a list of its own to them;
    * an item opens on `1)`, which Python-Markdown reads as text;
    * a block that has to move holds lines at different indentations, a fence's content aside;
    * a line of indented code would land where CommonMark reads code and Python-Markdown text.
* **A marker right under a line of prose** continues that paragraph, as Python-Markdown reads it,
  unless that line ends on `:`. The lines are kept as written either way, and so are the ones
  indented under them past a blank line, which CommonMark reads in the last item.
* **A tag alone on its line, right under the text of an item** and short of it (`<br>`, `</span>`),
  keeps the whole list as written: CommonMark reads it in the item, and GitHub ends the list there.
  The tag of a block (`</div>`) ends it for every renderer.
* **A list is kept as written, whole**, when an item of it is read in two ways:
    * its marker stands alone on its line: Python-Markdown reads a paragraph;
    * it opens on a fence, as in `` * ```js ``, on an admonition or on a content tab:
      Python-Markdown reads text;
    * its text opens past four spaces after its marker: CommonMark reads code;
    * a tab follows its marker, or indents a block nested in it;
    * a raw HTML block right under its text goes on into the next item, no blank line between them.
* **A task item** (`* [ ] text`) keeps its marker, its checkbox and its first word on one line.
* **A line right under a fence** nested in an item opens a block of its own. A fence less than two
  spaces in ends the list.
* **A raw HTML block or a thematic break** less than four spaces in ends the list, as
  Python-Markdown reads it. The lines indented under it are kept as written.


## Tables

* A table opens at most three spaces in, on `|` or as a header over a separator row of as many
  cells, and runs to the next blank line, fence or raw HTML block.
* A table too wide once aligned keeps its rows, and its separator is padded to the header.
  When its rows open and close on no pipe, it is kept as written, separator included: outer pipes on
  the separator alone would make it no table to Python-Markdown.
* A table with a column wider than 200 characters keeps its rows too, whatever `line-width` is.
  Aligned, each of its rows would take the width of that column.
* A table that would take over four times its length as typed once aligned, and 4 kB more, keeps its
  rows too: one long cell over many short rows.
* A table with a row, its last one aside, ending on two spaces is kept as written: a renderer
  without tables breaks the line there.
* A table whose header and separator disagree on the outer pipes is kept as written.
  A header that opens a raw HTML block opens no table.
* A table in a quote or in an element carrying `markdown` counts the prefix of its lines in its
  width.
* A width is a display width: an emoji counts two columns. Alignment colons are kept.
* A table with a fence right under it, one with a code span across a `|`, one in an admonition and
  one in a list item are kept as written.


## Quotes, admonitions and tabs

* **A quote** opens on `>` at the first column, or at the column of the item it is nested in.
  A lazy line, under a line of the quote and with no `>` of its own, takes one. When that line is
  out of the quote to CommonMark, under a heading, a fence or an empty `>`, the quote is kept as
  written. So are a quote with no text, one with a tab right after a `>`, and one with a lazy line
  past six levels of nesting.
* **An admonition** opens on `!!!` with a type, or on `???` with a type, a title or both.
  **A content tab** opens on `===` with a title in double quotes. The first line is kept as written.
* **An extension that is off** leaves its blocks as written: `admonition`, `pymdownx.details` and
  `pymdownx.tabbed` are read from the `markdown_extensions` of the nearest `mkdocs.yml`.
  A page without a `mkdocs.yml` has all three.
* **Past 32 levels** of quotes, admonitions and HTML elements, the text is kept as written, and so
  is a quote past the sixth one held in another's list. A page with admonitions nested past 32
  levels is left as written when anything in it would change: the render check stops there.


## Raw HTML

A comment or a block-level element runs to its closing `-->` or end tag, blank lines included, as
Python-Markdown reads it. An element carrying `markdown`, its tags alone on their lines, has its
content formatted as Markdown where `md_in_html` is on, unless a line of that content is indented or
opens on a `<`: the element is then kept. In any other, a line of text past the line width is broken
at its spaces, outside `<pre>`, `<code>`, `<script>`, `<style>`, `<textarea>`, comments and tags
that span lines. Past a blank line, where CommonMark reads Markdown again, an element holding more
than prose (a list, a table, code, a link definition) is kept as written from there on.

CommonMark runs a raw HTML block on to the next blank line. A block that touches a tag alone on its
line (`<a name="x" />`), or the start or end tag of a block-level element, is kept with it up to
that blank line.


## Jinja

The mkdocs-macros plugin renders the Jinja of a page before Markdown reads it. The tags are found
with MiniJinja's lexer.

| A tag                                 | What happens                                          |
|---------------------------------------|-------------------------------------------------------|
| On one line, with prose around it     | One word of the paragraph, moved by the fill, unsplit |
| On lines holding only tags            | The lines are kept, moved with their block            |
| Spanning lines, a blank line included | Its lines are kept, the prose around them filled      |

* The delimiters, `render_by_default` and the plugin itself are read from the nearest `mkdocs.yml`.
  A page without a `mkdocs.yml` is read with the default delimiters.
* An environment variable (`!ENV [NAME, default]`) stands for its default, and is an error without
  one. When it sets which pages are rendered (`render_by_default`), the Jinja of every page is read.
* With `force_render_paths` set, the Jinja of every page is read, whether or not the page is one of
  those paths.
* Braces are text on a page the plugin does not render: no `macros` plugin in its `mkdocs.yml`, one
  with `enabled: false`, or `render_macros: false` in the front matter of the page.
* A tag the lexer rejects, one never closed for instance, depends on the `mkdocs.yml`:
    * with the macros plugin, the page is left as written, its line named;
    * without a `mkdocs.yml`, the delimiter opening that tag is text, and the tags after it are
      read. A page with over 100 of them, or with tags that would have it read over 16 MB again, is
      left as written.
* A page whose Jinja is read and that holds a character from U+E000 to U+E003 is left as written:
  they stand for the tags while a page is formatted.
* `{#id}` opens a Jinja comment: a page the plugin renders writes the attribute list `{: #id }`.


## The render check

A page is written once it is found to render the same before and after. Each block that would not is
kept as written, with the two beside it and the blank lines between them, and the rest of the page
is written and checked again. Where that is not enough, more of the blocks around it are kept at
each of the tries that follow. The command names such a page, and its exit code is that of any
other:

```text
markmot: docs/a.md:12: 2 blocks left as written: formatting them would change the render
```

The line is that of the first of these blocks, and the count leaves out the ones beside them.

A page that still renders otherwise after four more tries is left as written, and the warning names
the line, the renderer and the first node that differs. So is one the formatter and the check would
read over 32 times to get there, a page under 256 kB counting for that much.

A page whose text would be over ten times as long once formatted, and 64 kB more, is left as written
too, before its render is checked: the memory taken stays within bounds. So is a page holding a
carriage return that no line feed follows: CommonMark ends a line there, and most editors show
nothing.

The text is formatted again until a pass changes nothing: a formatted page stays as it is.
A page that four passes still change is left as written.

* **The renderers**: CommonMark; GitHub, with its tables, strikethrough, autolinks, task lists,
  footnotes and alerts; GitLab, with multi-line quotes, math, front matter and description lists on
  top. Each reads the page through `comrak`.
* **What may differ**: a line break and a space inside a paragraph, a run of spaces, a bullet, the
  numbers of a list past its first, the padding of a table, the spaces of raw HTML, and a list of
  single paragraphs going from loose to tight.
* **What may not**: the blocks and their nesting, every word, the code, the destination and the
  title of a link, the inline HTML, the math and the text of each Jinja tag.
* **Admonitions and tabs** are code to CommonMark. Each is lifted out and compared as a document of
  its own.
* **Python-Markdown** is not one of the renderers checked: it is a Python library, which the
  formatter does not run. The rules of this page follow the way it reads lists, blocks and tables.
