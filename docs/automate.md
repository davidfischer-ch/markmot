# Run markmot automatically

Copy an example into your repository. For an AI agent or pre-commit,
[install markmot](../README.md#install) first. The GitHub and GitLab checks install it themselves.

| To format                         | Use                                            |
|-----------------------------------|------------------------------------------------|
| what an AI agent has just written | [Claude Code or Cursor], [opencode], [another] |
| what you are about to commit      | [pre-commit]                                   |

To refuse a page that is not formatted, add a check in [GitHub Actions] or [GitLab CI].

Your [settings](../README.md#settings) stay in `markmot.toml` or `pyproject.toml`.
All the tools below use them. In the commands, replace `docs README.md` with your own folders and
files.


## Claude Code and Cursor

Both can run a script after each edit. The script below formats the page, if it is one of your
repository. It needs [jq](https://jqlang.org/), and works on Linux and macOS.

1. Save it as `scripts/markmot-hook.sh`, then run `chmod +x scripts/markmot-hook.sh`:

    ```sh
    #!/bin/sh
    # Format the page an agent has just edited. The agent sends its path as JSON.
    # Follow the links first: a page outside the repository is left alone.
    file=$(realpath "$(jq -r '.tool_input.file_path // .file_path')") || exit 0
    root=$(cd "$(dirname "$0")/.." && pwd -P)
    case "$file" in
      "$root"/.github/* | "$root"/.gitlab/*) ;;
      "$root"/*.md | "$root"/*.markdown) markmot fmt "$file" ;;
    esac
    ```

2. For Claude Code, add this to `.claude/settings.json`:

    ```json
    {
      "hooks": {
        "PostToolUse": [
          {
            "matcher": "Edit|Write",
            "hooks": [
              {
                "type": "command",
                "command": "${CLAUDE_PROJECT_DIR}/scripts/markmot-hook.sh",
                "args": []
              }
            ]
          }
        ]
      }
    }
    ```

3. For Cursor, add this to `.cursor/hooks.json`:

    ```json
    {
      "version": 1,
      "hooks": {
        "afterFileEdit": [{ "command": "scripts/markmot-hook.sh" }]
      }
    }
    ```

If markmot cannot read a page or a setting, Claude Code shows the error to Claude.
Claude does not see the warning about a page or a block left as written.

The templates of GitHub and GitLab are left alone, because every line break shows in an issue.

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

opencode also formats the templates of GitHub and GitLab.

This turns on the formatters that come with opencode as well. If your project uses Prettier, give it
a list of extensions without `.md`, because opencode stops at the first formatter that works:

```json
"prettier": { "extensions": [".js", ".ts", ".css"] }
```


## Another agent

If your agent can run a command when it finishes, give it this command:

```sh
markmot fmt docs README.md
```

Pages that are already formatted do not change.

Otherwise, tell it in the file of instructions it reads, such as `AGENTS.md` or `CLAUDE.md`:

```markdown
Format every Markdown page you change with `markmot fmt <page>`, and keep the result as it is.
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
```

When a page changes, pre-commit stops the commit. Add the page again, then commit.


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
```

`--diff` shows what would change. The check fails if a page would change or cannot be formatted.


## GitLab CI

Add this job to `.gitlab-ci.yml`:

```yaml
markmot:
  image: rust:1.97
  script:
    - cargo install --locked --git https://github.com/davidfischer-ch/markmot markmot
    - markmot fmt --diff docs README.md
```

[another]: #another-agent
[Claude Code or Cursor]: #claude-code-and-cursor
[GitHub Actions]: #github-actions
[GitLab CI]: #gitlab-ci
[opencode]: #opencode
[pre-commit]: #pre-commit
