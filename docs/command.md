# The command

This page is about `markmot fmt`. [`markmot hook`](#markmot-hook) and
[`markmot server`](#markmot-server) are at the end. [Find mistakes](check.md) covers
`markmot check`, which reads the same files and the same settings. `markmot check` also reads the
pages that your links lead to. It reads `.gitignore` to know which missing files a build may make.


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
* A page that `.gitignore` names is formatted too.
* `.git`, `.github`, `.gitlab`, `.venv`, `venv`, `node_modules` and `target` are skipped.

A file or a folder you name yourself is always formatted, even one of these. pre-commit names each
file: [its example](automate.md#pre-commit) leaves the GitHub and GitLab templates out.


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

`markmot check` also reads the folder of the pages, the folder of the theme (`custom_dir`),
`exclude_docs`, `draft_docs`, `validation.absolute_links`, the menu, and the names of the plugins
and of the hooks. It runs none of them.

Without a `mkdocs.yml`, markmot allows all four extensions and uses the default Jinja delimiters.

| A `{{`, `{%` or `{#` that Jinja cannot read | What markmot does             |
|---------------------------------------------|-------------------------------|
| Without a `mkdocs.yml`                      | It treats it as text          |
| With the macros plugin                      | It leaves the page as written |
| With a `mkdocs.yml` without that plugin     | It treats all braces as text  |

markmot does not read the variable of `!ENV [NAME, default]`. It uses the default.
If there is no default and the page depends on the value, it reports an error.


## Wrong settings

markmot reports a wrong file once, with the line number when there is one. The pages that use that
file are left as written. The others are formatted, and the exit code is 2.

These are errors:

* an unknown key;
* a value of the wrong type;
* the name of a check that does not exist;
* a value that [a check](check.md#checks-that-need-settings) does not take;
* a symbolic link to a file that does not exist;
* a file outside the repository, reached through a symbolic link or `INHERIT`.


## `markmot hook`

An AI agent's tool runs this command after each edit. [Run markmot automatically](automate.md) has
the settings of each tool. The command takes no argument: it reads the JSON that the tool sends on
the standard input.

It formats the page as `markmot fmt` does, then looks for mistakes as `markmot check` does.
To check anchors, it also reads the pages that the links lead to. It does not check the menu of the
site.

The JSON is enough to recognize the tool, and the command answers in the way that this tool reads:

| Tool        | Event           | When a mistake is left                                   |
|-------------|-----------------|----------------------------------------------------------|
| Claude Code | `PostToolUse`   | A message on the standard error, and the exit code 2     |
| Codex       | `PostToolUse`   | A message in JSON on the standard output, and the code 0 |
| Cursor      | `afterFileEdit` | Nothing, and the code 0: Cursor takes no message here    |
| Gemini CLI  | `AfterTool`     | A message in JSON on the standard output, and the code 0 |

The edit is already done when the command runs. No exit code undoes it or stops the agent.

The command prints nothing and exits with 0 when no mistake is left. It does the same, and changes
nothing, when the file:

* does not end with `.md` or `.markdown`, or is a link to a file that does not;
* is outside the project, once the symbolic links are followed;
* is in a folder that `markmot fmt` skips, such as `.github` or `node_modules`;
* no longer exists.

The project is the repository that holds the folder the agent works in. Outside a repository, it is
that folder. The agent's tool can give several folders: in `CLAUDE_PROJECT_DIR`,
`CURSOR_PROJECT_DIR` or `GEMINI_PROJECT_DIR`, and in the JSON. A page in one of these projects is
formatted.

When a page cannot be formatted, the agent gets a message only if it can correct the cause, such as
a Jinja tag that is never closed.

The exit code is 1, with one line on the standard error, when the JSON cannot be understood.
In Cursor, it is also 1 when a setting is wrong, or when the page cannot be read or written.
The other tools give that error to the agent, in the same way as a mistake.


## `markmot server`

An editor runs this command, to format your pages and to show their mistakes as you type.
[Use markmot in your editor](editors.md) has the settings to copy.

It is a language server: it reads messages on the standard input, and writes its answers on the
standard output. Do not run it yourself in a terminal.

| Code | Meaning                                             |
|------|-----------------------------------------------------|
| 0    | The editor stopped the server                       |
| 1    | The editor closed without stopping the server       |
| 1    | The editor sent a message whose end cannot be found |
