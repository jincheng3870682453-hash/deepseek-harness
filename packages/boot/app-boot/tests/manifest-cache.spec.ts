/** Parsed package manifests are reused until the file's mtime or size changes. */

import { mkdtempSync, rmSync, unlinkSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { readManifestJson } from '../src/manifest-cache.ts'

let dir = ''

afterEach(() => {
  if (dir !== '') rmSync(dir, { recursive: true, force: true })
  dir = ''
})

function writeManifest(contents: string): string {
  dir = mkdtempSync(join(tmpdir(), 'dsh-manifest-cache-'))
  const filename = join(dir, 'package.json')
  writeFileSync(filename, contents)
  return filename
}

describe('manifest cache', () => {
  it('returns the same parsed object while the file is unchanged', () => {
    const filename = writeManifest('{"name":"cached","version":"1.0.0"}')
    const first = readManifestJson(filename)
    expect(first).toEqual({ name: 'cached', version: '1.0.0' })
    expect(readManifestJson(filename)).toBe(first)
  })

  it('reparses after the file content changes', () => {
    const filename = writeManifest('{"name":"cached","version":"1.0.0"}')
    readManifestJson(filename)
    writeFileSync(filename, '{"name":"cached","version":"2.0.0","extra":true}')
    expect(readManifestJson(filename)).toEqual({ name: 'cached', version: '2.0.0', extra: true })
  })

  it('reparses after the modification time changes', () => {
    const filename = writeManifest('{"name":"cached"}')
    const first = readManifestJson(filename)
    const future = new Date(Date.now() + 5000)
    utimesSync(filename, future, future)
    expect(readManifestJson(filename)).not.toBe(first)
    expect(readManifestJson(filename)).toEqual({ name: 'cached' })
  })

  it('propagates missing-file and malformed-JSON errors', () => {
    const filename = writeManifest('{"name":"cached"}')
    unlinkSync(filename)
    let missing: unknown
    try { readManifestJson(filename) } catch (error) { missing = error }
    expect(missing).toMatchObject({ code: 'ENOENT' })
    const malformed = join(dir, 'malformed.json')
    writeFileSync(malformed, '{')
    expect(() => readManifestJson(malformed)).toThrow(SyntaxError)
  })
})
