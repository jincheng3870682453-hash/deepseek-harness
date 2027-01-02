/** Build the zero-dependency Windows native accelerator binaries with cargo. */

import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const CRATE_DIR = fileURLToPath(new URL('..', import.meta.url))

/**
 * Compile `dsh-fast.exe` and `dsh-pack.exe` and optionally copy the launcher.
 * @param {{ destination?: string | undefined }} options
 * @returns {{ fastExe: string, packExe: string }}
 */
export function buildWindowsAccelerator(options = {}) {
  if (process.platform !== 'win32') {
    throw new Error('windows-accelerator: native Windows build requires a Windows host')
  }
  const cargo = process.env.CARGO ?? 'cargo'
  execFileSync(cargo, ['build', '--release', '--locked', '--features', 'win-launcher'], {
    cwd: CRATE_DIR,
    stdio: 'inherit',
  })
  const release = join(CRATE_DIR, 'target', 'release')
  const fastExe = join(release, 'dsh-fast.exe')
  const packExe = join(release, 'dsh-pack.exe')
  for (const exe of [fastExe, packExe]) {
    if (readFileSync(exe).subarray(0, 2).toString('ascii') !== 'MZ') {
      throw new Error(`windows-accelerator: unexpected binary header in ${exe}`)
    }
  }
  if (options.destination !== undefined) {
    mkdirSync(options.destination, { recursive: true })
    copyFileSync(fastExe, join(options.destination, 'dsh-fast.exe'))
  }
  return { fastExe, packExe }
}

if (process.argv[1] !== undefined && fileURLToPath(import.meta.url) === process.argv[1]) {
  const { fastExe, packExe } = buildWindowsAccelerator()
  console.log(`windows-accelerator: ${fastExe}\nwindows-accelerator: ${packExe}`)
}
