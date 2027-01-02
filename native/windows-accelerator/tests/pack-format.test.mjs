/** Verify the Rust packer emits the DSHPACK1 format consumed by module-pack-hook.mjs. */

import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import test from 'node:test'

const ROOT = new URL('..', import.meta.url)
const PACKER = join(ROOT.pathname.replace(/^\/([A-Za-z]:)/, '$1'), 'target', 'release', 'dsh-pack.exe')

function fixture(root) {
  const nm = join(root, 'node_modules')
  const write = (rel, content) => {
    const path = join(nm, rel)
    mkdirSync(join(path, '..'), { recursive: true })
    writeFileSync(path, content)
    return path
  }
  write('pkg-esm/package.json', '{"name":"pkg-esm","type":"module"}')
  const esm = write('pkg-esm/index.js', 'export const ok = 1\n')
  write('pkg-cjs/package.json', '{"repository":{"type":"git"},"type":"commonjs"}')
  const cjs = write('pkg-cjs/index.js', 'module.exports = 2\n')
  write('pkg-tricky/package.json', '{"description":"\\"type\\": \\"module\\"","exports":{"type":"module"}}')
  const tricky = write('pkg-tricky/index.js', 'module.exports = 3\n')
  const mjs = write('pkg-cjs/named.mjs', 'export default 4\n')
  const cjsExt = write('pkg-esm/named.cjs', 'module.exports = 5\n')
  const json = write('pkg-esm/data.json', '{"answer":42}\n')
  return { esm, cjs, tricky, mjs, cjsExt, json }
}

function parsePack(buf) {
  assert.equal(buf.toString('ascii', 0, 8), 'DSHPACK1')
  const indexLen = Number(buf.readBigUInt64LE(8))
  const base = 16 + indexLen
  const lines = buf.toString('utf8', 16, base).trim().split('\n')
  const count = Number(lines[0])
  assert.equal(lines.length, count + 1)
  const map = new Map()
  for (let i = 1; i <= count; i++) {
    const [offset, length, format, url] = lines[i].split('\t')
    map.set(url, {
      format: Number(format),
      source: buf.toString('utf8', base + Number(offset), base + Number(offset) + Number(length)),
    })
  }
  return map
}

test('rust dsh-pack emits DSHPACK1 with exact module format detection', { skip: process.platform !== 'win32' }, () => {
  const root = mkdtempSync(join(tmpdir(), 'dsh-pack-test-'))
  try {
    const files = fixture(root)
    const pack = join(root, 'modules.bin')
    execFileSync(PACKER, ['--out', pack, join(root, 'node_modules')], { encoding: 'utf8' })
    const map = parsePack(readFileSync(pack))
    const url = file => pathToFileURL(file).href.replace(/^\/([A-Za-z]:)/, '$1')
    assert.equal(map.size, 9) // 6 code/json fixtures + 3 package.json manifests
    assert.equal(map.get(url(files.esm)).format, 1)
    assert.equal(map.get(url(files.esm)).source, 'export const ok = 1\n')
    assert.equal(map.get(url(files.cjs)).format, 0)
    assert.equal(map.get(url(files.tricky)).format, 0)
    assert.equal(map.get(url(files.mjs)).format, 1)
    assert.equal(map.get(url(files.cjsExt)).format, 0)
    assert.equal(map.get(url(files.json)).format, 2)
    assert.equal(map.get(url(files.json)).source, '{"answer":42}\n')
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})
