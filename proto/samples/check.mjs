// Checks samples against the schemas of proto/, with the options that the app uses for its own checks.
//
//   node proto/samples/check.mjs <app folder with node_modules> [<folder of samples>] [-v]
//
// The folder of samples is <schema>/<$defs name in small letters>/good|bad/<what it shows>.json, and it may hold
// numbers.json. Without the argument it is proto/samples/m1. Every good sample must pass, and every bad one must be
// refused for its reason: reasons.json holds for each bad sample a word of the schema's message, and then, if Rust reads
// this form too, a word of Rust's message. exception-names.json, if it is there, pairs the name of a class with the
// kind that is recorded. -v prints why each bad one was refused.
import { readFileSync, readdirSync, existsSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const [app, folder = join(here, 'm1')] = process.argv.slice(2).filter((a) => a !== '-v')
const talk = process.argv.includes('-v')
if (!app) {
  console.error('use: node proto/samples/check.mjs <app folder> [<folder of samples>] [-v]')
  process.exit(2)
}
const Ajv2020 = createRequire(join(resolve(app), 'package.json'))('ajv/dist/2020.js').default
const ajv = new Ajv2020({ strict: true, allowUnionTypes: true })
const read = (file) => JSON.parse(readFileSync(file, 'utf8'))
const proto = join(here, '..')
for (const file of readdirSync(proto).filter((f) => f.endsWith('.schema.json'))) ajv.addSchema(read(join(proto, file)))

let wrong = 0
const count = { good: 0, bad: 0 }
const fail = (text) => { wrong += 1; console.error(`WRONG ${text}`) }

/** The errors in words. Those of the forms that were not meant are left out: they lie above a deeper error. */
const why = (errors) => {
  const deepest = Math.max(...errors.map((e) => e.instancePath.split('/').length))
  const all = errors.filter((e) => e.keyword !== 'oneOf' && e.instancePath.split('/').length === deepest)
  const name = (e) => e.params.additionalProperty ?? e.params.allowedValue ?? ''
  return [...new Set((all.length ? all : errors).map((e) => `${e.instancePath || '/'} ${e.message} ${name(e)}`.trim()))].join('; ')
}

const reasons = existsSync(join(folder, 'reasons.json')) ? read(join(folder, 'reasons.json')) : {}
const unused = new Set(Object.keys(reasons))

const folders = (path) => readdirSync(path, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort()
for (const schema of folders(folder)) {
  const id = `https://mechmesh.invalid/proto/${schema}.schema.json`
  const whole = ajv.getSchema(id)
  const names = ajv.getSchema(id).schema
  for (const root of folders(join(folder, schema))) {
    const plain = (name) => name.replaceAll('-', '').toLowerCase()
    const def = Object.keys(names.$defs).find((d) => plain(d) === plain(root))
    // The title names the whole schema: a recording has only one kind of line.
    const check = plain(names.title) === plain(root) ? whole : ajv.getSchema(`${id}#/$defs/${def}`)
    // A form inside others, or the envelope of a message, is not what the whole schema describes
    const outer = check === whole || (names.oneOf ?? []).some((e) => e.$ref === `#/$defs/${def}`)
    if (!check) { fail(`${schema}/${root}: the schema has no such form`); continue }
    for (const kind of ['good', 'bad']) {
      for (const file of readdirSync(join(folder, schema, root, kind)).sort()) {
        const name = `${schema}/${root}/${kind}/${file}`
        const value = read(join(folder, schema, root, kind, file))
        count[kind] += 1
        for (const c of outer ? new Set([check, whole]) : [check]) if (c(value) !== (kind === 'good')) fail(`${name}: ${kind === 'good' ? ajv.errorsText(c.errors) : 'it passes'}`)
        if (kind !== 'bad' || check(value)) continue
        const said = why(check.errors)
        if (talk) console.log(`${name}\n    ${said}`)
        if (!reasons[name]?.[0] || !said.includes(reasons[name][0])) fail(`${name}: reasons.json expects ${JSON.stringify(reasons[name]?.[0])}, the schema says: ${said}`)
        unused.delete(name)
      }
    }
  }
}

for (const name of unused) fail(`reasons.json: there is no refused sample ${name}`)

if (existsSync(join(folder, 'numbers.json'))) {
  const numbers = read(join(folder, 'numbers.json'))
  const form = ajv.getSchema('https://mechmesh.invalid/proto/contract.schema.json#/$defs/NumberText')
  const bits = (n) => { const v = new DataView(new ArrayBuffer(8)); v.setFloat64(0, n); return v.getBigUint64(0).toString(16).padStart(16, '0') }
  for (const n of numbers.written) if (!form(n.text) || bits(Number(n.text)) !== n.bits) fail(`numbers.json ${n.text}: ${bits(Number(n.text))}`)
  for (const n of numbers.read) if (!form(n.text) || bits(Number(n.text)) !== bits(Number(n.written))) fail(`numbers.json ${n.text}`)
  for (const text of numbers.refused_by_form) if (form(text)) fail(`numbers.json ${JSON.stringify(text)}: it passes`)
  for (const text of numbers.refused_as_not_finite) if (!form(text) || Number.isFinite(Number(text))) fail(`numbers.json ${text}`)
}

if (existsSync(join(folder, 'exception-names.json'))) {
  const kind = ajv.getSchema('https://mechmesh.invalid/proto/contract.schema.json#/$defs/CrashKind')
  for (const e of read(join(folder, 'exception-names.json'))) {
    const cut = [...e.class].map((c) => (/[A-Za-z0-9_]/.test(c) ? c : '_')).slice(0, 64).join('')
    const made = cut === 'panic' || cut === 'ended' ? cut + '_' : cut // these two words are the other cases of CrashKind
    if (made !== e.kind || !kind(e.kind)) fail(`exception-names.json ${e.class}: the rule gives ${made}`)
  }
}

console.log(`${count.good} good and ${count.bad} bad samples, ${wrong} wrong`)
if (wrong || !count.good || !count.bad) process.exit(1)
