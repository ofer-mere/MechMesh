// Writes src/shared/*.gen.ts from the schemas in proto/. With --check it only compares.
import { readFileSync, writeFileSync } from 'node:fs'
import { compileFromFile } from 'json-schema-to-typescript'

const root = new URL('../', import.meta.url)
let old = false
for (const name of ['system-view', 'findings']) {
  const text = await compileFromFile(decodeURIComponent(new URL(`../proto/${name}.schema.json`, root).pathname.replace(/^\/([A-Za-z]:)/, '$1')), {
    bannerComment: `/* Made by scripts/make-types.mjs from proto/${name}.schema.json. Do not edit. */`,
    style: { singleQuote: true, semi: false },
  })
  const file = new URL(`src/shared/${name}.gen.ts`, root)
  if (process.argv.includes('--check')) old ||= readFileSync(file, 'utf8').replaceAll('\r\n', '\n') !== text
  else writeFileSync(file, text)
}
if (old) {
  console.error('src/shared/*.gen.ts is older than proto/. Run: npm run types')
  process.exit(1)
}
