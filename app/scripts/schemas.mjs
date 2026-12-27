// The schemas of proto/, all of them, for make-types.mjs and make-validators.mjs. A new file there needs no change here.
import { readdirSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

export const PROTO = fileURLToPath(new URL('../../proto/', import.meta.url))
const END = '.schema.json'

/** Each schema with the name of its file: system-view, findings, control, ... */
export const schemas = readdirSync(PROTO)
  .filter((f) => f.endsWith(END))
  .sort()
  .map((file) => ({ name: file.slice(0, -END.length), file, schema: JSON.parse(readFileSync(PROTO + file, 'utf8')) }))
