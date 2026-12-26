# Changelog


## Unreleased

* The library: `format`, which returns a page formatted or the reason it is left as written,
  `compare`, the render check alone, and `Flavor`, how a site reads its pages, from its `mkdocs.yml`
  and the files that one inherits from (`SiteConfig`), or built from `Flavor::plain`.
  The feature `cli`, on by default, adds the command and its dependencies.
* The command: `markmot fmt`, on pages, folders and the standard input, with `--check` and `--diff`.
  `cli::run` runs it from another program.
* A page keeps its owner, its permissions and its extended attributes.
* Jinja, as the mkdocs-macros plugin reads it, is kept whole. A tag the lexer rejects leaves the
  page as written under a `mkdocs.yml` with that plugin, and is text without a `mkdocs.yml`.
  The library takes either, by `Flavor::unread_jinja`.
* A block whose render would change is kept as written with the ones beside it, and the rest of its
  page is formatted.
* Three settings: `line-width`, `bullet` and `blank-lines-before-heading`.
