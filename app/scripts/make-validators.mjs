// Writes the checks of the two answer forms, as plain code, from the schemas in proto/.
// The app then checks an answer of the mechmesh program without making code at run time.
// The result is not committed. `npm run build`, `test` and `typecheck` make it again.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import Ajv2020 from 'ajv/dist/2020.js'
import standalone from 'ajv/dist/standalone/index.js'

const root = new URL('../', import.meta.url)
// Stops at the first mistake (no allErrors): the answer may hold very much that is wrong.
const ajv = new Ajv2020.default({ strict: true, allowUnionTypes: true, code: { source: true } })
for (const name of ['system-view', 'findings']) ajv.addSchema(JSON.parse(readFileSync(new URL(`../proto/${name}.schema.json`, root), 'utf8')), name)
const code = standalone.default(ajv, { view: 'system-view', findings: 'findings' })
for (const folder of ['src/shell/', 'dist/shell/shell/']) {
  mkdirSync(new URL(folder, root), { recursive: true })
  writeFileSync(new URL(`${folder}answer-check.cjs`, root), code)
}
