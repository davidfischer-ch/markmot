/**
 * Install the package of this platform in a new VS Code, and test it there.
 *
 *   npm test                                 # markmot-<platform>.vsix, in the last VS Code
 *   VSCODE_VERSION=1.91.0 npm test
 */

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { runTests, runVSCodeCommand } from '@vscode/test-electron'
import { build } from 'esbuild'

const ROOT = path.resolve(import.meta.dirname, '..')
const PACKAGE = path.join(ROOT, `markmot-${process.platform}-${process.arch}.vsix`)
const version = process.env.VSCODE_VERSION ?? 'stable'

const work = mkdtempSync(path.join(tmpdir(), 'markmot-'))
try {
  await build({
    absWorkingDir: ROOT,
    entryPoints: ['index', 'restricted', 'trusted'].map((name) => `test/${name}.ts`),
    outdir: 'dist/test',
    bundle: true,
    external: ['mocha', 'vscode'],
    format: 'cjs',
    platform: 'node',
    target: 'node20',
  })
  const extensions = path.join(work, 'extensions')
  await runVSCodeCommand(
    ['--install-extension', PACKAGE, '--extensions-dir', extensions, '--user-data-dir', work],
    { version },
  )
  await runSuite('trusted', readmeSettings())
  await runSuite('restricted', { 'markmot.path': path.join(work, 'nothing') })
} finally {
  removeWork()
}

/** On Windows, a process of VS Code can hold a file after its window. Its folder may stay. */
function removeWork(): void {
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 5 })
  } catch (error) {
    console.warn(`The folder ${work} is still there: ${String(error)}`)
  }
}

/** Run the tests `suite` in a window open on a folder that has the settings `settings`. */
async function runSuite(suite: string, settings: object): Promise<void> {
  const folder = path.join(work, suite)
  const user = path.join(work, `${suite}-user`)
  // Tests belong to an extension: this one holds nothing else.
  const host = path.join(work, 'host')
  writeJson(path.join(folder, '.vscode/settings.json'), settings)
  writeFileSync(path.join(folder, 'markmot.toml'), 'bullet = "-"\n')
  writeJson(path.join(user, 'User/settings.json'), {
    'security.workspace.trust.startupPrompt': 'never',
    'telemetry.telemetryLevel': 'off',
  })
  writeJson(path.join(host, 'package.json'), {
    name: 'tests',
    publisher: 'markmot',
    version: '0.0.0',
    engines: { vscode: '*' },
    capabilities: { untrustedWorkspaces: { supported: true } },
  })
  await runTests({
    version,
    enableWorkspaceTrust: suite === 'restricted',
    extensionDevelopmentPath: host,
    extensionTestsPath: path.join(ROOT, 'dist/test/index.js'),
    extensionTestsEnv: { MARKMOT_SUITE: suite, MARKMOT_USER_DATA: user },
    launchArgs: [
      folder,
      '--extensions-dir', path.join(work, 'extensions'),
      '--user-data-dir', user,
      '--remote-debugging-port=0',
    ],
  })
}

/** Return the settings that the README gives to copy. */
function readmeSettings(): object {
  const readme = readFileSync(path.join(ROOT, 'README.md'), 'utf8')
  const block = /```json\r?\n(.*?)```/s.exec(readme)?.[1]
  if (block === undefined) throw new Error('README.md has no settings')
  return JSON.parse(block) as object
}

function writeJson(file: string, value: object): void {
  mkdirSync(path.dirname(file), { recursive: true })
  writeFileSync(file, JSON.stringify(value))
}
