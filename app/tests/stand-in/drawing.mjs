#!/usr/bin/env node
// A second stand-in for the mechmesh program, for the tests of drawing on the map. It judges nothing: the project folder
// holds all answers, so a test can show any map, any parts list and any verdict.
//
//   answers.json  { "view", "findings", "library",
//                   "fits":  { "<port>": { "ends": [...], "link_types": [...], "delay": ms } },
//                   "edit":  { "delay": ms, "refuse": n } }     refuse: the n-th edit is refused
//
// `place` is really done: the places are kept in project.layout.yaml (as JSON text), and the next answer has them.
// `add-part` adds a part without ports. All other operations change nothing in the view. What was asked is written to
// calls.jsonl, one line for each call.
import { createHash } from 'node:crypto'
import { appendFileSync, existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const YAML = 'project.yaml'
const LAYOUT = 'project.layout.yaml'
const argv = process.argv.slice(2)
const words = []
for (let i = 1; i < argv.length; i++) {
  if (argv[i] === '--core' || argv[i] === '--request') i++
  else words.push(argv[i])
}
const [command, folder] = [argv[0], words[0]]
const at = (file) => join(folder, file)
const answers = JSON.parse(readFileSync(at('answers.json'), 'utf8'))
const text = (file) => (existsSync(at(file)) ? readFileSync(at(file), 'utf8') : null)
const mark = (t) => (t === null ? null : `sha256:${createHash('sha256').update(t).digest('hex')}`)
const files = () => ({ form: 'files-1', files: { [YAML]: mark(text(YAML)), [LAYOUT]: mark(text(LAYOUT)) } })
const print = (data, code = 0) => {
  process.exitCode = code
  process.stdout.write(JSON.stringify(data) + '\n')
}
const note = (call) => appendFileSync(at('calls.jsonl'), JSON.stringify(call) + '\n')

function result() {
  const view = structuredClone(answers.view)
  for (const line of (text(YAML) ?? '').split('\n')) {
    if (!line.startsWith('# added ')) continue
    const { name, type, body } = JSON.parse(line.slice(8))
    view.parts.push({ path: name, label: null, kind: 'component', type, type_name: type, summary: null, inside: null, body: body ?? null, copy_of: null, way: null, realism: null, invented: false, settings: [], ports: [] })
  }
  const kept = text(LAYOUT)
  if (kept !== null) view.layout = JSON.parse(kept)
  return { view, findings: answers.findings, values: { form: 'values-1', complete: true, things: [] }, files: files() }
}

function edit(request) {
  note({ edit: request.ops ?? 'take back' })
  const number = readFileSync(at('calls.jsonl'), 'utf8').split('\n').filter((l) => l.startsWith('{"edit"')).length
  const how = answers.edit ?? {}
  setTimeout(() => {
    if (how.refuse === number) return print({ error: { code: 'cannot-edit-here', text: 'the stand-in refuses this' } }, 1)
    const before = { [YAML]: text(YAML), [LAYOUT]: text(LAYOUT) }
    for (const op of request.ops ?? []) {
      if (op['add-part']) writeFileSync(at(YAML), `${text(YAML)}# added ${JSON.stringify(op['add-part'])}\n`)
      if (op.place?.forget) rmSync(at(LAYOUT), { force: true })
      if (op.place?.places) {
        const { layout } = result().view
        for (const { on, at: [x, y] } of op.place.places) {
          const list = on.kind === 'link' ? layout.links : layout.parts
          const old = list.find((p) => p.path === on.path)
          if (old) Object.assign(old, { x, y })
          else list.push({ path: on.path, x, y })
        }
        writeFileSync(at(LAYOUT), JSON.stringify(layout))
      }
    }
    const changed = [YAML, LAYOUT].filter((f) => text(f) !== before[f])
    const patch = { form: 'patch-1', files: (changed.length ? changed : [YAML]).map((file) => ({ file, before: mark(before[file]), after: mark(text(file)), splices: [{ at: 0, old: before[file] ?? '', new: text(file) ?? '' }] })) }
    const all = result()
    const placed = (request.ops ?? []).every((o) => o.place)
    print({ ok: { form: 'edit-answer-1', title: 'Do it', names: [], notes: [], gone: [], patch, result: placed ? { layout: all.view.layout, files: all.files } : all } })
  }, how.delay ?? 0)
}

if (command === 'view') print(result())
else if (command === 'library') print({ ok: answers.library })
else if (command === 'fits') {
  const [, port] = words
  const without = argv.includes('--without') ? argv[argv.indexOf('--without') + 1] : null
  note({ fits: port, without })
  const known = answers.fits?.[port] ?? {}
  setTimeout(() => print({ ok: { form: 'fits-1', from: { kind: 'port', path: port }, files: files(), link_types: known.link_types ?? [], ends: known.ends ?? [] } }), known.delay ?? 0)
} else if (command === 'edit') {
  const pieces = []
  process.stdin.on('data', (piece) => pieces.push(piece))
  process.stdin.on('end', () => edit(JSON.parse(Buffer.concat(pieces).toString('utf8'))))
} else {
  process.stderr.write(`mechmesh: this call is not understood: ${argv.join(' ')}\n`)
  process.exitCode = 2
}
