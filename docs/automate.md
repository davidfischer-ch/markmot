# Run markmot automatically

Copy an example into your repository. For an AI agent or pre-commit,
[install markmot](https://davidfischer-ch.github.io/markmot/#install) first. The GitHub and GitLab
checks install it themselves.

| To format                         | Use                                                                   |
|-----------------------------------|-----------------------------------------------------------------------|
| what an AI agent has just written | [Claude Code], [Codex], [Cursor], [Gemini CLI], [opencode], [another] |
| what you are about to commit      | [pre-commit]                                                          |

To refuse a page that is not formatted or has a mistake, add a check in [GitHub Actions] or [GitLab
CI].

Your [settings](https://davidfischer-ch.github.io/markmot/#settings) stay in `markmot.toml` or
`pyproject.toml`. All the tools below use them. In the commands, replace `docs README.md` with your
own folders and files.


## Claude Code

Add this to `.claude/settings.json`:

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Edit|Write",
        "hooks": [{ "type": "command", "command": "markmot", "args": ["hook"] }]
      }
    ]
  }
}
```

After each edit, Claude Code runs `markmot hook`. The page is formatted, and Claude reads the
mistakes that are left. [What the agent reads] shows an example.


## Cursor

Add this to `.cursor/hooks.json`:

```json
{
  "version": 1,
  "hooks": {
    "afterFileEdit": [{ "command": "markmot hook" }]
  }
}
```

The page is formatted, but the agent does not read its mistakes: Cursor gives an `afterFileEdit`
hook no way to send a message to the agent. To have the mistakes corrected, add this to `AGENTS.md`:

```markdown
After you change a Markdown page, run `markmot check <page>` and correct the mistakes of your text.
```


## Codex

Add this to `.codex/hooks.json`, then run `/hooks` in Codex to approve the hook:

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Edit|Write",
        "hooks": [{ "type": "command", "command": "markmot hook" }]
      }
    ]
  }
}
```

Codex can change several pages at once. Each one is formatted, and Codex reads the mistakes of all.


## Gemini CLI

Add this to `.gemini/settings.json`:

```json
{
  "hooks": {
    "AfterTool": [
      {
        "matcher": "write_file|replace",
        "hooks": [{ "type": "command", "command": "markmot hook" }]
      }
    ]
  }
}
```

The page is formatted, and Gemini reads the mistakes that are left.


## What the agent reads

When a mistake is left, Claude, Codex and Gemini read a message like this one:

```text
Correct the mistakes in the text you have just written, and leave the others:
/home/me/site/docs/trip.md:11:1: image-description: the image has no description; fix: write between the brackets what it shows
```

* The lines are those of `markmot check`. [Find mistakes](check.md) lists the checks.
  Broken links to other files of the project are among them.
* When a link leads to a missing file, the message ends with this line:
  `If you are about to create a missing file, keep its link.` An agent often writes a link before
  the page it leads to.
* The message shows 20 mistakes at most. It then gives the command that prints them all.
* When nothing is wrong, the agent reads nothing.
* Each line has 300 characters at most. A longer one is cut, and `…` shows where.
* The message does not explain how to [leave out a mistake](check.md#leave-out-a-mistake-in-a-page).
  If an agent knows how, it can hide a mistake instead of correcting it.
* The message also reports when a setting is wrong, or when the page cannot be read or written.
  In Cursor, you find that error in the output of the hooks.

[The command](command.md#markmot-hook) lists the pages that the hook leaves alone.

The hook does not run when an agent writes a page with a shell command. [pre-commit] formats that
page when you commit.


## opencode

Add this to `opencode.json`:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "formatter": {
    "markmot": {
      "command": ["markmot", "fmt", "$FILE"],
      "extensions": [".md", ".markdown"]
    }
  }
}
```

The page is formatted, but the agent does not read its mistakes. opencode also formats the templates
of GitHub and GitLab, where every line break shows in an issue.

This turns on the formatters that come with opencode as well. If your project uses Prettier, give it
a list of extensions without `.md`, because opencode stops at the first formatter that works:

```json
"prettier": { "extensions": [".js", ".ts", ".css"] }
```


## Another agent

If your agent can run a command when it finishes, give it this command:

```sh
markmot fmt docs README.md && markmot check docs README.md
```

Pages that are already formatted do not change. `markmot check` prints the mistakes that are left.

Otherwise, tell it in the file of instructions it reads, such as `AGENTS.md` or `CLAUDE.md`:

```markdown
Format every Markdown page you change with `markmot fmt <page>`, and keep the result as it is.
Then run `markmot check <page>`, and correct the mistakes of the text you have written.
```

An agent can forget an instruction. A hook runs after every edit.


## pre-commit

[pre-commit](https://pre-commit.com/) runs tools on the files of each commit. Add this to
`.pre-commit-config.yaml`, then run `pre-commit install`:

```yaml
repos:
  - repo: local
    hooks:
      - id: markmot
        name: markmot
        entry: markmot fmt --
        language: system
        files: \.(md|markdown)$
        exclude: ^\.(github|gitlab)/
      - id: markmot-check
        name: markmot check
        entry: markmot check --
        language: system
        files: \.(md|markdown)$
        exclude: ^\.(github|gitlab)/
```

When a page changes or has a mistake, pre-commit stops the commit. Correct the mistakes, add the
page again, then commit.


## GitHub Actions

Save this as `.github/workflows/markdown.yml`:

```yaml
name: Markdown

on: [push, pull_request]

permissions:
  contents: read

jobs:
  markmot:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: cargo install --locked --git https://github.com/davidfischer-ch/markmot markmot
      - run: markmot fmt --diff docs README.md
      - run: markmot check docs README.md
```

`--diff` shows what would change. The job fails if a page would change, cannot be formatted or has a
mistake.


## GitLab CI

Add this job to `.gitlab-ci.yml`:

```yaml
markmot:
  image: rust:1.97
  script:
    - cargo install --locked --git https://github.com/davidfischer-ch/markmot markmot
    - markmot fmt --diff docs README.md
    - markmot check docs README.md
```

[another]: #another-agent
[Claude Code]: #claude-code
[Codex]: #codex
[Cursor]: #cursor
[Gemini CLI]: #gemini-cli
[GitHub Actions]: #github-actions
[GitLab CI]: #gitlab-ci
[opencode]: #opencode
[pre-commit]: #pre-commit
[What the agent reads]: #what-the-agent-reads
