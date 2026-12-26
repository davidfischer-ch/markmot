/** The servers the extension starts. The tests run in the same process, and see them all. */

import childProcess, { type ChildProcess } from 'node:child_process'

const started: ChildProcess[] = []
let listener: (() => void) | undefined

const spawn = childProcess.spawn
childProcess.spawn = ((...parameters: Parameters<typeof spawn>) => {
  const child = spawn(...parameters)
  if (child.spawnargs[1] === 'server' && child.spawnargs.length === 2) {
    started.push(child)
    const run = listener
    listener = undefined
    run?.()
  }
  return child
}) as typeof spawn

/** Return the servers that run, the last one started at the end. */
export function servers(): ChildProcess[] {
  return started.filter((child) => child.exitCode === null && child.signalCode === null)
}

/** Call `run` as soon as the next server is started, before it has answered. */
export function onNextServer(run: () => void): void {
  listener = run
}
