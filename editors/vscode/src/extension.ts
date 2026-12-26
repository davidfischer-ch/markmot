/** The extension runs `markmot server` for the Markdown pages open in VS Code. */

import { execFile } from 'node:child_process'
import { stat } from 'node:fs/promises'
import path from 'node:path'
import { promisify } from 'node:util'
import * as vscode from 'vscode'
import { ErrorAction, LanguageClient, State } from 'vscode-languageclient/node'

const INSTALLATION_PAGE = 'https://github.com/davidfischer-ch/markmot#install'
/** How long the program may take to print its help, in milliseconds. */
const PATIENCE = 30_000

let client: LanguageClient | undefined
/** The end of the last start or stop asked for. It never rejects. */
let last: Promise<void> = Promise.resolve()

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  const output = vscode.window.createOutputChannel('markmot', { log: true })

  // One at a time: a client that is still starting cannot be stopped.
  function restart(): Promise<void> {
    last = last.then(() => stop(output)).then(() => start(context.extensionPath, output))
    return last
  }

  context.subscriptions.push(
    output,
    vscode.commands.registerCommand('markmot.restart', restart),
    vscode.commands.registerCommand('markmot.showOutput', () => { output.show() }),
    // Fires too once the person trusts the workspace, if the workspace has the setting.
    vscode.workspace.onDidChangeConfiguration(async (change) => {
      if (change.affectsConfiguration('markmot.path')) await restart()
    }),
  )
  await restart()
}

export async function deactivate(): Promise<void> {
  await last
  await stop()
}

async function start(extensionPath: string, output: vscode.LogOutputChannel): Promise<void> {
  try {
    const program = await findProgram(extensionPath)
    await checkProgram(program)
    output.info(`Running ${program} server`)
    client = createClient(program, output)
    await client.start()
  } catch (error) {
    output.error(error instanceof Error ? error : String(error))
    void showFailure(error instanceof Error ? error.message : String(error), output)
  }
}

function createClient(program: string, output: vscode.LogOutputChannel): LanguageClient {
  const created: LanguageClient = new LanguageClient(
    'markmot',
    'markmot',
    { command: program, args: ['server'] },
    {
      documentSelector: [
        { language: 'markdown', scheme: 'file' },
        { language: 'markdown', scheme: 'untitled' },
      ],
      errorHandler: {
        // A write fails when the server has just crashed. The default answer is to stop for good,
        // before `closed` can start the server again.
        error: () => ({ action: ErrorAction.Continue, handled: true }),
        closed: () => standard.closed(),
      },
      outputChannel: output,
    },
  )
  const standard = created.createDefaultErrorHandler()
  return created
}

async function stop(output?: vscode.LogOutputChannel): Promise<void> {
  const stopped = client
  client = undefined
  if (stopped === undefined) return
  // After a crash, the client starts the server again by itself. It cannot be disposed meanwhile.
  while (stopped.state === State.Starting) await stopped.start().catch(() => undefined)
  try {
    await stopped.dispose()
  } catch (error) {
    // The server is gone already.
    output?.warn(String(error))
  }
}

/**
 * Return the full path of the program to run: the one of the setting, else the one of the package,
 * else the one on the PATH. Throw an error to show when there is none.
 */
async function findProgram(extensionPath: string): Promise<string> {
  const chosen = chosenProgram()
  if (chosen !== '') {
    // A name or a relative path could lead to a program of the workspace.
    if (!path.isAbsolute(chosen)) {
      throw new Error(
        `The setting markmot.path is "${chosen}". Write the full path of the program.`,
      )
    }
    if (!(await isFile(chosen))) {
      throw new Error(`The setting markmot.path is "${chosen}", but there is no such file.`)
    }
    return chosen
  }
  const name = process.platform === 'win32' ? 'markmot.exe' : 'markmot'
  const folders = (process.env.PATH ?? '').split(path.delimiter)
  for (const folder of [path.join(extensionPath, 'bin'), ...folders]) {
    const program = path.join(folder, name)
    if (path.isAbsolute(program) && (await isFile(program))) return program
  }
  throw new Error(
    'The program markmot was not found. '
    + 'Install it, then run the command "markmot: Restart Server".',
  )
}

/** Return the setting `markmot.path`, empty when it is not set. */
function chosenProgram(): string {
  return vscode.workspace.getConfiguration('markmot').get('path', '').trim()
}

async function isFile(file: string): Promise<boolean> {
  try {
    return (await stat(file)).isFile()
  } catch {
    return false
  }
}

/** Throw an error to show when `program` does not start, or has no command `server`. */
async function checkProgram(program: string): Promise<void> {
  const message = `The program ${program} cannot run as the markmot server.`
  let help: string
  try {
    const run = promisify(execFile)
    help = (await run(program, ['server', '--help'], { timeout: PATIENCE })).stdout
  } catch (cause) {
    throw new Error(message, { cause })
  }
  if (!help.includes('markmot server')) throw new Error(message)
}

async function showFailure(message: string, output: vscode.LogOutputChannel): Promise<void> {
  const install = 'Open Installation Page'
  const settings = 'Open Settings'
  const details = 'Show Output'
  // VS Code makes a link of `[text](command:name)`, and the message holds the text of a setting.
  const text = message.replaceAll('](', '] (')
  const remedy = chosenProgram() === '' ? install : settings
  const choice = await vscode.window.showErrorMessage(text, remedy, details)
  if (choice === install) await vscode.env.openExternal(vscode.Uri.parse(INSTALLATION_PAGE))
  if (choice === settings) {
    await vscode.commands.executeCommand('workbench.action.openSettings', 'markmot.path')
  }
  if (choice === details) output.show()
}
