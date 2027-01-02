/**
 * Build a single-file module pack for an installed runtime, collapsing thousands
 * of filesystem `open()` calls during startup into one sequential read.
 * @module @deepseek-ai/dsh-app-boot/module-pack
 */

import { mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync, type Dirent } from 'node:fs'
import { dirname, join } from 'node:path'

const MAGIC = Buffer.from('DSHPACK1', 'ascii')
const DEFAULT_CONCURRENCY = 8
const DEFAULT_MAX_FILE_BYTES = 12 * 1024 * 1024
const MODULE_EXTENSIONS = /\.(js|mjs|cjs|json)$/

/** ESM format code used by the loader hook: 0 = commonjs, 1 = module, 2 = json. */
export type ModuleFormat = 0 | 1 | 2

export interface ModulePackOptions {
  /** Output path; defaults to `<runtimeDir>/module-pack/modules.bin`. */
  readonly packPath?: string
  /** Number of concurrent readers; defaults to 8. */
  readonly concurrency?: number
  /** Skip files larger than this many bytes; defaults to 12 MiB. */
  readonly maxFileBytes?: number
  /** Extra dependency roots (for example a profile's `node_modules`). */
  readonly extraRoots?: readonly string[]
}

export interface ModulePackResult {
  readonly packPath: string
  readonly fileCount: number
  readonly byteLength: number
}

function collectFiles(root: string, out: string[], maxFileBytes: number): void {
  let entries: Dirent[] = []
  try {
    entries = readdirSync(root, { withFileTypes: true, encoding: 'utf8' })
  } catch {
    return
  }
  const dirs: string[] = []
  for (const entry of entries) {
    const name = entry.name
    if (name.endsWith('.bak') || name.startsWith('.')) continue
    const path = join(root, name)
    if (entry.isDirectory()) {
      if (name === 'cache' || name === 'compile' || name === 'compile-new') continue
      dirs.push(path)
    } else if (entry.isFile() && MODULE_EXTENSIONS.test(name)) {
      try {
        if (statSync(path).size <= maxFileBytes) out.push(path)
      } catch {
        // Ignore races with package managers removing files during build.
      }
    }
  }
  for (const dir of dirs) collectFiles(dir, out, maxFileBytes)
}

/** Read only the top-level `"type"` field of a package.json without a full JSON parse. */
function isEsmPackage(text: string): boolean {
  const bytes = Buffer.from(text, 'utf8')
  let i = 0
  let depth = 0
  while (i < bytes.length) {
    const byte = bytes[i]
    if (byte === 0x22) {
      const start = i
      i += 1
      while (i < bytes.length) {
        if (bytes[i] === 0x5c) { i += 2; continue }
        if (bytes[i] === 0x22) { i += 1; break }
        i += 1
      }
      if (depth === 1 && bytes.subarray(start, i).toString('utf8') === '"type"') {
        let j = i
        while (j < bytes.length && (bytes[j] ?? 0) <= 0x20) j += 1
        if (bytes[j] === 0x3a) {
          j += 1
          while (j < bytes.length && (bytes[j] ?? 0) <= 0x20) j += 1
          return bytes.subarray(j, j + 8).toString('utf8') === '"module"'
        }
      }
    } else if (byte === 0x7b || byte === 0x5b) {
      depth += 1
      i += 1
    } else if (byte === 0x7d || byte === 0x5d) {
      if (depth > 0) depth -= 1
      i += 1
    } else {
      i += 1
    }
  }
  return false
}

function moduleFormat(path: string): ModuleFormat {
  if (path.endsWith('.json')) return 2
  if (path.endsWith('.mjs')) return 1
  if (path.endsWith('.cjs')) return 0
  let dir = dirname(path)
  for (;;) {
    const pkg = join(dir, 'package.json')
    try {
      return isEsmPackage(readFileSync(pkg, 'utf8')) ? 1 : 0
    } catch {
      const parent = dirname(dir)
      if (parent === dir) return 0
      dir = parent
    }
  }
}

function toFileUrl(path: string): string {
  const normalized = path.replace(/\\/g, '/')
  return /^[A-Za-z]:\//.test(normalized) ? `file:///${normalized}` : normalized
}

/**
 * Pack every module file under `<runtimeDir>/node_modules` (plus optional extra roots)
 * into one binary file readable by `assets/module-pack-hook.mjs`.
 * @param runtimeDir - installation runtime directory passed to the Desktop Host.
 * @param options - output location, concurrency, and extra roots.
 * @returns the written pack path and size statistics.
 */
export async function buildModulePack(
  runtimeDir: string, options: ModulePackOptions = {},
): Promise<ModulePackResult> {
  const maxFileBytes = options.maxFileBytes ?? DEFAULT_MAX_FILE_BYTES
  const concurrency = Math.max(1, options.concurrency ?? DEFAULT_CONCURRENCY)
  const roots = [join(runtimeDir, 'node_modules'), ...(options.extraRoots ?? [])]
  const files: string[] = []
  for (const root of roots) collectFiles(root, files, maxFileBytes)
  files.sort()
  const unique = [...new Set(files)]
  const contents: (Buffer | undefined)[] = new Array(unique.length)
  let cursor = 0
  const workers = Array.from({ length: Math.min(concurrency, unique.length) }, async () => {
    for (;;) {
      const index = cursor++
      const file = unique[index]
      if (file === undefined) return
      try {
        contents[index] = readFileSync(file)
      } catch {
        contents[index] = undefined
      }
    }
  })
  await Promise.all(workers)
  const indexLines: string[] = []
  const payloads: Buffer[] = []
  let offset = 0
  for (let i = 0; i < unique.length; i++) {
    const buf = contents[i]
    const file = unique[i]
    if (buf === undefined || file === undefined) continue
    const url = toFileUrl(file)
    indexLines.push(`${offset}\t${buf.length}\t${moduleFormat(file)}\t${url}`)
    payloads.push(buf)
    offset += buf.length
  }
  const index = `${indexLines.length}\n${indexLines.join('\n')}\n`
  const indexBuf = Buffer.from(index, 'utf8')
  const header = Buffer.alloc(16)
  MAGIC.copy(header, 0)
  header.writeBigUInt64LE(BigInt(indexBuf.length), 8)
  const packPath = options.packPath ?? join(runtimeDir, 'module-pack', 'modules.bin')
  mkdirSync(dirname(packPath), { recursive: true })
  const tmp = `${packPath}.${process.pid}.tmp`
  writeFileSync(tmp, Buffer.concat([header, indexBuf, ...payloads]))
  renameSync(tmp, packPath)
  return { packPath, fileCount: indexLines.length, byteLength: offset + 16 + indexBuf.length }
}
