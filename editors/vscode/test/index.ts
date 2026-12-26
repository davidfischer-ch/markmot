/** Runs the tests of one window, inside VS Code. */

import path from 'node:path'
import Mocha from 'mocha'

export async function run(): Promise<void> {
  const mocha = new Mocha({ forbidOnly: true, timeout: 60_000 })
  mocha.addFile(path.join(__dirname, `${process.env.MARKMOT_SUITE ?? ''}.js`))
  await new Promise<void>((resolve, reject) => {
    mocha.run((failures) => {
      if (failures === 0) resolve()
      else reject(new Error(`${String(failures)} tests failed`))
    })
  })
}
