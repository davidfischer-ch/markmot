/** What the window of VS Code shows, read with the protocol of its developer tools. */

import { once } from 'node:events'
import { readFile } from 'node:fs/promises'
import path from 'node:path'
import * as vscode from 'vscode'
import WebSocket from 'ws'

interface Target {
  type: string
  webSocketDebuggerUrl: string
}

interface Answer {
  result: { result: { value: string } }
}

/**
 * Return the text of the messages that wait for the person, with the names of their buttons.
 *
 * It opens their list: VS Code only shows the first three of those that come in a second.
 */
export async function messages(): Promise<string> {
  await vscode.commands.executeCommand('notifications.showList')
  return evaluate(`document.querySelector('.notifications-center')?.innerText ?? ''`)
}

/** Return the addresses of the links in the texts of these messages. */
export async function links(): Promise<string[]> {
  const found = `document.querySelectorAll('.notification-list-item-message a')`
  return JSON.parse(await evaluate(`JSON.stringify([...${found}].map(String))`)) as string[]
}

/** Press the button `name` of one of these messages. */
export async function press(name: string): Promise<void> {
  const buttons = `[...document.querySelectorAll('.notifications-center .monaco-button')]`
  const pressed = `${buttons}.find((button) => button.innerText === '${name}')?.click() ?? ''`
  await evaluate(pressed)
}

async function evaluate(expression: string): Promise<string> {
  // Electron writes there the port of `--remote-debugging-port=0`.
  const file = path.join(process.env.MARKMOT_USER_DATA ?? '', 'DevToolsActivePort')
  const port = parseInt(await readFile(file, 'utf8'), 10)
  const targets = (await (await fetch(`http://127.0.0.1:${String(port)}/json`)).json()) as Target[]
  const page = targets.find((target) => target.type === 'page')
  if (page === undefined) throw new Error('VS Code has no window')
  const socket = new WebSocket(page.webSocketDebuggerUrl)
  try {
    await once(socket, 'open')
    socket.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression } }))
    const [data] = (await once(socket, 'message')) as [Buffer]
    return (JSON.parse(data.toString()) as Answer).result.result.value
  } finally {
    socket.close()
  }
}
