#!/usr/bin/env node
// A stand-in for the mechmesh program, for the tests of the app's run controls. It takes the call
// `engine --core <library> <project folder>` and speaks the control interface of proto/control.schema.json, version 0,
// in the forms of contract number 1.
// Where the interface leaves room, it does what the real `mechmesh engine` does.
// It is no simulator: one part sends the line "hello" ten times a second over one serial cable of 9600 bit/s, and every
// 50th byte is lost. All times follow from that by arithmetic.
//
// Any other command goes to mechmesh.mjs, so one name in MECHMESH_BIN serves both. `view` of a folder that holds
// answers.json gives that file.
//
// A file engine.json in the project folder steers it: { "mode": "good" }. With that file it also writes engine-calls.jsonl
// beside it: first how it was started, then every line that it was sent. A run writes the file "started" there: it stands
// for "the project's own code has run".
//
// Two more words of that file, for forms that the made-up system never gives: "events", which are told as they stand as soon
// as a link is watched, and "started", which is the answer to the call start.
//
// The modes: good, not-trusted, trust-changed, crash, floods, silent, garbage, wrong-form, wrong-answer, long-line,
// ends-early, deaf (stays when its input ends), refuses (start gives an error).
import { createHash } from 'node:crypto'
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

const [command, ...rest] = process.argv.slice(2)
const target = rest.at(-1) ?? ''
if (command === 'engine') engine(target)
else if (command === 'view' && existsSync(join(target, 'answers.json'))) process.stdout.write(readFileSync(join(target, 'answers.json')))
else await import('./mechmesh.mjs')

function engine(folder) {
  const steer = join(folder, 'engine.json')
  const { mode, scenarios, flood: floodSize, events, started } = { mode: 'good', scenarios: { ten_seconds: 10e9 }, flood: 20_000, events: [], started: {}, ...(existsSync(steer) ? JSON.parse(readFileSync(steer, 'utf8')) : {}) }
  const log = (line) => existsSync(steer) && appendFileSync(join(folder, 'engine-calls.jsonl'), line + '\n')
  log(JSON.stringify({ pid: process.pid, argv: process.argv.slice(2), cwd: process.cwd(), core: process.env.MECHMESH_CORE ?? null }))

  const send = (x) => process.stdout.write(JSON.stringify(x) + '\n')
  const tell = (event) => send({ event })
  process.stdout.on('error', () => { if (mode !== 'deaf') process.exit(0) })
  if (mode === 'deaf') setTimeout(() => process.exit(0), 60_000) // a test that fails must not leave it for ever

  // ---- the made-up system: event number i of the run
  const WORD = 'hello\n'
  const byteEnd = (k) => Math.floor((k * 20 * 1e9) / (2 * 9600))
  const lost = (n) => n % 50 === 49
  function happening(i) {
    const line = Math.floor(i / (1 + 2 * WORD.length))
    const r = i % (1 + 2 * WORD.length)
    const run = line * 1e8
    if (r === 0) return { time: run, offer: WORD.length }
    const b = (r - 1) >> 1
    const n = line * WORD.length + b
    const end = run + byteEnd(b + 1)
    if (r % 2 === 0) return { time: end + 1000, n, record: { rx: { time_ns: end + 1000, link: 'cable', n, to: 'reader.uart', lost: lost(n) ? [0] : [] } } }
    const bytes = { data: WORD.charCodeAt(b).toString(16).padStart(2, '0'), timing: { run_ns: run, first: b, half_bits: 20, baud: 9600 } }
    if (b + 1 < WORD.length) bytes.next_by_ns = run + byteEnd(b + 2) + 1000
    return { time: end, record: { tx: { time_ns: end, link: 'cable', n, from: 'sensor.uart', item: { bytes }, legs: [{ to: 'reader.uart', planned_ns: end + 1000 }] } } }
  }

  const fingerprint = (name) => (existsSync(join(folder, name)) ? `sha256:${createHash('sha256').update(readFileSync(join(folder, name))).digest('hex')}` : null)
  const project = { 'project.yaml': fingerprint('project.yaml'), 'project.layout.yaml': fingerprint('project.layout.yaml') }

  // ---- the run
  let phase = 'ready'
  let time = 0 // the last moment at which something happened, like the real engine; not the moment that the clock has reached
  let clock = 0
  let end
  let speed = 'max'
  let measured = 0
  let next = 0 // the number of the next event
  let out
  let failure
  let trusted = !mode.includes('trust')
  let links = { cable: { delivered: 0, in_flight: 0, lost: 0, sent: 0 } }
  let outputs = {} // empty until the part has said something
  let line = ''
  let lines = 0
  let watched = null // { limit, sent: moments of the records of the last second, waiting, skipped, told }
  let flooding = null

  const state = () => ({
    project, phase, time_ns: time, ...(end === undefined ? {} : { end_ns: end }), speed, real_speed: phase === 'running' ? measured : 0,
    links: phase === 'ready' ? {} : links, outputs: phase === 'ready' ? {} : outputs,
    ...(phase === 'ended' ? (failure ?? { verdict: clock === end ? 'passed' : 'stopped' }) : {}),
  })

  /** Works through all events up to and with this moment. */
  function work(to) {
    const records = []
    for (let e; (e = happening(next)).time <= to; next++) {
      time = e.time
      if (e.offer) { links.cable.sent += e.offer; links.cable.in_flight += e.offer; continue }
      records.push(e.record)
      if (!e.record.rx) continue
      links.cable.in_flight -= 1
      links.cable[lost(e.n) ? 'lost' : 'delivered'] += 1
      if (lost(e.n)) continue
      const c = WORD[e.n % WORD.length]
      outputs = { reader: { ...outputs.reader, bytes_received: { whole: links.cable.delivered } } }
      if (c !== '\n') { line += c; continue }
      outputs.reader.lines_received = { whole: ++lines }
      outputs.reader.last_line = { text: line }
      line = ''
      if (lines === 2) tell({ text: { part: 'reader', time_ns: time, text: 'I am <b onclick="x()">here</b>', skipped: 0 } })
      if (mode === 'crash' && lines === 3) {
        failure = { verdict: 'failed', reason: 'crashed', text: 'The part reader crashed, and nothing in the project expects that.' }
        tell({ life: { part: 'reader', time_ns: time, what: 'crashed', kind: 'FileNotFoundError', text: 'FileNotFoundError: <i>map.txt</i>' } })
      }
    }
    clock = Math.max(clock, Math.min(to, end))
    if (watched) {
      watched.waiting.push(...records)
      watched.skipped += watched.waiting.splice(0, Math.max(0, watched.waiting.length - watched.limit)).length // the oldest go
    }
    giveTraffic(Date.now())
    if (clock === end) { time = end; finish() }
  }

  /** At most `limit` records in any second and ten events, also after the end: then the last ones follow. */
  function giveTraffic(now) {
    if (!watched || (watched.waiting.length === 0 && watched.skipped === 0) || now - watched.told < 100) return
    watched.sent = watched.sent.filter((t) => t > now - 1000)
    const records = watched.waiting.splice(0, watched.limit - watched.sent.length)
    if (records.length === 0 && watched.skipped === 0) return
    tell({ traffic: { link: 'cable', records, skipped: watched.skipped } })
    records.forEach(() => watched.sent.push(now))
    Object.assign(watched, { skipped: 0, told: now })
  }

  function finish() {
    phase = 'ended'
    if (out !== undefined) {
      mkdirSync(out, { recursive: true })
      const all = Array.from({ length: next }, (_, i) => happening(i).record).filter(Boolean)
      const { verdict, reason } = state()
      writeFileSync(join(out, 'recording.jsonl'), [...all, { end: { time_ns: time, verdict, ...(reason ? { reason } : {}), links } }].map((r) => JSON.stringify(r)).join('\n') + '\n')
    }
    tell({ state: state() })
  }

  let before = Date.now()
  let told = { at: 0, time: 0 }
  setInterval(() => {
    const now = Date.now()
    const passed = Math.max(1, now - before)
    before = now
    if (flooding) return pour(passed)
    giveTraffic(now)
    if (phase !== 'running') return
    const from = clock
    work(speed === 'max' ? Math.min(end, clock + 5e8) : Math.min(end, Math.floor(clock + passed * 1e6 * speed)))
    measured = (clock - from) / (passed * 1e6)
    // While nothing happens, nothing is said.
    if (phase === 'running' && now - told.at >= 100 && time !== told.time) { told = { at: now, time }; tell({ state: state() }) }
    if (mode === 'ends-early' && clock > 5e8) { process.stderr.write('the stand-in gives up\n'); process.exit(3) }
  }, 20)

  /** 10,000 records in a second, whatever the limit of the watch is, and 7 more left out in each event. */
  function pour(passed) {
    const count = Math.min(passed * 10, floodLeft())
    const records = Array.from({ length: count }, () => {
      const n = flooding.n++
      return { tx: { time_ns: n * 1000, link: 'cable', n, from: 'sensor.uart', item: { bytes: { data: '55' } }, legs: [{ to: 'reader.uart', planned_ns: n * 1000 + 1000 }] } }
    })
    time = Math.max(time, (flooding.n - 1) * 1000)
    for (let i = 0; i < records.length; i += 10) { tell({ traffic: { link: 'cable', records: records.slice(i, i + 10), skipped: 7 } }); tell({ state: state() }) }
    if (floodLeft() === 0) { flooding = null; end = clock = time; finish() }
  }
  const floodLeft = () => floodSize - flooding.n

  // ---- the calls
  const no = (code, text) => ({ error: { code, text } })
  const calls = {
    hello: ({ version }) => version !== 0 ? no('version', 'This engine speaks version 0.') : mode === 'wrong-answer' ? { ok: {} } : { ok: {
      program: '0.0.0-stand-in', control: 0, project: 'first-run', scenarios: Object.entries(scenarios).map(([name, duration_ns]) => ({ name, duration_ns })),
      trust: trusted ? { state: mode === 'good' ? 'not-needed' : 'given', folder, starts: [] } : { state: 'needed', ask: 'secret-5f1c', folder, starts: [{ folder: join(folder, 'library'), launch: 'python3 parts/reader.py', interpreter: '/usr/bin/python3' }] },
    } },
    trust: ({ ask }) => {
      if (ask !== 'secret-5f1c' || mode === 'trust-changed') return no('trust-changed', 'What this project starts has changed since you were asked. Press Run again.')
      trusted = true
      return { ok: {} }
    },
    start: (s) => {
      if (!trusted) return no('not-trusted', 'This project starts code of its own, and you have not allowed that yet.')
      if (mode === 'refuses') return no('cannot-run', 'MechMesh cannot run this yet: the part <u>sensor</u> has no behaviour.')
      if (phase === 'running' || phase === 'paused') return no('already-started', 'A run is going on. Stop it first.')
      if (s.scenario !== undefined && scenarios[s.scenario] === undefined) return no('no-such-scenario', `There is no scenario ${s.scenario}.`)
      if (existsSync(steer)) writeFileSync(join(folder, 'started'), '')
      // After the end of a run a new one may start.
      ;[time, clock, next, line, lines, failure, outputs, watched] = [0, 0, 0, '', 0, undefined, {}, null]
      links = { cable: { delivered: 0, in_flight: 0, lost: 0, sent: 0 } }
      ;({ out, speed } = s)
      end = s.duration_ns ?? scenarios[s.scenario]
      phase = s.paused ? 'paused' : 'running'
      before = Date.now()
      setImmediate(() => {
        if (mode === 'garbage') return process.stdout.write('Traceback (most recent call last):\n')
        if (mode === 'wrong-form') return tell({ state: { ...state(), phase: 'flying' } })
        if (mode === 'long-line') return process.stdout.write('x'.repeat(17 * 1024 * 1024))
        tell({ state: state() })
      })
      return { ok: started }
    },
    pause: () => { if (phase === 'running') phase = 'paused'; return { ok: state() } },
    resume: () => { if (phase === 'paused') { phase = 'running'; before = Date.now() } return { ok: state() } },
    stop: () => { if (phase === 'running' || phase === 'paused') finish(); return { ok: state() } },
    step: (how) => {
      if (phase !== 'paused') return no('not-paused', 'A step is possible only while the run is paused.')
      work(Math.min(end, how.instant ? happening(next).time : how.to_ns))
      return { ok: state() }
    },
    speed: (s) => { speed = s.speed; return { ok: state() } },
    state: () => ({ ok: state() }),
    watch_link: ({ link, limit }) => {
      if (link !== 'cable') return no('no-such-link', `There is no link ${link}.`)
      watched = { limit, sent: [], waiting: [], skipped: 0, told: 0 }
      if (mode === 'floods' && phase === 'running') { flooding = { n: 0 }; return { ok: { records: [] } } }
      setImmediate(() => { events.forEach(tell) })
      const records = []
      for (let i = next - 1; i >= 0 && records.length < 200; i--) { const { record } = happening(i); if (record) records.unshift(record) }
      return { ok: { records } }
    },
    unwatch_link: () => { watched = null; return { ok: {} } },
  }

  createInterface({ input: process.stdin }).on('line', (text) => {
    log(text)
    if (mode === 'silent') return
    if (text.length > 1024 * 1024) return send({ id: null, ...no('line-too-long', 'A line of more than 1 MiB is no call.') })
    let id = null
    let answer
    try {
      const read = JSON.parse(text)
      const [name] = Object.keys(read.call)
      id = read.id
      const isEarly = phase === 'ready' && !['hello', 'trust', 'start', 'state'].includes(name)
      answer = !Object.hasOwn(calls, name) ? no('not-readable', 'This call is not known.') : isEarly ? no('not-started', 'No run has started yet.') : calls[name](read.call[name])
    } catch {
      answer = no('not-readable', 'This line is not a call.')
    }
    send({ id, ...answer })
  }).on('close', () => { if (mode !== 'deaf') process.exit(0) })
}
