/**
 * ESM loader hook serving installed modules from a single-file pack.
 * Conditional bare specifier resolution is delegated to Node's native resolver;
 * this hook only removes the per-file open() cost from `load()` and relative
 * extension probing from `resolve()`.
 */
import { readFileSync, statSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const PACK = process.env.DSH_MODULE_PACK_FILE
let packBuf = null
let base = 0
const packMap = new Map()
const variants = new Map()

const FORMATS = ['commonjs', 'module', 'json']

function sentinelStale(runtimeDir, packMtime) {
  const sentinels = [
    'node_modules/@deepseek-ai/dsh-desktop-host/lib/index.js',
    'node_modules/@deepseek-ai/dsh-app-boot/lib/index.js',
    'node_modules/@deepseek-ai/cordis-plugin-loader/lib/index.js',
    'node_modules/@deepseek-ai/dsh/package.json',
  ]
  for (const rel of sentinels) {
    try {
      if (statSync(join(runtimeDir, rel)).mtimeMs > packMtime) return true
    } catch {
      return true
    }
  }
  return false
}

function loadPack() {
  if (packBuf) return true
  if (!PACK || process.env.DSH_MODULE_PACK === '0') return false
  try {
    const packStat = statSync(PACK)
    const runtimeDir = dirname(dirname(PACK))
    if (sentinelStale(runtimeDir, packStat.mtimeMs)) return false
    const buf = readFileSync(PACK)
    if (buf.toString('ascii', 0, 8) !== 'DSHPACK1') return false
    const indexLen = Number(buf.readBigUInt64LE(8))
    base = 16 + indexLen
    const lines = buf.toString('utf8', 16, base).trim().split('\n')
    const count = Number(lines[0])
    for (let i = 1; i <= count; i++) {
      const [offset, length, format, url] = lines[i].split('\t')
      const entry = [base + Number(offset), Number(length), Number(format)]
      packMap.set(url, entry)
      variants.set(url, url)
      variants.set(`${url}.js`, url)
      variants.set(`${url}.mjs`, url)
      variants.set(`${url}.json`, url)
      variants.set(`${url}/index.js`, url)
      variants.set(`${url}/index.mjs`, url)
      variants.set(`${url}/index.json`, url)
    }
    packBuf = buf
    return true
  } catch {
    return false
  }
}

export async function resolve(specifier, context, nextResolve) {
  if (!loadPack()) return nextResolve(specifier, context)
  // Bare specifiers must keep Node's conditional exports resolution intact.
  if (!specifier.startsWith('.') && !specifier.startsWith('/') && !specifier.startsWith('file:')) {
    return nextResolve(specifier, context)
  }
  let url
  if (context.parentURL) {
    try {
      const candidate = new URL(specifier, context.parentURL).href
      url = variants.get(candidate) ?? variants.get(`${candidate}.js`)
        ?? variants.get(`${candidate}/index.js`) ?? variants.get(`${candidate}.mjs`)
        ?? variants.get(`${candidate}.json`)
    } catch {
      url = undefined
    }
  } else {
    url = variants.get(specifier)
  }
  const entry = url === undefined ? undefined : packMap.get(url)
  if (entry === undefined) return nextResolve(specifier, context)
  return { url, format: FORMATS[entry[2]] ?? 'commonjs', shortCircuit: true }
}

export async function load(url, context, nextLoad) {
  if (!loadPack()) return nextLoad(url, context)
  // The host entry point is always loaded from disk, never from its own pack copy.
  if (url.endsWith('/@deepseek-ai/dsh-desktop-host/lib/index.js')) return nextLoad(url, context)
  const entry = packMap.get(url)
  if (entry === undefined || entry[2] === 0) return nextLoad(url, context)
  return {
    format: entry[2] === 2 ? 'json' : 'module',
    source: packBuf.toString('utf8', entry[0], entry[0] + entry[1]),
    shortCircuit: true,
  }
}

export function packPathOf(runtimeDir) {
  return pathToFileURL(join(runtimeDir, 'module-pack', 'modules.bin')).href
}

export function runtimeDirOf(registerUrl) {
  return dirname(dirname(dirname(fileURLToPath(registerUrl))))
}
