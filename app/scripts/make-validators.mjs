// Writes the checks of all forms, as plain code, from the schemas in proto/.
// The app then checks what a program says without making code at run time.
// The result is not committed. `npm run build`, `test` and `typecheck` make it again.
//
// What answer-check.cjs exports: for each schema file its name in camel case (findings, systemView, control), and for
// each form inside it that name, `_` and the form (control_State). `view` is the older name of systemView.
import { mkdirSync, writeFileSync } from 'node:fs'
import Ajv2020 from 'ajv/dist/2020.js'
import standalone from 'ajv/dist/standalone/index.js'
import { schemas } from './schemas.mjs'

const camel = (name) => name.replace(/-(.)/g, (_, letter) => letter.toUpperCase())
// Stops at the first mistake (no allErrors): the answer may hold very much that is wrong.
const ajv = new Ajv2020.default({ strict: true, allowUnionTypes: true, code: { source: true } })
const names = {}
for (const { name, schema } of schemas) {
  ajv.addSchema(schema)
  names[camel(name)] = schema.$id
  for (const form of Object.keys(schema.$defs ?? {})) names[`${camel(name)}_${form}`] = `${schema.$id}#/$defs/${form}`
}
const code = `${standalone.default(ajv, names)}\nexports.view = exports.systemView;\n`
for (const folder of ['../src/shell/', '../dist/shell/shell/']) {
  mkdirSync(new URL(folder, import.meta.url), { recursive: true })
  writeFileSync(new URL(`${folder}answer-check.cjs`, import.meta.url), code)
}
