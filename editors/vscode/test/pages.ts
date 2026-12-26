/** The pages the tests write and open in the folder of the window. */

import assert from 'node:assert/strict'
import { writeFile } from 'node:fs/promises'
import path from 'node:path'
import * as vscode from 'vscode'

/** A page with an image that has no description, on its third line. */
export const WRONG = '# Tent\n\n![](//example.org/tent.png)\n'

export function root(): string {
  const folder = vscode.workspace.workspaceFolders?.[0]
  assert(folder)
  return folder.uri.fsPath
}

/** Return the folder of the extension that the package has installed. */
export function installed(): string {
  const extension = vscode.extensions.getExtension('davidfischer-ch.markmot')
  assert(extension)
  return extension.extensionPath
}

export async function openPage(name: string, text: string): Promise<vscode.TextEditor> {
  const file = path.join(root(), name)
  await writeFile(file, text)
  return vscode.window.showTextDocument(vscode.Uri.file(file))
}

export function mistakes(page: vscode.TextDocument): string[] {
  return vscode.languages.getDiagnostics(page.uri).map(({ source, code }) => {
    const name = typeof code === 'object' ? code.value : code
    return `${source ?? ''} ${String(name)}`
  })
}

/** Wait until `read` returns `expected`. */
export async function eventually<T>(read: () => T | Promise<T>, expected: T): Promise<void> {
  await until(async () => { assert.deepEqual(await read(), expected) })
}

/** Wait until `check` throws no error. The error of the last try is the one of the test. */
export async function until(check: () => void | Promise<void>): Promise<void> {
  const end = Date.now() + 20_000
  for (;;) {
    try {
      await check()
      return
    } catch (error) {
      if (Date.now() > end) throw error
      await new Promise((resolve) => setTimeout(resolve, 100))
    }
  }
}
