# The command

This page is about `markmot fmt`. [Find mistakes](check.md) covers `markmot check`, which reads the
same files and the same settings.


## Exit codes

| Code | Meaning                                                                    |
|------|----------------------------------------------------------------------------|
| 0    | Everything went well. A page left as it was, with a warning, counts too    |
| 1    | With `--check` or `--diff`: a page would change, or cannot be formatted    |
| 1    | With standard input: the text cannot be formatted, and nothing is written  |
| 1    | Another program changed a page at the same time, and markmot left it alone |
| 2    | A file cannot be read or written, or a setting or an argument is wrong     |
| 2    | The command crashed                                                        |

When one file cannot be read, markmot reports it and formats the others.


## Which files are formatted

* In a folder: the `.md` and `.markdown` files, and those of its subfolders.
* Symbolic links inside a folder are not followed.
* `.gitignore` is not read.
* `.git`, `.github`, `.gitlab`, `.venv`, `venv`, `node_modules` and `target` are skipped.

A file or a folder you name yourself is always formatted, even one of these. A hook names each file.
In [the examples](automate.md), the script for Claude Code and Cursor and the pre-commit hook leave
the GitHub and GitLab templates out.


## How a file is replaced

markmot writes a new file next to the page, then renames it over the page. A page is never left half
written.

* The new file keeps the owner, the group and the permissions of the page. On Linux and macOS it
  also keeps the extended attributes, and on Linux the access control lists.
* If one of these cannot be kept, markmot leaves the page as written and reports an error.
* It does the same for a page with several hard links, because the rename would separate them.


## Where settings come from

markmot looks in the folder of the page for a `markmot.toml`, or for a `pyproject.toml` that has a
`[tool.markmot]` table. If there is none, it looks in the folder above, and so on up to the root of
the repository. It uses the first one it finds. If a folder has both files, it uses `markmot.toml`.

Outside a repository, it stops at the current folder. If the page is not under the current folder,
it stops at the folder you named.

An option on the command line wins over the file.


## What is read from `mkdocs.yml`

markmot looks for a `mkdocs.yml` or a `mkdocs.yaml` in the same way. Outside a repository, it looks
in every folder above the page. If the file has an `INHERIT` key, it reads that file as well.

It uses two things:

* **the extensions**: `admonition`, `pymdownx.details`, `pymdownx.tabbed` and `md_in_html`;
* **the settings of mkdocs-macros**: its delimiters, and which pages it renders.

Without a `mkdocs.yml`, markmot allows all four extensions and uses the default Jinja delimiters.

| A `{{`, `{%` or `{#` that Jinja cannot read | What markmot does             |
|---------------------------------------------|-------------------------------|
| Without a `mkdocs.yml`                      | It treats it as text          |
| With the macros plugin                      | It leaves the page as written |
| With a `mkdocs.yml` without that plugin     | It treats all braces as text  |

markmot reads no environment variable. For `!ENV [NAME, default]`, it uses the default.
If there is no default and the page depends on the value, it reports an error.


## Wrong settings

markmot reports a wrong file once, with the line number when there is one. The pages that use that
file are left as written. The others are formatted, and the exit code is 2.

These are errors:

* an unknown key;
* a value of the wrong type;
* the name of a check that does not exist;
* a symbolic link to a file that does not exist;
* a file outside the repository, reached through a symbolic link or `INHERIT`.
