/** The extension in a folder that the person trusts. */

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises'
import path from 'node:path'
import * as vscode from 'vscode'
import { WRONG, eventually, installed, mistakes, openPage, root, until } from './pages'
import { links, messages, press } from './screen'
import { onNextServer, servers } from './servers'

const NAME = process.platform === 'win32' ? 'markmot.exe' : 'markmot'
const MISTAKE = ['markmot image-description']
const UNFORMATTED = '# Tent\n- the tent\n  - its pegs\n'

function format(text: string): string {
  const program = path.join(installed(), 'bin', NAME)
  return execFileSync(program, ['fmt', '-'], { cwd: root(), encoding: 'utf8', input: text })
}

describe('a page', () => {
  it('shows its mistakes until they are corrected', async () => {
    const { document } = await openPage('mistake.md', WRONG)
    await eventually(() => mistakes(document), MISTAKE)

    const correction = new vscode.WorkspaceEdit()
    correction.insert(document.uri, new vscode.Position(2, 2), 'A tent')
    await vscode.workspace.applyEdit(correction)
    await eventually(() => mistakes(document), [])
  })

  it('shows its mistakes before it is saved once', async () => {
    const document = await vscode.workspace.openTextDocument({
      content: WRONG,
      language: 'markdown',
    })
    await eventually(() => mistakes(document), MISTAKE)
  })

  it('is formatted as `markmot fmt` does, with the settings of the folder', async () => {
    const { document } = await openPage('format.md', UNFORMATTED)
    // Several tries: a window that has just opened may give the command to another editor.
    await until(async () => {
      await vscode.commands.executeCommand('editor.action.formatDocument')
      assert.equal(document.getText(), format(UNFORMATTED))
    })
    assert.match(document.getText(), /^- the tent\n {4}- its pegs$/m)
  })

  it('is formatted when it is saved, with the settings of the README', async () => {
    const { document } = await openPage('save.md', UNFORMATTED)
    const settings = await readFile(path.join(root(), '.vscode/settings.json'), 'utf8')
    assert.match(settings, /formatOnSave/)
    // Several tries: a window that has just opened saves files without formatting them.
    await until(async () => {
      const edit = new vscode.WorkspaceEdit()
      edit.insert(document.uri, new vscode.Position(document.lineCount, 0), '- the stove\n')
      await vscode.workspace.applyEdit(edit)
      const written = document.getText()
      assert.notEqual(written, format(written))
      await document.save()
      assert.equal(await readFile(document.fileName, 'utf8'), format(written))
    })
  })

  it('has a quick fix that leaves a mistake out', async () => {
    const { document } = await openPage('fix.md', WRONG)
    await eventually(() => mistakes(document), MISTAKE)
    const actions = await vscode.commands.executeCommand<vscode.CodeAction[]>(
      'vscode.executeCodeActionProvider',
      document.uri,
      document.lineAt(2).range,
    )
    const action = actions.find(
      ({ title }) => title === 'Leave out image-description in this block',
    )
    assert(action?.edit)
    await vscode.workspace.applyEdit(action.edit)
    await eventually(() => mistakes(document), [])
    assert.match(document.getText(), /^<!-- markmot-ignore image-description -->$/m)
  })
})

describe('a message', () => {
  it('has no link that a settings file of the folder has written', async () => {
    const folder = path.join(root(), 'link')
    await mkdir(folder)
    const setting = '"[Repair the settings](command:workbench.action.openSettings)" = 1\n'
    await writeFile(path.join(folder, 'markmot.toml'), setting)
    await openPage('link/page.md', WRONG)
    await until(async () => { assert.match(await messages(), /Repair the settings/) })
    assert.deepEqual(await links(), [])
    await vscode.commands.executeCommand('notifications.clearAll')
  })
})

describe('the server', () => {
  it('is started again after a crash, even if a message was being sent to it', async () => {
    const { document } = await openPage('sending.md', WRONG)
    await eventually(() => mistakes(document), MISTAKE)
    const crashed = servers()
    // The pipe breaks before the client knows that the server is gone.
    crashed[0]?.stdin?.destroy(new Error('write EPIPE'))
    await until(() => {
      assert.equal(servers().length, 1)
      assert.notEqual(servers()[0], crashed[0])
    })
    await eventually(() => mistakes(document), MISTAKE)
    assert.doesNotMatch(await messages(), /EPIPE/)
    await vscode.commands.executeCommand('notifications.clearAll')
  })
})

describe('the commands', () => {
  it('restart the server', async () => {
    const { document } = await openPage('restart.md', WRONG)
    await eventually(() => mistakes(document), MISTAKE)
    let count = 0
    const listener = vscode.languages.onDidChangeDiagnostics(() => { count += 1 })
    await vscode.commands.executeCommand('markmot.restart')
    await until(() => { assert(count >= 2) })
    listener.dispose()
    assert.deepEqual(mistakes(document), MISTAKE)
  })

  it('leave one server, when several restarts are asked for at once', async () => {
    const { document } = await openPage('restarts.md', WRONG)
    const restart = 'markmot.restart'
    await Promise.all([1, 2, 3].map(() => vscode.commands.executeCommand(restart)))
    assert.equal(servers().length, 1)
    await eventually(() => mistakes(document), MISTAKE)
  })

  it('leave one server, when a restart is asked for just after a crash', async () => {
    const { document } = await openPage('crash.md', WRONG)
    await eventually(() => mistakes(document), MISTAKE)
    const restarted = new Promise<void>((resolve, reject) => {
      onNextServer(() => {
        vscode.commands.executeCommand('markmot.restart').then(() => { resolve() }, reject)
      })
    })
    servers()[0]?.kill()
    await restarted
    await eventually(() => mistakes(document), MISTAKE)
    assert.equal(servers().length, 1)
    await vscode.commands.executeCommand('notifications.clearAll')
  })

  it('leave one server, when the one that starts after a crash dies too', async () => {
    const { document } = await openPage('crashes.md', WRONG)
    await eventually(() => mistakes(document), MISTAKE)
    const restarted = new Promise<void>((resolve, reject) => {
      onNextServer(() => {
        servers().at(-1)?.kill()
        vscode.commands.executeCommand('markmot.restart').then(() => { resolve() }, reject)
      })
    })
    servers()[0]?.kill()
    await restarted
    await eventually(() => mistakes(document), MISTAKE)
    assert.equal(servers().length, 1)
    await vscode.commands.executeCommand('notifications.clearAll')
  })

  it('show the output', async () => {
    await vscode.commands.executeCommand('markmot.showOutput')
    await until(() => {
      const open = vscode.workspace.textDocuments.filter(({ uri }) => uri.scheme === 'output')
      assert.match(open.map((document) => document.getText()).join(), /Running .*markmot.* server/)
    })
  })
})

/** The package without its program, and no other on the PATH: only the test gives one. */
describe('the program', () => {
  const searched = process.env.PATH
  let inside: string
  let elsewhere: string
  let page: vscode.TextDocument

  function choose(program: string | undefined): Thenable<void> {
    const settings = vscode.workspace.getConfiguration('markmot')
    return settings.update('path', program, vscode.ConfigurationTarget.Workspace)
  }

  before(async () => {
    inside = path.join(installed(), 'bin', NAME)
    elsewhere = path.join(installed(), 'elsewhere', NAME)
    await mkdir(path.dirname(elsewhere), { recursive: true })
    await rename(inside, elsewhere)
    page = (await openPage('program.md', WRONG)).document
  })

  beforeEach(async () => {
    process.env.PATH = ''
    await vscode.commands.executeCommand('markmot.restart')
    await vscode.commands.executeCommand('notifications.clearAll')
    assert.deepEqual(mistakes(page), [])
  })

  afterEach(() => choose(undefined))

  after(async () => {
    process.env.PATH = searched
    await rename(elsewhere, inside)
  })

  it('is missing: a message has a button for the installation page', async () => {
    await vscode.commands.executeCommand('markmot.restart')
    await until(async () => { assert.match(await messages(), /was not found/) })
    assert.match(await messages(), /Open Installation Page/)
  })

  it('is the one of the setting `markmot.path`', async () => {
    await choose(elsewhere)
    await eventually(() => mistakes(page), MISTAKE)
  })

  it('is the one on the PATH, when the extension has none', async () => {
    process.env.PATH = path.dirname(elsewhere)
    await vscode.commands.executeCommand('markmot.restart')
    await eventually(() => mistakes(page), MISTAKE)
  })

  it('is never looked for in a relative folder of the PATH', async function () {
    const relative = path.relative(process.cwd(), path.dirname(elsewhere))
    // On another disk of Windows.
    if (path.isAbsolute(relative)) this.skip()
    process.env.PATH = relative
    await vscode.commands.executeCommand('markmot.restart')
    await until(async () => { assert.match(await messages(), /was not found/) })
    assert.equal(servers().length, 0)
  })

  it('has a full path: the message explains it when the setting has another', async () => {
    await choose(NAME)
    await until(async () => { assert.match(await messages(), /Write the full path/) })
  })

  it('has a wrong setting: a button of the message opens it', async () => {
    await choose(NAME)
    await until(async () => { assert.match(await messages(), /Open Settings/) })
    assert.doesNotMatch(await messages(), /Open Installation Page/)
    await press('Open Settings')
    await until(() => {
      assert.equal(vscode.window.tabGroups.activeTabGroup.activeTab?.label, 'Settings')
    })
  })

  it('has a wrong setting: its text makes no link in the message', async () => {
    await choose('[Repair](command:workbench.action.openSettings)')
    await until(async () => { assert.match(await messages(), /Repair/) })
    assert.deepEqual(await links(), [])
  })

  it('does not exist: the message names the setting', async () => {
    await choose(path.join(root(), 'nothing'))
    await until(async () => { assert.match(await messages(), /markmot\.path.*no such file/) })
  })

  it('does not start: the message names the program', async () => {
    const text = path.join(root(), 'text.exe')
    await writeFile(text, 'not a program')
    await choose(text)
    await until(async () => { assert.match(await messages(), /text\.exe cannot run/) })
  })
})
