/**
 * Write a package for each target, `markmot-<target>.vsix`, with the program inside.
 *
 *   npm run package -- ../../target/release/markmot linux-x64 [target...]
 *
 * It runs where the program runs: its version is read, and packages written on Windows lose the
 * executable bit.
 */

import { execFileSync } from 'node:child_process'
import {
  chmodSync, copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync,
} from 'node:fs'
import path from 'node:path'
import { build } from 'esbuild'
import { createVSIX } from '@vscode/vsce'
import manifest from '../package.json' with { type: 'json' }

const ROOT = path.resolve(import.meta.dirname, '..')
const REPOSITORY = path.resolve(ROOT, '../..')
const RULE = `\n${'-'.repeat(80)}\n\n`

const [program, ...targets] = process.argv.slice(2)
if (program === undefined || targets.length === 0) {
  throw new Error('usage: npm run package -- <program> <target>...')
}

const version = execFileSync(program, ['--version'], { encoding: 'utf8' }).trim()
if (version !== `markmot ${manifest.version}`) {
  throw new Error(`${program} is ${version}, and the extension ${manifest.version}`)
}

rmSync(path.join(ROOT, 'bin'), { recursive: true, force: true })
mkdirSync(path.join(ROOT, 'bin'))
const copy = path.join(ROOT, 'bin', path.basename(program))
copyFileSync(program, copy)
chmodSync(copy, 0o755)

const { metafile } = await build({
  absWorkingDir: ROOT,
  entryPoints: ['src/extension.ts'],
  // Its other file holds the code of three packages, without their licences.
  alias: { minimatch: 'minimatch/raw' },
  outfile: 'dist/extension.js',
  bundle: true,
  external: ['vscode'],
  format: 'cjs',
  metafile: true,
  minify: true,
  platform: 'node',
  target: 'node20',
})
writeLicences(Object.keys(metafile.inputs))

for (const target of targets) {
  await createVSIX({
    cwd: ROOT,
    dependencies: false,
    packagePath: path.join(ROOT, `markmot-${target}.vsix`),
    target,
  })
}

/** Write the licence of markmot, and those of the crates and of the bundled npm packages. */
function writeLicences(sources: string[]): void {
  const mit = readFileSync(path.join(REPOSITORY, 'LICENSE-MIT'), 'utf8')
  const apache = readFileSync(path.join(REPOSITORY, 'LICENSE-APACHE'), 'utf8')
  const choice = 'markmot is under the MIT licence or the Apache licence 2.0, as you choose.\n'
  writeFileSync(path.join(ROOT, 'LICENSE.txt'), [choice, mit, apache].join(RULE))

  const folders = new Set(
    sources.flatMap((source) => /^.*node_modules\/(?:@[^/]+\/)?[^/]+/.exec(source)?.[0] ?? []),
  )
  const bundled = new Set([...folders].map(packageName))
  const licences = [...folders].sort().map((folder) => {
    const { dependencies = {} } = JSON.parse(
      readFileSync(path.join(ROOT, folder, 'package.json'), 'utf8'),
    ) as { dependencies?: Record<string, string> }
    // A file already bundled by its author hides the packages it holds.
    const hidden = Object.keys(dependencies).filter((name) => !bundled.has(name))
    if (hidden.length > 0) throw new Error(`${folder} hides ${hidden.join(', ')}`)
    const file = readdirSync(path.join(ROOT, folder)).find((name) => /^licen[cs]e/i.test(name))
    if (file === undefined) throw new Error(`${folder} has no licence`)
    const text = readFileSync(path.join(ROOT, folder, file), 'utf8')
    return `${packageName(folder)}\n\n${text}`
  })
  const crates = readFileSync(path.join(REPOSITORY, 'LICENSE-THIRD-PARTY.txt'), 'utf8')
  const packages = 'The licences of the npm packages the extension is built with.\n'
  writeFileSync(
    path.join(ROOT, 'LICENSE-THIRD-PARTY.txt'),
    [crates, packages, ...licences].join(RULE),
  )
}

function packageName(folder: string): string {
  return folder.replace(/^.*node_modules\//, '')
}
