/**
 * Best-effort disk cache with fingerprint validation for boot-time computations.
 * A cache miss or corrupt entry simply recomputes; errors never fail startup.
 * @module @deepseek-ai/dsh-app-boot/startup-cache
 */

import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, renameSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

interface CacheRecord<T> {
  readonly version: 1
  readonly key: string
  /** Files whose identity must stay unchanged for the cached value to remain valid. */
  readonly witnesses: readonly FileWitness[]
  readonly value: T
}

interface FileWitness {
  readonly path: string
  readonly mtimeMs: number
  readonly size: number
}

/** Hash arbitrary inputs into a stable cache key. */
export function cacheKey(...parts: readonly string[]): string {
  return createHash('sha256').update(parts.join('\0')).digest('hex').slice(0, 32)
}

/** Capture a file's mtime and size, or `undefined` when it does not exist. */
export function fileWitness(path: string): FileWitness | undefined {
  const stat = statSync(path, { throwIfNoEntry: false })
  return stat === undefined ? undefined : { path, mtimeMs: stat.mtimeMs, size: stat.size }
}

/**
 * Read a cached value when its key and every witness still match.
 * @param dir - cache directory (created on write only).
 * @param key - computation key produced by {@link cacheKey}.
 * @param validate - optional structural check on the rehydrated value.
 * @returns the cached value, or `undefined` on miss/invalidation.
 */
export function readStartupCache<T>(
  dir: string, key: string, validate?: (value: unknown) => value is T,
): T | undefined {
  const file = join(dir, `${key}.json`)
  try {
    const stat = statSync(file, { throwIfNoEntry: false })
    if (stat === undefined) return undefined
    const record = JSON.parse(readFileSync(file, 'utf8')) as CacheRecord<unknown>
    if (record.version !== 1 || record.key !== key || !Array.isArray(record.witnesses)) return undefined
    for (const witness of record.witnesses) {
      const current = fileWitness(witness.path)
      if (current === undefined || current.mtimeMs !== witness.mtimeMs || current.size !== witness.size) return undefined
    }
    if (validate !== undefined && !validate(record.value)) return undefined
    return record.value as T
  } catch {
    return undefined
  }
}

/**
 * Persist a computed value together with its witnesses, atomically and best-effort.
 * @param dir - cache directory.
 * @param key - computation key produced by {@link cacheKey}.
 * @param value - JSON-serializable result.
 * @param witnesses - files whose mtime/size must remain unchanged.
 */
export function writeStartupCache<T>(
  dir: string, key: string, value: T, witnesses: readonly FileWitness[] = [],
): void {
  try {
    mkdirSync(dir, { recursive: true })
    const record: CacheRecord<T> = { version: 1, key, witnesses, value }
    const file = join(dir, `${key}.json`)
    const tmp = `${file}.${process.pid}.tmp`
    writeFileSync(tmp, JSON.stringify(record), 'utf8')
    renameSync(tmp, file)
  } catch {
    // Cache is optional; never fail boot because of a read-only or full cache directory.
  }
}
