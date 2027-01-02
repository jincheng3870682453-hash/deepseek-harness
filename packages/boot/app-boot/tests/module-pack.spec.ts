import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { buildModulePack } from '../src/module-pack.ts'

describe('module pack', () => {
  let root: string

  beforeEach(() => { root = mkdtempSync(join(tmpdir(), 'dsh-module-pack-')) })
  afterEach(() => { rmSync(root, { recursive: true, force: true }) })

  it('packs ESM, CJS and JSON modules with exact format detection', async () => {
    const nm = join(root, 'node_modules')
    const esmPkg = join(nm, '@scope', 'esm')
    const cjsPkg = join(nm, 'cjs-pkg')
    mkdirSync(join(esmPkg, 'lib'), { recursive: true })
    mkdirSync(cjsPkg, { recursive: true })
    // "repository": {"type": "git"} must not be mistaken for top-level "type": "module".
    writeFileSync(join(esmPkg, 'package.json'), JSON.stringify({
      name: '@scope/esm', type: 'module', repository: { type: 'git' },
    }))
    writeFileSync(join(esmPkg, 'lib', 'index.js'), 'export const answer = 42\n')
    writeFileSync(join(cjsPkg, 'package.json'), JSON.stringify({
      name: 'cjs-pkg', description: 'supports module interoperability', type: 'commonjs',
    }))
    writeFileSync(join(cjsPkg, 'index.js'), 'module.exports = 7\n')
    writeFileSync(join(cjsPkg, 'data.json'), '{"ok":true}\n')

    const result = await buildModulePack(root)
    expect(result.fileCount).toBe(5)
    const buf = readFileSync(result.packPath)
    expect(buf.toString('ascii', 0, 8)).toBe('DSHPACK1')
    const indexLen = Number(buf.readBigUInt64LE(8))
    const lines = buf.toString('utf8', 16, 16 + indexLen).trim().split('\n')
    expect(Number(lines[0])).toBe(5)
    const rows = new Map(lines.slice(1).map(line => {
      const [offset, length, format, url] = line.split('\t')
      return [url, { offset: 16 + indexLen + Number(offset), length: Number(length), format: Number(format) }]
    }))
    const esmRow = rows.get(pathToFileURL(join(esmPkg, 'lib', 'index.js')).href)!
    expect(esmRow.format).toBe(1)
    expect(buf.toString('utf8', esmRow.offset, esmRow.offset + esmRow.length)).toBe('export const answer = 42\n')
    const cjsRow = rows.get(pathToFileURL(join(cjsPkg, 'index.js')).href)!
    expect(cjsRow.format).toBe(0)
    expect(buf.toString('utf8', cjsRow.offset, cjsRow.offset + cjsRow.length)).toBe('module.exports = 7\n')
    const jsonRow = rows.get(pathToFileURL(join(cjsPkg, 'data.json')).href)!
    expect(jsonRow.format).toBe(2)
  })

  it('serves packed modules through the hook with zero disk resolvable content', async () => {
    const nm = join(root, 'node_modules')
    const pkg = join(nm, 'packed-dep')
    mkdirSync(pkg, { recursive: true })
    writeFileSync(join(pkg, 'package.json'), JSON.stringify({ name: 'packed-dep', type: 'module' }))
    writeFileSync(join(pkg, 'index.js'), 'export const fromPack = true\n')

    for (const rel of [
      'node_modules/@deepseek-ai/dsh-desktop-host/lib/index.js',
      'node_modules/@deepseek-ai/dsh-app-boot/lib/index.js',
      'node_modules/@deepseek-ai/cordis-plugin-loader/lib/index.js',
      'node_modules/@deepseek-ai/dsh/package.json',
    ]) {
      const target = join(root, rel)
      mkdirSync(join(target, '..'), { recursive: true })
      writeFileSync(target, '')
    }
    const packDir = join(root, 'module-pack')
    const assets = join(import.meta.dirname, '..', 'assets')
    mkdirSync(packDir, { recursive: true })
    const { copyFileSync } = await import('node:fs')
    copyFileSync(join(assets, 'module-pack-hook.mjs'), join(packDir, 'hook.mjs'))
    copyFileSync(join(assets, 'module-pack-register.mjs'), join(packDir, 'register.mjs'))
    await buildModulePack(root, { packPath: join(packDir, 'modules.bin') })

    // Remove the on-disk module after packing: the import can only succeed via the hook.
    rmSync(join(pkg, 'index.js'))
    const probe = join(root, 'probe.mjs')
    writeFileSync(probe, 'import { fromPack } from "./node_modules/packed-dep/index.js"; console.log(fromPack)\n')
    const child = spawnSync(process.execPath, [
      '--import', pathToFileURL(join(packDir, 'register.mjs')).href,
      probe,
    ], { encoding: 'utf8', env: { ...process.env, DSH_MODULE_PACK_FILE: join(packDir, 'modules.bin') } })
    expect(child.status).toBe(0)
    expect(child.stdout.trim()).toBe('true')
  })
})
