import { mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { cacheKey, fileWitness, readStartupCache, writeStartupCache } from '../src/startup-cache.ts'

describe('startup cache', () => {
  let dir: string

  beforeEach(() => { dir = mkdtempSync(join(tmpdir(), 'dsh-startup-cache-')) })
  afterEach(() => { rmSync(dir, { recursive: true, force: true }) })

  it('returns the same value while witnesses are unchanged', () => {
    const witnessPath = join(dir, 'manifest.json')
    writeFileSync(witnessPath, '{"version":"1.0.0"}')
    const witness = fileWitness(witnessPath)
    expect(witness).toBeDefined()
    const key = cacheKey('scope', witnessPath)
    writeStartupCache(dir, key, { names: ['a', 'b'] }, [witness!])
    expect(readStartupCache(dir, key)).toEqual({ names: ['a', 'b'] })
  })

  it('invalidates when a witness changes size or mtime', () => {
    const witnessPath = join(dir, 'manifest.json')
    writeFileSync(witnessPath, '{"a":1}')
    const witness = fileWitness(witnessPath)!
    const key = cacheKey('scope', witnessPath)
    writeStartupCache(dir, key, ['cached'], [witness])

    writeFileSync(witnessPath, '{"a":12345}')
    expect(readStartupCache(dir, key)).toBeUndefined()

    writeStartupCache(dir, key, ['cached2'], [fileWitness(witnessPath)!])
    const later = new Date(witness.mtimeMs + 5000)
    utimesSync(witnessPath, later, later)
    expect(readStartupCache(dir, key)).toBeUndefined()
  })

  it('invalidates when a witness disappears', () => {
    const witnessPath = join(dir, 'manifest.json')
    writeFileSync(witnessPath, '{}')
    const key = cacheKey('scope', witnessPath)
    writeStartupCache(dir, key, [1], [fileWitness(witnessPath)!])
    rmSync(witnessPath)
    expect(readStartupCache(dir, key)).toBeUndefined()
  })

  it('ignores corrupt cache files and fails validation', () => {
    const key = cacheKey('patches', 'content')
    writeFileSync(join(dir, `${key}.json`), '{not json')
    expect(readStartupCache(dir, key)).toBeUndefined()
    writeStartupCache(dir, key, { unexpected: true })
    expect(readStartupCache(dir, key, (value): value is string[] => Array.isArray(value))).toBeUndefined()
  })

  it('produces distinct keys for distinct inputs', () => {
    expect(cacheKey('a', 'b')).not.toBe(cacheKey('a', 'c'))
    expect(cacheKey('a', 'b')).toBe(cacheKey('a', 'b'))
  })
})
