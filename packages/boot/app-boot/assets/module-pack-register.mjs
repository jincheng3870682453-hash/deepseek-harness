/** Preload registered with `--import` by the Desktop Host to activate the module pack. */
import { register } from 'node:module'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

if (process.env.DSH_MODULE_PACK !== '0') {
  const here = dirname(fileURLToPath(import.meta.url))
  process.env.DSH_MODULE_PACK_FILE = join(here, 'modules.bin')
  register(pathToFileURL(join(here, 'hook.mjs')).href, import.meta.url)
}
