# Use markmot in your editor

The command `markmot server` is a language server. Your editor runs it, and you get:

* **the mistakes of the page, as you type.** They are those of [`markmot check`](check.md), with the
  way to correct each one. Links to a missing file, or to a missing heading of another page, are
  among them;
* **the formatting of the page**, on request or when you save. The result is the same as with
  `markmot fmt`;
* **a quick fix**, such as "Leave out image-description in this block". It writes the
  [comment](check.md#leave-out-a-mistake-in-a-page) that leaves out all the mistakes of this kind in
  the block. When no place for the comment is safe, there is no quick fix.

| Editor         | What works today                                    |
|----------------|-----------------------------------------------------|
| [Neovim]       | Everything                                          |
| [Helix]        | Everything                                          |
| [Sublime Text] | Everything                                          |
| [Zed]          | Formatting alone, until there is an extension       |
| [VS Code]      | Everything, with the extension                      |
| [Another]      | Everything, if the editor supports language servers |

The extension for VS Code already contains markmot. For the other editors,
[install markmot](https://davidfischer-ch.github.io/markmot/#install) first. The editor must find
the command `markmot`. If it does not, write the full path of the command in the settings below.


## Neovim

You need Neovim 0.11 or later. Add this to your `init.lua`:

```lua
vim.lsp.config['markmot'] = {
  cmd = { 'markmot', 'server' },
  filetypes = { 'markdown' },
  root_markers = { '.git', 'markmot.toml' },
}
vim.lsp.enable('markmot')
```

* `:lua vim.lsp.buf.format({ name = 'markmot' })` formats the page.
* `gra` shows the quick fix for the mistake under the cursor.
* `:checkhealth vim.lsp` shows whether the server runs.

To format each page when you save it, add this too:

```lua
vim.api.nvim_create_autocmd('BufWritePre', {
  pattern = { '*.md', '*.markdown' },
  callback = function()
    vim.lsp.buf.format({ name = 'markmot' })
  end,
})
```


## Helix

Add this to `~/.config/helix/languages.toml`. On Windows, the file is
`%AppData%\helix\languages.toml`.

```toml
[language-server.markmot]
command = "markmot"
args = ["server"]

[[language]]
name = "markdown"
language-servers = ["markmot"]
auto-format = true
```

* `auto-format` formats each page when you save it. Leave this line out if you do not want that.
* `:format` formats the page.
* `Space`, then `a`, shows the quick fix for the mistake under the cursor.
* `hx --health markdown` shows whether Helix finds the server.

This list of servers replaces the one of Helix. If you use another server for Markdown, add its name
after `"markmot"`, for example `["markmot", "marksman"]`. Helix formats with the first server of the
list that can do it.


## Sublime Text

1. Install the package [LSP](https://lsp.sublimetext.io/).
2. In the menu, open Preferences > Package Settings > LSP > Server Configurations.
3. Add this:

    ```json
    {
      "markmot": {
        "enabled": true,
        "command": ["markmot", "server"],
        "selector": "text.html.markdown"
      }
    }
    ```

* "LSP: Format File", in the command palette, formats the page.
* The quick fix is on the right of the line that has the mistake.

To format each page when you save it, open your `.sublime-project` file and add this:

```json
{
  "folders": [{ "path": "." }],
  "settings": { "lsp_format_on_save": true }
}
```

This setting is for every language of the project, not only for Markdown. The page is formatted when
you save it with `Ctrl+S` (`Cmd+S` on macOS), and not with the menu File > Save.


## Zed

In Zed, only an extension can add a language server, and there is none for markmot yet.
Zed can already format your pages with the command. Add this to your `settings.json`:

```json
{
  "languages": {
    "Markdown": {
      "formatter": { "external": { "command": "markmot", "arguments": ["fmt", "-"] } },
      "format_on_save": "on"
    }
  }
}
```

The page is formatted with the settings of the folder open in Zed. The `markmot.toml` of a folder
inside it is not used.


## VS Code

You need VS Code 1.91 or later. You do not have to install markmot: it is in the extension.

The extension is not on the Marketplace yet.
[Contributing](https://github.com/davidfischer-ch/markmot/blob/main/CONTRIBUTING.md#the-vs-code-extension)
explains how to build it. Then run this in `editors/vscode`, with the name of the file you built:

```sh
code --install-extension markmot-linux-x64.vsix
```

To format each page when you save it, add this to your `settings.json`:

```json
{
  "[markdown]": {
    "editor.defaultFormatter": "davidfischer-ch.markmot",
    "editor.formatOnSave": true
  }
}
```

* "Format Document", in the command palette, formats the page.
* `Ctrl+.` (`Cmd+.` on macOS) shows the quick fix for the mistake under the cursor.
* "markmot: Restart Server" and "markmot: Show Output" are in the command palette.

To run another markmot than the one of the extension, write its full path in the setting
`markmot.path`. If you do not trust a folder, its own `markmot.path` is not used: it could run a
program that is in the folder.


## Another editor

Run `markmot server` for the files of the language `markdown`. Some editors add `--stdio` to the
command: it works too. The server reads messages on its standard input, and answers on its standard
output, as the [Language Server Protocol] 3.17 describes.


## The settings

The server uses the same files as the command: `markmot.toml`, `pyproject.toml` and `mkdocs.yml`.
[The command](command.md#where-settings-come-from) explains where markmot looks for them.
In an editor:

* The folder open in the editor stands for the current folder. If several are open, it is the one
  that holds the page.
* A page that you have never saved has the settings of the first folder open.
* The size of a tab in the editor is not used.

You do not have to restart the server when you change one of these files. Some editors do not report
the change to the server. The mistakes are then up to date after you save a page.

If a file is wrong, a message on the screen shows the error once. Until you correct the file, the
pages that use it are not formatted and show no mistake.


## Links to other files

markmot reads the other files from the disk: save a page to update the links that lead to it.
If you create a missing file outside the editor, save any page: the mistake then goes away.

A page that you have never saved has no folder yet: its links to files are not checked.
The [menu of a site](check.md#the-menu-of-a-site) is not checked in an editor.


## When a page is not formatted

The server changes nothing in some pages:

* a page that `markmot fmt` leaves as written;
* a page with the marks of a merge conflict. Choose the version to keep first. `markmot fmt` also
  formats the other parts of such a page;
* a page of more than 16 MiB.

The reason is in the log of the server, not on the screen:

| Editor       | The log                                                      |
|--------------|--------------------------------------------------------------|
| Neovim       | The file that `:lua print(vim.lsp.log.get_filename())` names |
| Helix        | `:log-open`, once Helix is started with `hx -v`              |
| Sublime Text | "LSP: Toggle Log Panel", in the command palette              |
| VS Code      | "markmot: Show Output", in the command palette               |

[Another]: #another-editor
[Helix]: #helix
[Language Server Protocol]: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/
[Neovim]: #neovim
[Sublime Text]: #sublime-text
[VS Code]: #vs-code
[Zed]: #zed
