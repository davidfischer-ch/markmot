/** The extension in a folder that the person does not trust. */

import assert from 'node:assert/strict'
import { copyFile, readFile } from 'node:fs/promises'
import path from 'node:path'
import * as vscode from 'vscode'
import { WRONG, eventually, installed, mistakes, openPage, root } from './pages'
import { servers } from './servers'

describe('a folder that is not trusted', () => {
  it('does not choose the program that runs', async () => {
    assert.equal(vscode.workspace.isTrusted, false)
    const settings = await readFile(path.join(root(), '.vscode/settings.json'), 'utf8')
    assert.match(settings, /"markmot\.path":".*nothing"/)
    const { document } = await openPage('mistake.md', WRONG)
    await eventually(() => mistakes(document), ['markmot image-description'])
  })

  it('leaves the choice of the program to the settings of the person', async () => {
    const name = process.platform === 'win32' ? 'markmot.exe' : 'markmot'
    const copy = path.join(process.env.MARKMOT_USER_DATA ?? '', name)
    await copyFile(path.join(installed(), 'bin', name), copy)
    const settings = vscode.workspace.getConfiguration('markmot')
    await settings.update('path', copy, vscode.ConfigurationTarget.Global)
    await eventually(() => servers().map(({ spawnfile }) => spawnfile), [copy])
  })
})
