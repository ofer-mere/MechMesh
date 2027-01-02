#!/usr/bin/env node
// A stand-in for `mechmesh engine` for the tests of the top view, of changes by a click and of the report page. It
// speaks the control interface of proto/control.schema.json with the forms actions-1 and report-1. Any other command goes to
// mechmesh.mjs; `view` of a folder that holds answers.json gives that file.
//
// It is no simulator. Its clock follows the real one, its bodies go round in circles, and a click changes one word of
// its state. A real engine says what really becomes of a link that is cut; this one only repeats what it was told.
//
// A file scene.json in the project folder says what it offers:
//   scenarios  name to length in nanoseconds
//   things     the things of actions-1; without it the call actions gets an error, as from an older program
//   bodies     how many bodies move; without it no body is told and start gives no paths
//   about      the sentence about the paths
//   events     what the scenario itself does: [{ at_ns, does, phase? }]
//   lives      parts that end: [{ part, time_ns, what, ... }]
//   state      members that are added to each state
//   silent     true: no state says that a part is gone or that a plug is out, whatever the news says
//   early      true: the first state comes before the answer to start
//   skipped    a number that the first message `happened` says it left out
//   report     the report-1 that is given after the end; lines of events by hand are added to it. Without it: an error
// Every line that it is sent goes to engine-calls.jsonl beside it.
import { appendFileSync, existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

const [command, ...rest] = process.argv.slice(2)
const target = rest.at(-1) ?? ''
if (command === 'engine') engine(target)
else if (command === 'view' && existsSync(join(target, 'answers.json'))) process.stdout.write(readFileSync(join(target, 'answers.json')))
else await import('./mechmesh.mjs')

function engine(folder) {
  const scene = { scenarios: { drive: 600e9 }, about: 'The bodies follow written paths. They do not react to the drives.', events: [], lives: [], state: {}, skipped: 0, ...JSON.parse(readFileSync(join(folder, 'scene.json'), 'utf8')) }
  const send = (x) => process.stdout.write(JSON.stringify(x) + '\n')
  process.stdout.on('error', () => process.exit(0))
  const no = (code, text) => ({ error: { code, text } })

  let phase = 'ready'
  let time = 0
  let end
  let speed = 1
  let links = {}
  let parts = {}
  const unplugged = new Set()
  let waiting = [] // what the scenario and the undoing of events still have to do, by time
  let lives = []
  let number = 0
  let byHand = []
  let skipped = scene.skipped

  const place = (i, t) => {
    const turn = (t / 1e9) * 20 + i * 7 // degrees
    const r = 5 + (i % 20) * 2
    return [r * Math.cos((turn * Math.PI) / 180) + Math.floor(i / 20) * 3, r * Math.sin((turn * Math.PI) / 180), i % 3, ((turn + 90) % 360)]
  }
  const names = Array.from({ length: scene.bodies ?? 0 }, (_, i) => (i === 0 ? 'robot' : `robot${i + 1}`))
  const each = (f) => Object.fromEntries(names.map((n, i) => [n, f(i)]))
  const state = () => ({
    project: {}, phase, time_ns: time, ...(end === undefined ? {} : { end_ns: end }), speed, real_speed: phase === 'running' ? 1 : 0, links, parts: scene.silent ? {} : parts, ...(unplugged.size > 0 && !scene.silent ? { unplugged: [...unplugged].sort() } : {}),
    ...(names.length > 0 && phase !== 'ready' ? { bodies: each((i) => place(i, time)) } : {}), outputs: {},
    ...(phase === 'ended' ? { verdict: time === end ? 'passed' : 'stopped' } : {}), ...scene.state,
  })

  /** Changes the state by one change in the form of `happened`. */
  function become(does) {
    if (does.link?.change === 'cut' || does.link?.change === 'restore') links[does.link.link] = { ...link(does.link.link), up: does.link.change === 'restore' }
    if (does.power?.on === false) parts[does.power.part] = { powered: false }
    if (does.restart || (does.power?.on && parts[does.power.part]?.powered === false)) delete parts[(does.restart ?? does.power).part]
    const plug = does.port?.change.plug ? { port: does.port.port, ...does.port.change.plug } : does.link?.change.plug
    if (plug) unplugged[plug.inside ? 'delete' : 'add'](plug.port)
  }
  const link = (name) => links[name] ?? { delivered: 0, in_flight: 0, lost: 0, sent: 0 }

  function work(to) {
    time = Math.min(to, end)
    const due = waiting.filter((w) => w.at_ns <= time)
    waiting = waiting.filter((w) => w.at_ns > time)
    if (due.length > 0) { send({ event: { happened: { events: due.map(({ at_ns, by = 'scenario', number: n, phase: p = 'do', does }) => ({ time_ns: at_ns, by, number: n ?? number++, phase: p, does })), skipped } } }); skipped = 0 }
    const ended = lives.filter((l) => l.time_ns <= time)
    lives = lives.filter((l) => l.time_ns > time)
    // By their moments, and in one instant changes come before a part that ends.
    for (const x of [...due.map((w) => ({ at: w.at_ns, does: w.does })), ...ended.map((l) => ({ at: l.time_ns, l }))].sort((a, b) => a.at - b.at)) {
      if (x.does) become(x.does)
      else if (parts[x.l.part]?.powered !== false) parts[x.l.part] = { powered: true, gone: { what: x.l.what, time_ns: x.l.time_ns } }
    }
    for (const l of ended) send({ event: { life: l } })
    if (time === end) phase = 'ended'
    send({ event: { state: state() } })
  }
  let before = Date.now()
  setInterval(() => {
    const now = Date.now()
    if (phase === 'running') work(speed === 'max' ? end : Math.floor(time + (now - before) * 1e6 * speed))
    before = now
  }, 100)

  const lengthOf = (text) => { const m = /^(\d+)(ms|s)$/.exec(text); return m && Number(m[1]) * (m[2] === 's' ? 1e9 : 1e6) }
  /** A written event as the change it makes, and as the change that undoes it. */
  function read(event) {
    const { to, for: lasts, ...verb } = event
    const [[word, on]] = Object.entries(verb)
    if (word === 'cut') return links[on]?.up === false ? `The link ${on} is cut already.` : [{ link: { link: on, change: 'cut' } }, { link: { link: on, change: 'restore' } }]
    if (word === 'restore') return [{ link: { link: on, change: 'restore' } }]
    if (word === 'power_off' || word === 'power_on') return [{ power: { part: on, on: word === 'power_on' } }, { power: { part: on, on: word !== 'power_on' } }]
    if (word === 'restart') return [{ restart: { part: on } }]
    if (word === 'unplug' || word === 'plug_in') return [{ port: { port: on, change: { plug: { inside: word === 'plug_in' } } } }, { port: { port: on, change: { plug: { inside: word !== 'plug_in' } } } }]
    const dot = on.lastIndexOf('.')
    const share = /^(-?\d+)%$/.exec(to)
    if (share && (share[1] < 0 || share[1] > 100)) return `${to} is no share <b>from 0% to 100%</b>.`
    const change = { key: on.slice(dot + 1), value: share ? { decimal: String(share[1] / 100) } : { text: to } }
    const [name, kind] = [on.slice(0, dot), scene.things.find((t) => t.actions.some((a) => a.event.set === on)).on.kind]
    const does = kind === 'link' ? { link: { link: name, change: { set: change } } } : kind === 'port' ? { port: { port: name, change: { value: change } } } : { part: { part: name, change: { setting: change } } }
    return [does, does]
  }

  const calls = {
    hello: () => ({ ok: { program: '0.0.0-stand-in', control: 0, project: 'scene', scenarios: Object.entries(scene.scenarios).map(([name, duration_ns]) => ({ name, duration_ns })), trust: { state: 'not-needed', folder, starts: [] } } }),
    start: (s) => {
      ;[time, links, parts, lives, number, byHand] = [0, structuredClone(scene.links ?? {}), {}, scene.lives, 0, []]
      unplugged.clear()
      waiting = scene.events.map((e) => ({ ...e, number: number++ }))
      end = s.duration_ns ?? scene.scenarios[s.scenario]
      speed = s.speed
      phase = s.paused ? 'paused' : 'running'
      before = Date.now()
      if (scene.early) send({ event: { state: state() } })
      else setImmediate(() => send({ event: { state: state() } }))
      if (names.length === 0) return { ok: {} }
      return { ok: { paths: each((i) => Array.from({ length: 1000 }, (_, k) => place(i, k * 18e6))), about_paths: scene.about } }
    },
    pause: () => { phase = 'paused'; return { ok: state() } },
    resume: () => { phase = 'running'; return { ok: state() } },
    step: () => { work(time + 1e6); return { ok: state() } },
    speed: (s) => { speed = s.speed; return { ok: state() } },
    state: () => ({ ok: state() }),
    stop: () => { phase = 'ended'; setImmediate(() => send({ event: { state: state() } })); return { ok: state() } },
    watch_link: () => ({ ok: { records: [] } }),
    unwatch_link: () => ({ ok: {} }),
    actions: () => (scene.things ? { ok: { form: 'actions-1', things: scene.things } } : no('not-readable', 'This call is not known.')),
    act: (event) => {
      if (phase === 'ended') return no('cannot-act', 'The run has ended.')
      const lasts = event.for === undefined ? null : lengthOf(event.for)
      if (event.for !== undefined && lasts === null) return no('cannot-act', `"${event.for}" is not a time.`)
      const does = read(event)
      if (typeof does === 'string') return no('cannot-act', does)
      const at_ns = time + 1
      const n = number++
      waiting.push({ at_ns, by: 'hand', number: n, does: does[0] })
      if (lasts !== null) waiting.push({ at_ns: at_ns + lasts, by: 'hand', number: n, phase: 'undo', does: does[1] })
      byHand.push(`- { at: ${at_ns}ns, ${Object.entries(event).map(([k, v]) => `${k}: ${v}`).join(', ')} }`)
      if (phase === 'paused') setImmediate(() => work(at_ns))
      return { ok: { at_ns } }
    },
    report: () => (phase !== 'ended' ? no('no-report', 'No run has ended yet.') : scene.report ? { ok: { ...scene.report, by_hand: [...scene.report.by_hand, ...byHand] } } : no('not-readable', 'This call is not known.')),
  }
  createInterface({ input: process.stdin }).on('line', (text) => {
    appendFileSync(join(folder, 'engine-calls.jsonl'), text + '\n')
    const { id, call } = JSON.parse(text)
    const [[name, own]] = Object.entries(call)
    send({ id, ...(Object.hasOwn(calls, name) ? calls[name](own) : no('not-readable', 'This call is not known.')) })
  }).on('close', () => process.exit(0))
}
