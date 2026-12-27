// Writes src/shared/<name>.gen.ts for every schema in proto/. With --check it only compares.
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { compileFromFile } from 'json-schema-to-typescript'
import { PROTO, schemas } from './schemas.mjs'

let old = false
for (const { name, file: from } of schemas) {
  const text = await compileFromFile(PROTO + from, {
    bannerComment: `/* Made by scripts/make-types.mjs from proto/${from}. Do not edit. */`,
    style: { singleQuote: true, semi: false },
    cwd: PROTO, // a schema may name a form of the file beside it
  })
  const file = new URL(`../src/shared/${name}.gen.ts`, import.meta.url)
  if (process.argv.includes('--check')) old ||= !existsSync(file) || readFileSync(file, 'utf8').replaceAll('\r\n', '\n') !== text
  else writeFileSync(file, text)
}
if (old) {
  console.error('src/shared/*.gen.ts is older than proto/. Run: npm run types')
  process.exit(1)
}
