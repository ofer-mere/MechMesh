#!/usr/bin/env node
// A stand-in for the mechmesh program, for the tests of the app. It takes the calls that the app may make:
// `view`, `edit` (with `--request -` or `--break-lock`), `library`, `fits` and `new`. The views and findings come from
// app/fixtures, the answers to library and fits from proto/samples/m2.
//
// An edit is real enough to be undone: it appends a line to project.yaml, and its patch takes the line away again. A
// request that only places boxes appends to project.layout.yaml. The fingerprints are those of the files.
//
// A file stand-in.json in the target folder steers it:
//   { "fixture": "team", "mode": "ok", "then": "ground-robot", "edit": "ok", "refuseAt": 4, "library": "ok", "fits": "ok" }
// `then` is the fixture after the first edit. `mode` is the one of `view`.
// With that file it also writes down how it was called: stand-in-call.json (the last call), stand-in-calls.jsonl (all of
// them, with what came on the standard input) and stand-in-ended (one line for each edit that came to its end).
// Without it the answer is that of the fixture with the name of the folder.
//
// The modes of view: ok, slow (no answer), not-json, not-utf8, wrong-shape, other-version, extra-key,
// with-values-files-extra (one member more), old (only view and findings, as a program that cannot edit),
// wrong-values, wrong-files, values-only, files-only,
// huge (a very large answer), fail (exit code 2 and a sentence).
// The modes of edit: ok, slow (answers after a while), never (no answer), refused, has-uses (a removal without
// with_uses is refused), changed-since, busy, garbage, wrong-form. `refuseAt` refuses the n-th request.
// Modes of edit that write the files and then lose the answer: wrote-garbage, wrote-crash (ends with 101 and a sentence
// on the error output), wrote-huge, wrote-new-member (a member that this app does not know). ok-exit1 says ok, ends with
// 1 and has written nothing. `mark` is a word that the broken answers hold.
import { createHash } from 'node:crypto'
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const YAML = 'project.yaml'
const LAYOUT = 'project.layout.yaml'
const LOCK = 'project.yaml.mechmesh-new'

function stop(sentence) {
  process.stderr.write(`mechmesh: ${sentence}\n`)
  process.exitCode = 2
}

const near = (path) => fileURLToPath(new URL(path, import.meta.url))
const json = (path) => JSON.parse(readFileSync(near(path), 'utf8'))
const bytes = (file) => (existsSync(file) ? readFileSync(file) : null)
const mark = (buffer) => (buffer === null ? null : `sha256:${createHash('sha256').update(buffer).digest('hex')}`)
const fingerprints = (folder) => ({ [YAML]: mark(bytes(join(folder, YAML))), [LAYOUT]: mark(bytes(join(folder, LAYOUT))) })
const print = (data, code = 0) => {
  process.exitCode = code
  process.stdout.write(JSON.stringify(data) + '\n')
}
const refuse = (code, text, more = {}) => print({ error: { code, text, ...more } }, 1)

function steering(folder) {
  const control = join(folder, 'stand-in.json')
  const plain = { fixture: basename(folder), mode: 'ok' }
  return existsSync(control) ? { ...plain, ...JSON.parse(readFileSync(control, 'utf8')), written: true } : plain
}

function note(folder, how, argv, stdin) {
  if (!how.written) return
  const call = { argv, cwd: process.cwd(), pid: process.pid }
  writeFileSync(join(folder, 'stand-in-call.json'), JSON.stringify(call))
  appendFileSync(join(folder, 'stand-in-calls.jsonl'), JSON.stringify({ ...call, stdin }) + '\n')
}

/** The number of edits that stand in the file, so that the values show which state they belong to. */
const edits = (folder) => (bytes(join(folder, YAML))?.toString('utf8').match(/^# edit /gm) ?? []).length

function result(folder, how) {
  const count = edits(folder)
  const name = count > 0 && how.then ? how.then : how.fixture
  const read = (file) => json(`../../fixtures/${name}/${file}.json`)
  const value = { key: ['seed'], text: String(count), from: 'project', can_set: true, why_not: null, variants: [] }
  return {
    view: read('view'),
    findings: read('findings'),
    values: { form: 'values-1', complete: true, things: [{ on: { kind: 'project', path: '' }, type: null, values: [value] }] },
    files: { form: 'files-1', files: fingerprints(folder) },
  }
}

function view(folder, how) {
  if (how.mode === 'slow') return void setTimeout(() => {}, 600_000)
  if (how.mode === 'fail') return stop('the core library was not found. This is the stand-in saying so.')
  if (how.mode === 'not-json') return void process.stdout.write('error[reading] this is a line of text, not an object\n')
  if (how.mode === 'not-utf8') return void process.stdout.write(Buffer.from([0x7b, 0x22, 0xff, 0xfe, 0x22, 0x7d]))
  if (how.mode === 'huge') {
    const piece = 'x'.repeat(1 << 16)
    process.stdout.on('error', () => process.exit(0)) // the app stops reading
    let left = 4096 // 256 MB, if nobody stops it
    const more = () => {
      while (left-- > 0) if (!process.stdout.write(piece)) return void process.stdout.once('drain', more)
    }
    return void more()
  }
  if (!existsSync(near(`../../fixtures/${how.fixture}/view.json`))) return stop(`the stand-in has no answer for “${how.fixture}”`)
  const all = result(folder, how)
  if (how.mode === 'old') {
    delete all.values
    delete all.files
  }
  if (how.mode === 'wrong-values') delete all.values.complete
  if (how.mode === 'wrong-files') all.files.files = {}
  if (how.mode === 'values-only') delete all.files
  if (how.mode === 'files-only') delete all.values
  if (how.mode === 'wrong-shape') all.view.parts = 'many'
  if (how.mode === 'other-version') all.view.form = 'system-view-2'
  if (how.mode === 'extra-key' || how.mode === 'with-values-files-extra') all.extra = true
  print(all)
}

/** Does the patch fit the files as they are now? As the real program, the stand-in looks before it writes anything. */
const fitsNow = (folder, patch) => patch.files.every(({ file, after }) => mark(bytes(join(folder, file))) === after)

/** Takes the splices of a patch back, and gives the patch that does them again. */
function takeBack(folder, patch) {
  const files = patch.files.map(({ file, before, after, splices }) => {
    const at = join(folder, file)
    let now = bytes(at) ?? Buffer.alloc(0)
    for (const s of [...splices].reverse()) now = Buffer.concat([now.subarray(0, s.at), Buffer.from(s.old), now.subarray(s.at + Buffer.byteLength(s.new))])
    if (before === null) rmSync(at, { force: true })
    else writeFileSync(at, now)
    return { file, before: after, after: before, splices: [...splices].reverse().map((s) => ({ at: s.at, old: s.new, new: s.old })) }
  })
  return { form: 'patch-1', files }
}

function append(folder, file, line) {
  const at = join(folder, file)
  const was = bytes(at)
  const now = Buffer.concat([was ?? Buffer.alloc(0), Buffer.from(line)])
  writeFileSync(at, now)
  return { form: 'patch-1', files: [{ file, before: mark(was), after: mark(now), splices: [{ at: was?.length ?? 0, old: '', new: line }] }] }
}

function edit(folder, how, request, number) {
  const mode = how.refuseAt === number ? 'refused' : (how.edit ?? 'ok')
  const finish = () => {
    if (mode === 'refused') return refuse('cannot-set', `the stand-in refuses this ${how.mark ?? ''}`.trim())
    if (mode === 'changed-since') return refuse('changed-since', 'the files have changed')
    if (mode === 'busy') return refuse('busy', 'Another MechMesh may be editing this project', { lock: LOCK })
    if (mode === 'garbage') return void process.stdout.write(`this is no answer ${how.mark ?? ''}\n`)
    if (mode === 'wrong-form') return print({ ok: { form: 'edit-answer-2', ...(how.mark ? { mark: how.mark } : {}) } })
    if (request.made_for && JSON.stringify(request.made_for) !== JSON.stringify(fingerprints(folder))) return refuse('changed-since', 'the files have changed')
    if (request.take_back && !fitsNow(folder, request.take_back)) return refuse('changed-since', 'the files have changed since this step')
    const ops = request.ops ?? []
    const uses = [{ file: YAML, line: 1, text: 'a cable ends there', goes: true }]
    if (mode === 'has-uses' && ops.some((o) => o.remove && !o.remove.with_uses)) return refuse('has-uses', 'it is used in 1 place', { uses })
    const placed = ops.length > 0 && ops.every((o) => o.place)
    const title = request.take_back ? 'Undo' : `Do ${Object.keys(ops[0] ?? {})[0] ?? 'nothing'}${how.mark ? ` ${how.mark}` : ''}`
    const patch = request.take_back ? takeBack(folder, request.take_back) : placed ? append(folder, LAYOUT, '# placed\n') : append(folder, YAML, `# edit ${title}\n`)
    const whole = result(folder, how)
    const after = placed && !request.take_back ? { layout: whole.view.layout, files: whole.files } : whole
    const ok = { form: 'edit-answer-1', title, names: [], notes: [], gone: [], patch, result: after }
    if (mode === 'wrote-garbage') return void process.stdout.write(`this is no answer ${how.mark ?? ''}\n`)
    if (mode === 'wrote-crash') {
      process.stderr.write(`thread 'main' panicked at src/edit.rs:1:1: ${how.mark ?? ''} is not a char boundary\n`)
      process.exitCode = 101
      return
    }
    if (mode === 'wrote-huge') return void process.stdout.write('x'.repeat(3_000_000))
    if (mode === 'wrote-new-member') return print({ ok: { ...ok, a_member_of_a_newer_program: how.mark ?? 1 } })
    if (mode === 'ok-exit1') {
      takeBack(folder, patch)
      return print({ ok }, 1)
    }
    print({ ok })
  }
  const end = () => {
    finish()
    if (how.written) appendFileSync(join(folder, 'stand-in-ended'), `${process.pid}\n`)
  }
  if (mode === 'never') return void setTimeout(() => {}, 600_000)
  if (mode === 'slow') return void setTimeout(end, how.delay ?? 500)
  end()
}

function sample(folder, how, kind, change = (x) => x) {
  const mode = how[kind.split('/')[0]] ?? 'ok'
  const send = () => print(change(json(`../../../proto/samples/m2/${kind}/good/small.json`)))
  if (mode === 'refused') return print({ error: { code: 'unreadable', text: 'the stand-in refuses this' } }, 1)
  if (mode === 'garbage') return void process.stdout.write('this is no answer\n')
  if (mode === 'wrong-form') return print({ ok: {} })
  if (mode === 'slow') return void setTimeout(send, how.delay ?? 500)
  send()
}

function answer(argv) {
  const [command, ...rest] = argv
  const words = []
  let without = null
  for (let i = 0; i < rest.length; i++) {
    if (rest[i] === '--core' || rest[i] === '--sources') i++
    else if (rest[i] === '--without') without = rest[++i]
    else words.push(rest[i])
  }
  const [target, ...more] = words.filter((w) => w !== '--json')
  const understood = target !== undefined && !target.startsWith('-')
  if (!understood || !['view', 'edit', 'library', 'fits', 'new'].includes(command)) return stop(`this call is not understood: ${JSON.stringify(argv)}`)

  if (command === 'new') {
    if (existsSync(target) && readdirSync(target).some((n) => n !== 'stand-in.json')) return refuse('not-empty', 'the folder has files in it. Choose an empty one')
    mkdirSync(target, { recursive: true })
    writeFileSync(join(target, YAML), 'format: 1\n')
    return print({ ok: { form: 'new-answer-1', name: basename(target), notes: [], files: { form: 'files-1', files: fingerprints(target) } } })
  }
  if (!existsSync(target)) return stop(`there is nothing at ${target}`)
  const how = steering(target)
  if (command === 'view') {
    if (more.length > 0) return stop('view takes one folder')
    note(target, how, argv, '')
    return view(target, how)
  }
  if (command === 'library') {
    note(target, how, argv, '')
    return sample(target, how, 'library/library-answer')
  }
  if (command === 'fits') {
    note(target, how, argv, '')
    return sample(target, how, 'fits/fits-answer', (a) => ({ ok: { ...a.ok, from: { kind: 'port', path: more[0] }, ...(without ? { link_types: [], ends: [] } : {}) } }))
  }
  if (more.includes('--break-lock')) {
    note(target, how, argv, '')
    rmSync(join(target, LOCK), { force: true })
    return void process.stdout.write('The lock is removed\n')
  }
  const pieces = []
  process.stdin.on('data', (piece) => pieces.push(piece))
  process.stdin.on('end', () => {
    const stdin = Buffer.concat(pieces).toString('utf8')
    note(target, how, argv, stdin)
    const calls = join(target, 'stand-in-calls.jsonl')
    const number = existsSync(calls) ? readFileSync(calls, 'utf8').split('\n').filter((l) => l.includes('"--request"')).length : 0
    edit(target, how, JSON.parse(stdin), number)
  })
}

answer(process.argv.slice(2))
