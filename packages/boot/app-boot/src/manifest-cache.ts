/** Stat-validated cache for parsed package manifests read repeatedly during profile boot. */

import { readFileSync, statSync } from 'node:fs'

interface CachedManifest {
  readonly mtimeMs: number
  readonly size: number
  readonly value: unknown
}

const manifests = new Map<string, CachedManifest>()

/**
 * Read and parse one package manifest, reusing the parsed object while the file's
 * modification time and size are unchanged. The returned object is shared with later
 * readers and must not be mutated.
 * @param filename - absolute path of the manifest.
 * @returns the parsed JSON object.
 * @throws whatever the underlying read or parse throws for a missing or malformed file.
 */
export function readManifestJson<T extends object = Record<string, unknown>>(filename: string): T {
  const stat = statSync(filename, { throwIfNoEntry: false })
  if (stat !== undefined) {
    const cached = manifests.get(filename)
    if (cached !== undefined && cached.mtimeMs === stat.mtimeMs && cached.size === stat.size) return cached.value as T
  }
  const value = JSON.parse(readFileSync(filename, 'utf8')) as T
  if (stat !== undefined) manifests.set(filename, { mtimeMs: stat.mtimeMs, size: stat.size, value })
  return value
}
