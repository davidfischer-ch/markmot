# markmot for VS Code

[markmot](https://github.com/davidfischer-ch/markmot) formats Markdown pages without changing how
they render on GitHub and GitLab. It also writes lists the way MkDocs needs them, and finds
mistakes, such as a code block that is never closed.

![A page with a mistake underlined, and the message that explains how to correct it](https://raw.githubusercontent.com/davidfischer-ch/markmot/main/editors/vscode/images/mistake.png)


## What you get

* **The mistakes of the page, as you type.** Each message explains how to correct the mistake.
* **The formatting of the page**, with the command "Format Document".
* **A quick fix**, when you want to keep the text as it is. "Leave out image-description in this
  block" adds a comment above the block. The mistake is then no longer shown.

![The menu of the quick fix, on an image without a description](https://raw.githubusercontent.com/davidfischer-ch/markmot/main/editors/vscode/images/quick-fix.png)

There is nothing else to install: markmot is in the extension.


## Format when you save

Add these lines to your `settings.json`:

```json
{
  "[markdown]": {
    "editor.defaultFormatter": "davidfischer-ch.markmot",
    "editor.formatOnSave": true
  }
}
```


## Choose the style

The style is not in the settings of VS Code. Write it in a file `markmot.toml`, at the root of your
repository. VS Code and `markmot fmt` then write the same pages.

```toml
line-width = 100                # false keeps the line breaks you typed
bullet = "*"                    # or "-"
blank-lines-before-heading = 2  # or 1; for headings of level 1 and 2
```

You can also
[turn a check on or off](https://github.com/davidfischer-ch/markmot/blob/main/docs/check.md#turn-a-check-on-or-off)
in this file.


## Settings and commands

| Setting                | Use                                                                |
|------------------------|--------------------------------------------------------------------|
| `markmot.path`         | The full path of another program `markmot` to run                  |
| `markmot.trace.server` | What the output shows of each message, when its log level is Trace |

| Command                   | Use                                                                |
|---------------------------|--------------------------------------------------------------------|
| "markmot: Restart Server" | Restart the server                                                 |
| "markmot: Show Output"    | Read why a page is not formatted, or why the server does not start |


## Folders you do not trust

In [Restricted Mode](https://code.visualstudio.com/docs/editing/workspaces/workspace-trust), the
extension works, with one limit. If the folder has a setting `markmot.path`, it is not used: this
setting could run a program that is in the folder. Your own setting is used.


## Where it works

| System                       | Processors                                              |
|------------------------------|---------------------------------------------------------|
| Linux, Alpine Linux included | x64 and ARM64                                           |
| macOS                        | Intel and Apple silicon                                 |
| Windows                      | x64, and ARM64, which runs the x64 program by emulation |

The extension also works in a remote folder: SSH, containers, WSL. It does not work in a browser
alone, such as on vscode.dev.


## Licence

MIT or Apache 2.0, as you choose.
