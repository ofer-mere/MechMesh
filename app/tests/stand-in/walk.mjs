#!/usr/bin/env node
// A third stand-in for the mechmesh program: it can carry a whole walk, from an empty project to a small robot, without
// the real program. It keeps the project as JSON in project.yaml and takes all parts from the prepared parts list.
//
// It is no checker. It knows four rules, only so that the window has findings that come and go. Every free port "fits" every other one
// of its class. It knows no assemblies, no variants, no counted parts and no copies.
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

const YAML = 'project.yaml'
const argv = process.argv.slice(2)
const words = []
let without
for (let i = 1; i < argv.length; i++) {
  if (argv[i] === '--without') without = argv[i + 1]
  if (argv[i] === '--core' || argv[i] === '--request' || argv[i] === '--without') i++
  else if (argv[i] !== '--json') words.push(argv[i])
}
const [command, folder] = [argv[0], words[0]]
const file = join(folder ?? '', YAML)
const { ok: library } = JSON.parse(readFileSync(new URL('../../prepared/library.json', import.meta.url), 'utf8'))
const mark = (text) => `sha256:${createHash('sha256').update(text).digest('hex')}`
const text = () => readFileSync(file, 'utf8')
const files = () => ({ form: 'files-1', files: { [YAML]: mark(text()), 'project.layout.yaml': null } })
const print = (data, code = 0) => {
  process.exitCode = code
  process.stdout.write(JSON.stringify(data) + '\n')
}
const refuse = (code, sentence, more = {}) => print({ error: { code, text: sentence, ...more } }, 1)

// The project: { name, set, bodies, parts: { name: { type, set } }, links: { name: { type, ports, set } }, places }.
// `set` holds the values that were typed, by their key.
const id = (on) => `${on.kind}:${on.path}`
const typeOf = (p, part) => library.parts.find((t) => t.type === p.parts[part]?.type)
const linkType = (type) => library.links.find((t) => t.type === type)
const partOf = (port) => port.slice(0, port.lastIndexOf('.'))
const portsOf = (type) => type.ports.flatMap((port) => (port.count === null ? [port] : Array.from({ length: port.count }, (_, i) => ({ ...port, name: `${port.name}${i + (port.first ?? 0)}` }))))
const portType = (p, path) => portsOf(typeOf(p, partOf(path))).find((x) => x.name === path.slice(path.lastIndexOf('.') + 1))
const typed = (p, on, key) => p.set[id(on)]?.[JSON.stringify(key)]

function valuesOf(p) {
  const thing = (on, type, fields) => ({
    on,
    type,
    values: fields.filter((f) => !f.key.includes('*')).map((f) => {
      const own = typed(p, on, f.key)
      return { key: f.key, text: own ?? f.default, from: own !== undefined ? 'project' : f.default === null ? 'nobody' : 'type', can_set: true, why_not: null, variants: [] }
    }),
  })
  const general = (kind, fields) => [...fields, ...library.fields[kind].filter((g) => !fields.some((f) => f.key.join() === g.key.join()))]
  return {
    form: 'values-1',
    complete: true,
    things: [
      thing({ kind: 'project', path: '' }, null, library.fields.project),
      ...p.bodies.map((path) => thing({ kind: 'body', path }, null, library.fields.body)),
      ...Object.keys(p.parts).flatMap((path) => [
        thing({ kind: 'part', path }, p.parts[path].type, general('part', typeOf(p, path).fields)),
        ...portsOf(typeOf(p, path)).map((x) => thing({ kind: 'port', path: `${path}.${x.name}` }, p.parts[path].type, x.fields)),
      ]),
      ...Object.entries(p.links).map(([path, l]) => thing({ kind: 'link', path }, l.type, general('link', linkType(l.type).fields))),
    ],
  }
}

function findingsOf(p) {
  const all = []
  const say = (level, rule, sentence, on) => all.push({ level, rule, text: sentence, file, line: null, variant: null, place: on.path, on })
  for (const path of Object.keys(p.parts)) {
    const on = { kind: 'part', path }
    if (typed(p, on, ['body']) === undefined) say('error', 'needs-body', 'sits on no body', on)
    if (portsOf(typeOf(p, path)).some((x) => x.class === 'air') && !typed(p, { kind: 'project', path: '' }, ['world', 'origin', 'latitude'])) say('error', 'needs-origin', 'world.origin must say where on Earth the world is', on)
  }
  for (const [path, l] of Object.entries(p.links)) {
    const speeds = l.ports.map((port) => typed(p, { kind: 'port', path: port }, ['baud']) ?? portType(p, port).fields.find((f) => f.key.join() === 'baud')?.default ?? null)
    if (new Set(speeds.filter(Boolean)).size > 1) say('error', 'must-match', `baud must be the same everywhere: ${l.ports.map((x, i) => `${x} has ${speeds[i]}`).join(', ')}`, { kind: 'link', path })
  }
  if (Object.keys(p.parts).length > 0) say('placeholder', 'generic-parts', 'all values of these parts are invented', { kind: 'project', path: '' })
  const levels = ['error', 'warning', 'not-checked', 'placeholder', 'notice', 'accepted']
  return { form: 'findings-1', file, counts: Object.fromEntries(levels.map((l) => [l, all.filter((f) => f.level === l).length])), findings: all }
}

function result(p) {
  const { things } = valuesOf(p)
  const facts = (on, first) => things.find((t) => id(t.on) === id(on)).values.filter((v) => v.text !== null && (v.key[0] === 'settings') === first).map((v) => ({ name: v.key.at(-1), text: v.text, from: v.from, invented: v.from === 'type' }))
  const view = {
    form: 'system-view-1',
    readable: true,
    project: { name: p.name, description: null, file },
    parts: Object.keys(p.parts).map((path) => {
      const type = typeOf(p, path)
      const on = { kind: 'part', path }
      return {
        path, label: typed(p, on, ['label']) ?? null, kind: 'component', type: type.type, type_name: type.name, summary: type.summary, inside: null, body: typed(p, on, ['body']) ?? null, copy_of: null, way: null, realism: type.realism, invented: type.placeholder_values,
        settings: facts(on, true),
        ports: portsOf(type).map((x) => ({ name: x.name, label: null, type: x.type, class: x.class, medium: null, role: null, values: facts({ kind: 'port', path: `${path}.${x.name}` }, false), not_known: [], stands_for: null })),
      }
    }),
    links: Object.entries(p.links).map(([path, l]) => {
      const type = linkType(l.type)
      return { path, label: null, shape: type.shape, class: portType(p, l.ports[0]).class, type: type.type, type_name: type.name, summary: type.summary, inside: null, way: null, realism: type.realism, invented: type.placeholder_values, settings: facts({ kind: 'link', path }, true), ends: l.ports.map((x) => ({ part: partOf(x), port: x.slice(partOf(x).length + 1), side: null, fits: true })), lost_ends: [] }
    }),
    bodies: p.bodies.map((path) => ({ path, inside: null, motion: 'fixed', moved_by: null, attached_to: null })),
    variants: [],
    scenarios: [],
    layout: { parts: p.places, links: [] },
  }
  return { view, findings: findingsOf(p), values: valuesOf(p), files: files() }
}

/** Changes the project. Gives a refusal back, or nothing. */
function change(p, op) {
  const [[kind, what]] = Object.entries(op)
  if (kind === 'add-part') {
    p.parts[what.name] = { type: what.type }
    if (what.body) p.set[`part:${what.name}`] = { '["body"]': what.body }
  } else if (kind === 'add-body') p.bodies.push(what.name)
  else if (kind === 'set') (p.set[id(what.on)] ??= {})[JSON.stringify(what.key)] = what.typed
  else if (kind === 'unset') {
    const own = p.set[id(what.on)] ?? {}
    for (const key of Object.keys(own)) if (what.key.every((w, i) => JSON.parse(key)[i] === w)) delete own[key]
  } else if (kind === 'connect') p.links[what.name ?? `link${Object.keys(p.links).length + 1}`] = { type: what.type, ports: what.ports.map((x) => x.path) }
  else if (kind === 'replug') {
    const { ports } = p.links[what.link.path]
    ports[ports.indexOf(what.from.path)] = what.to.path
  } else if (kind === 'place') p.places = [...p.places.filter((a) => !what.places.some((b) => b.on.path === a.path)), ...what.places.map(({ on, at: [x, y] }) => ({ path: on.path, x, y }))]
  else if (kind === 'rename') {
    const [from, to] = [what.on.path, what.name]
    if (what.on.kind !== 'part') return ['cannot-edit-here', 'the stand-in renames parts only']
    if (p.parts[to]) return ['name-taken', `there is a part ${to} already`]
    const moved = (path) => (path === from ? to : path.startsWith(`${from}.`) ? to + path.slice(from.length) : path)
    p.parts = Object.fromEntries(Object.entries(p.parts).map(([n, v]) => [moved(n), v]))
    p.set = Object.fromEntries(Object.entries(p.set).map(([n, v]) => [`${n.split(':')[0]}:${/^(part|port):/.test(n) ? moved(n.slice(5)) : n.split(':')[1]}`, v]))
    for (const l of Object.values(p.links)) l.ports = l.ports.map(moved)
    p.places = p.places.map((a) => ({ ...a, path: moved(a.path) }))
  } else if (kind === 'remove') {
    for (const { kind: of, path } of what.things) {
      const uses = of === 'part' ? Object.entries(p.links).filter(([, l]) => l.ports.some((x) => partOf(x) === path)).map(([n]) => n) : []
      if (uses.length > 0 && !what.with_uses) return ['has-uses', `${path} is used in ${uses.length} place${uses.length > 1 ? 's' : ''}`, { uses: uses.map((n) => ({ file: YAML, line: 1, text: `the link ${n} ends there`, goes: true })) }]
      for (const n of uses) delete p.links[n]
      if (of === 'part') delete p.parts[path]
      if (of === 'link') delete p.links[path]
      p.places = p.places.filter((a) => a.path !== path)
      for (const n of Object.keys(p.set)) if (n === `${of}:${path}` || n.startsWith(`port:${path}.`)) delete p.set[n]
    }
  } else return ['cannot-edit-here', `the stand-in does not know ${kind}`]
}

function edit(request) {
  const before = text()
  let after
  if (request.take_back) after = request.take_back.files[0].splices[0].old
  else {
    const p = JSON.parse(before)
    for (const op of request.ops) {
      const no = change(p, op)
      if (no) return refuse(...no)
    }
    after = JSON.stringify(p, null, 1) + '\n'
  }
  writeFileSync(file, after)
  const patch = { form: 'patch-1', files: [{ file: YAML, before: mark(before), after: mark(after), splices: [{ at: 0, old: before, new: after }] }] }
  print({ ok: { form: 'edit-answer-1', title: Object.keys(request.ops?.[0] ?? { back: 0 })[0], names: [], notes: [], gone: [], patch, result: result(JSON.parse(after)) } })
}

if (command === 'new') {
  mkdirSync(folder, { recursive: true })
  if (existsSync(file)) refuse('not-empty', 'the folder has files in it')
  else {
    writeFileSync(file, JSON.stringify({ name: basename(folder), set: {}, bodies: [], parts: {}, links: {}, places: [] }, null, 1) + '\n')
    print({ ok: { form: 'new-answer-1', name: basename(folder), notes: [], files: files() } })
  }
} else if (command === 'view') print(result(JSON.parse(text())))
else if (command === 'library') print({ ok: library })
else if (command === 'fits') {
  const p = JSON.parse(text())
  const from = words[1]
  const mine = portType(p, from)
  const joins = { bytes: 'cable', power: 'bus' }[mine.class] // the two that the walk needs
  const link_types = library.links.filter((l) => l.shape === joins && l.type.includes(mine.class === 'power' ? 'power' : 'serial-cable')).map(({ type, name, shape }) => ({ type, name, shape })).slice(0, 1)
  const used = new Set(Object.entries(p.links).flatMap(([name, l]) => (name === without ? [] : l.ports)))
  const ends = Object.keys(p.parts).flatMap((path) =>
    portsOf(typeOf(p, path)).filter((x) => partOf(from) !== path).map((x) => {
      const end = `${path}.${x.name}`
      const why = x.class !== mine.class ? 'no link joins both' : used.has(end) ? `${end} has a link already` : null
      return { on: { kind: 'port', path: end }, verdict: why ? 'no' : 'fits', types: why ? [] : link_types.map((l) => l.type), text: why }
    }),
  )
  print({ ok: { form: 'fits-1', from: { kind: 'port', path: from }, files: files(), link_types, ends } })
} else if (command === 'edit') {
  const pieces = []
  process.stdin.on('data', (piece) => pieces.push(piece))
  process.stdin.on('end', () => { edit(JSON.parse(Buffer.concat(pieces).toString('utf8'))) })
} else {
  process.stderr.write(`mechmesh: this call is not understood: ${argv.join(' ')}\n`)
  process.exitCode = 2
}
