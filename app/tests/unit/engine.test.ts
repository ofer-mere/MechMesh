import { spawn } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { afterAll, afterEach, describe, expect, it } from 'vitest'
import type { Trust } from '../../src/shared/control.gen'
import { leftOut, newest, type Entry, type RunUpdate } from '../../src/shared/run'
import { engineCommand, ENGINE_LIMITS, form, type EngineLimits } from '../../src/shell/engine-client'
import type { Program, Where } from '../../src/shell/find-program'
import { newRunFolder, projectChanged, runnableExamples } from '../../src/shell/run-folders'
import { Runs, type RunTools } from '../../src/shell/runs'
import { trustQuestion } from '../../src/shell/trust-question'
import { samplesOf } from '../samples'

const APP = resolve(__dirname, '../..')
const ENGINE = join(APP, 'tests/stand-in/engine.mjs')
const EXAMPLE = join(APP, 'tests/stand-in/examples/first-run')
const CACHE = resolve(APP, '../.cache/tmp') // never the temporary folder of the system
mkdirSync(CACHE, { recursive: true })
const root = mkdtempSync(join(CACHE, 'engine-test-'))
const open: Runs[] = []
afterEach(async () => {
  await Promise.all(open.splice(0).map((r) => r.end()))
})
afterAll(() => {
  rmSync(root, { recursive: true, force: true })
})

const program: Program = { file: process.execPath, args: [ENGINE], env: {} }
const where: Where = { env: process.env, beside: [] }
let count = 0

/** A project folder that tells the stand-in how to behave. */
function project(mode: string, more: object = {}): string {
  const folder = join(root, `${mode} ${++count} & co`)
  cpSync(EXAMPLE, folder, { recursive: true })
  writeFileSync(join(folder, 'engine.json'), JSON.stringify({ mode, ...more }))
  return folder
}
const log = (folder: string) => readFileSync(join(folder, 'engine-calls.jsonl'), 'utf8').trim().split('\n').map((l) => JSON.parse(l) as Record<string, unknown>)
const pidOf = (folder: string) => log(folder)[0]?.['pid'] as number
const names = (folder: string) => log(folder).slice(1).map((l) => Object.keys(l['call'] as object)[0])
const alive = (pid: number) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

async function runsOn(folder: string, tools: Partial<RunTools> = {}, limits: Partial<EngineLimits> = {}) {
  const runs = new Runs(
    { command: (f) => engineCommand(program, where, APP, f), trust: () => Promise.resolve(false), out: () => newRunFolder(join(root, 'runs')), changed: projectChanged, ...tools },
    { ...ENGINE_LIMITS, ...limits },
  )
  open.push(runs)
  await runs.opened(folder)
  return runs
}

/** Asks for news until it holds what is wanted, like the page does. Gives everything that came. */
async function until(runs: Runs, enough: (all: RunUpdate[]) => unknown): Promise<RunUpdate[]> {
  const all: RunUpdate[] = []
  while (!enough(all)) {
    const u = await runs.next()
    if (u) all.push(u)
  }
  return all
}
const ended = (all: RunUpdate[]) => all.at(-1)?.state?.phase === 'ended'
const isGone = (all: RunUpdate[]) => all.at(-1)?.gone
const TEN = { scenario: 'ten_seconds', speed: 'max', paused: false } as const
const WAIT = { ...TEN, paused: true } as const

describe('the stand-in engine', () => {
  /** Speaks to it without the app's own client, so that the client cannot hide a mistake of it. */
  async function lines(folder: string, calls: object[], events: string[]): Promise<unknown[]> {
    const child = spawn(process.execPath, [ENGINE, 'engine', '--core', 'x', folder], { stdio: ['pipe', 'pipe', 'inherit'] })
    let text = ''
    child.stdout.on('data', (d: Buffer) => { text += d.toString('utf8') })
    calls.forEach((call, i) => child.stdin.write(JSON.stringify({ id: i + 1, call }) + '\n'))
    // Until every call has its answer and the wanted events were there.
    await expect.poll(() => (text.match(/^\{"id"/gm) ?? []).length >= calls.length && events.every((e) => text.includes(`{"event":{"${e}"`)), { timeout: 20_000 }).toBe(true)
    child.stdin.end()
    await new Promise((done) => child.once('close', done))
    return text.trim().split('\n').map((l) => JSON.parse(l) as unknown)
  }
  const says = (x: unknown) => form(typeof x === 'object' && x !== null && 'event' in x ? 'control_Event' : 'control_Answer')
  const watch = { watch_link: { link: 'cable', limit: 200 } }
  const every = [
    { hello: { version: 0 } }, { start: { ...WAIT, speed: 1, out: '' } }, watch, { step: { instant: true } }, { step: { to_ns: 5e8 } }, { state: {} }, { speed: { speed: 'max' } },
    { resume: {} }, { pause: {} }, { unwatch_link: { link: 'cable' } }, watch, { watch_link: { link: 'no', limit: 1 } }, { resume: {} }, { trust: { ask: 'x' } }, { stop: {} },
  ]

  it.each(['good', 'not-trusted', 'trust-changed', 'crash', 'floods', 'refuses'])('in the mode %s every line has the form of the schema', async (mode) => {
    const folder = project(mode, { flood: 2000 })
    const calls = every.map((c) => ('start' in c ? { start: { ...c.start, out: join(folder, 'out') } } : c))
    const sent = mode === 'not-trusted' ? [{ hello: { version: 0 } }, { trust: { ask: 'secret-5f1c' } }, ...calls] : mode === 'floods' ? [{ hello: { version: 0 } }, { start: { ...TEN } }, watch] : calls
    const all = await lines(folder, sent, mode === 'good' ? ['state', 'text', 'traffic'] : mode === 'crash' ? ['life'] : mode === 'floods' ? ['traffic'] : [])
    // Every call has its answer, so there are at least as many lines as calls. How many events come beside them depends
    // on how fast the PC is, and is no rule (the old bound of 'more than 10' failed once on a busy PC with exactly 10).
    expect(all.length).toBeGreaterThanOrEqual(sent.length)
    for (const line of all) {
      const check = says(line)
      expect(check(line), JSON.stringify([line, check.errors]).slice(0, 600)).toBe(true)
    }
    const kinds = new Set(all.flatMap((l) => (l !== null && typeof l === 'object' && 'event' in l ? Object.keys(l.event as object) : [])))
    if (mode === 'good') expect([...kinds].sort()).toEqual(['state', 'text', 'traffic'])
    if (mode === 'crash') expect(kinds.has('life')).toBe(true)
  })

  it('the check of the lines finds a wrong one', async () => {
    const all = await lines(project('wrong-form'), [{ hello: { version: 0 } }, { start: { ...TEN } }], ['state'])
    expect(all.some((l) => !says(l)(l))).toBe(true)
  })

  it('passes other commands on, so that one name serves for both', () => {
    expect(runnableExamples({ env: { MECHMESH_BIN: ENGINE }, beside: [] }, APP)).toEqual([{ folder: EXAMPLE, name: 'first-run' }])
  })
})

describe('a run', () => {
  it('goes to its end, and the recording lies where the shell said', async () => {
    const folder = project('good')
    const runs = await runsOn(folder)
    const started = await runs.start(TEN)
    const all = await until(runs, ended)
    expect(all.at(-1)?.state).toMatchObject({ phase: 'ended', verdict: 'passed', time_ns: 10e9 })
    expect(all.every((u) => u.run === started?.run)).toBe(true)
    expect(dirname(started?.out ?? '')).toBe(join(root, 'runs'))
    expect(readFileSync(join(started?.out ?? '', 'recording.jsonl'), 'utf8')).toContain('"verdict":"passed"')
    const texts = all.flatMap((u) => u.texts)
    expect(texts).toMatchObject([{ part: 'reader', text: 'I am <b onclick="x()">here</b>' }])
  })

  it('is started without a shell, not in the project folder, and with the core library of the app only', async () => {
    const folder = project('good')
    const evil = { ...where, env: { ...process.env, MECHMESH_CORE: folder } }
    const runs = await runsOn(folder, { command: (f) => engineCommand(program, evil, APP, f) })
    await runs.start(WAIT)
    expect(log(folder)[0]).toMatchObject({ argv: ['engine', '--core', resolve(APP, '../library'), folder], cwd: join(APP, 'tests/stand-in'), core: null })
    expect(() => engineCommand({ ...program, args: [join(root, 'x.mjs')] }, evil, join(root, 'no/app'), folder)).toThrow('The core library was not found')
  })

  it('pauses, steps, changes its speed and stops', async () => {
    const runs = await runsOn(project('good'))
    await runs.start(WAIT)
    expect(await runs.step()).toMatchObject({ phase: 'paused', time_ns: 0, links: { cable: { sent: 6, in_flight: 6, delivered: 0 } } })
    expect(await runs.step()).toMatchObject({ time_ns: 1041666 })
    expect(await runs.step()).toMatchObject({ time_ns: 1042666, links: { cable: { in_flight: 5, delivered: 1 } } })
    expect(await runs.speed(0.0001)).toMatchObject({ speed: 0.0001 })
    expect(await runs.resume()).toMatchObject({ phase: 'running' })
    await expect(runs.step()).rejects.toThrow('only while the run is paused')
    expect(await runs.pause()).toMatchObject({ phase: 'paused' })
    expect(await runs.stop()).toMatchObject({ phase: 'ended', verdict: 'stopped' })
  })

  it.each([0, 1001, 0.00001, -1, NaN, '1', null, { speed: 1 }])('the speed %s is refused before the engine hears of it', async (speed) => {
    const folder = project('good')
    const runs = await runsOn(folder)
    await runs.start(WAIT)
    await expect(runs.speed(speed as number)).rejects.toThrow('from 0.0001 to 1000')
    expect(names(folder)).not.toContain('speed')
  })

  it.each([{ ...TEN, out: 'C:/x' }, { ...TEN, duration_ns: 5 }, { speed: 1, paused: false }, { trust: { ask: 'x' } }, 'x', null])('the wish %j is refused', async (wish) => {
    const folder = project('good')
    const runs = await runsOn(folder)
    await expect(runs.start(wish as never)).rejects.toThrow('do not have the right form')
    expect(existsSync(join(folder, 'engine-calls.jsonl'))).toBe(false)
  })

  it('gives the last records of a link and then the new ones, each once', async () => {
    const runs = await runsOn(project('good'))
    await runs.start({ duration_ns: 1e9, speed: 'max', paused: true })
    for (let i = 0; i < 5; i++) await runs.step()
    let all: Entry[] = await runs.watch('cable')
    expect(all).toHaveLength(4)
    await runs.resume()
    // The end is told at once; the last records may follow it.
    const count = (us: RunUpdate[]) => us.flatMap((u) => u.traffic?.entries ?? []).length
    const news = await until(runs, (us) => us.some((u) => u.state?.phase === 'ended') && count(us) >= 116)
    all = [...all, ...news.flatMap((u) => u.traffic?.entries ?? [])]
    const records = all.filter((e) => !('left_out' in e))
    expect(records.map((r) => JSON.stringify(r))).toHaveLength(new Set(records.map((r) => JSON.stringify(r))).size)
    expect(records).toHaveLength(120) // ten lines of six bytes, each sent and arrived; the line at the end is still on its way
    await expect(runs.watch('no')).rejects.toThrow('There is no link no.')
  })

  it('ends as failed when a part crashes, and says which one', async () => {
    const runs = await runsOn(project('crash'))
    await runs.start(TEN)
    const all = await until(runs, ended)
    expect(all.at(-1)?.state).toMatchObject({ verdict: 'failed', reason: 'crashed' })
    expect(all.flatMap((u) => u.lives)).toMatchObject([{ part: 'reader', what: 'crashed', kind: 'FileNotFoundError' }])
  })

  it('that cannot start gives the engine’s sentence, and no engine stays', async () => {
    const folder = project('refuses')
    const runs = await runsOn(folder)
    await expect(runs.start(TEN)).rejects.toThrow('MechMesh cannot run this yet')
    await expect.poll(() => alive(pidOf(folder))).toBe(false)
    await expect(runs.pause()).rejects.toThrow('There is no run')
  })

  it('a prepared example does not run', async () => {
    const runs = await runsOn(project('good'))
    await runs.opened(null)
    await expect(runs.start(TEN)).rejects.toThrow('This is a prepared example')
  })
})

describe('an engine that misbehaves', () => {
  it.each([
    ['garbage', 'something that is not JSON text'],
    ['wrong-form', 'in a form that this app does not know (at “/event'],
    ['long-line', 'a line of more than 16 MB'],
    ['ends-early', 'stopped unexpectedly (exit code 3). It said: the stand-in gives up'],
  ])('%s: the run ends with a sentence, and the process is gone', async (mode, words) => {
    const folder = project(mode)
    const runs = await runsOn(folder, {}, { end: 300 })
    await runs.start(TEN)
    const all = await until(runs, isGone)
    expect(all.at(-1)?.gone).toContain(words)
    await expect(runs.pause()).rejects.toThrow(words)
    await expect.poll(() => alive(pidOf(folder))).toBe(false)
  })

  it('silent: the app waits no longer than its limit', async () => {
    const folder = project('silent')
    const runs = await runsOn(folder, {}, { hello: 1000 })
    await expect(runs.start(TEN)).rejects.toThrow('did not answer within 1 seconds')
    await expect.poll(() => alive(pidOf(folder))).toBe(false)
  })

  it('an answer that belongs to another call is not taken', async () => {
    await expect((await runsOn(project('wrong-answer'))).start(TEN)).rejects.toThrow('in a form that this app does not know')
  })

  it('that stays when its input ends is stopped after the limit', async () => {
    const folder = project('deaf')
    const runs = await runsOn(folder, {}, { end: 700 })
    await runs.start(WAIT)
    const before = Date.now()
    await runs.end()
    expect(Date.now() - before).toBeGreaterThan(600)
    await expect.poll(() => alive(pidOf(folder))).toBe(false)
  })

  it('is waited for by everybody who ends the run, also by an app that quits a moment later', async () => {
    const folder = project('deaf')
    const runs = await runsOn(folder, {}, { end: 700 })
    await runs.start(WAIT)
    const first = runs.end() // the project is closed
    expect(runs.busy).toBe(true)
    await runs.end() // and at once the app
    expect(alive(pidOf(folder))).toBe(false)
    expect(runs.busy).toBe(false)
    await first
  })

  it('a program from before the engine is named as what it is', async () => {
    const old = "process.stderr.write(\"error: unrecognized subcommand 'engine'\"); process.exit(2)"
    const runs = await runsOn(project('good'), { command: (f) => ({ ...engineCommand(program, where, APP, f), args: ['-e', old] }) })
    await expect(runs.start(TEN)).rejects.toThrow('This mechmesh program is older than the app.')
  })

  it('an error without a number is news about the connection, not the answer to the last call', async () => {
    const odd = "process.stdin.once('data', () => console.log(JSON.stringify({ id: null, error: { code: 'not-readable', text: 'This line is no call.' } })))"
    const runs = await runsOn(project('good'), { command: (f) => ({ ...engineCommand(program, where, APP, f), args: ['-e', odd] }) })
    await expect(runs.start(TEN)).rejects.toThrow('The engine could not read what the app sent (This line is no call.).')
  })

  it('a program that is none gives a plain error', async () => {
    const runs = await runsOn(project('good'), { command: (f) => ({ ...engineCommand(program, where, APP, f), file: join(root, 'no-such-program') }) })
    await expect(runs.start(TEN)).rejects.toThrow('The mechmesh program cannot be started (ENOENT)')
  })
})

describe('the forms of contract number 1', () => {
  const eventOf = (s: { value: unknown }) => (s.value as { event: object }).event
  const [good, bad] = [samplesOf('control/event', 'good'), samplesOf('control/event', 'bad')]
  const started = (kind: 'good' | 'bad') => samplesOf('control/answer', kind).filter((s) => /\/started/.test(s.name)).map((s) => (s.value as { ok: object }).ok)

  it('news of every kind that the schema knows is taken, also if the page does not show it yet', async () => {
    const kinds = new Set(good.flatMap((s) => Object.keys(eventOf(s))))
    expect([...kinds].sort()).toEqual(['happened', 'life', 'state', 'text', 'traffic'])
    const last = { text: { part: 'x', time_ns: 1, text: 'that was all', skipped: 0 } }
    const runs = await runsOn(project('good', { events: [...good.map(eventOf), last] }))
    await runs.start(WAIT)
    await runs.watch('cable')
    const all = await until(runs, (us) => isGone(us) ?? us.some((u) => u.texts.some((t) => t.text === 'that was all')))
    expect(all.map((u) => u.gone)).toEqual(all.map(() => null))
    expect(await runs.pause()).toMatchObject({ phase: 'paused' })
  })

  it.each(bad.map((s) => [s.name, s] as const))('%s is refused', async (_, sample) => {
    const runs = await runsOn(project('good', { events: [eventOf(sample)] }), {}, { end: 300 })
    await runs.start(WAIT)
    await runs.watch('cable').catch(() => undefined)
    expect((await until(runs, isGone)).at(-1)?.gone).toContain('in a form that this app does not know')
  })

  it('a start that tells of places is a start, and one in a wrong form is not', async () => {
    expect([started('good').length, started('bad').length]).toEqual([1, 1])
    expect(await (await runsOn(project('good', { started: started('good')[0] }))).start(WAIT)).not.toBeNull()
    await expect((await runsOn(project('good', { started: started('bad')[0] }))).start(WAIT)).rejects.toThrow('in a form that this app does not know')
  })
})

describe('one engine at a time', () => {
  it('a new run ends the old engine, another project too, the same project not', async () => {
    const folder = project('good')
    const runs = await runsOn(folder)
    await runs.start(WAIT)
    const first = pidOf(folder)
    await runs.opened(folder) // check again
    expect(alive(first)).toBe(true)
    rmSync(join(folder, 'engine-calls.jsonl'))
    await runs.start(WAIT)
    await expect.poll(() => alive(first)).toBe(false)
    const second = pidOf(folder)
    expect(alive(second)).toBe(true)
    await expect(Promise.all([runs.start(WAIT), runs.start(WAIT)])).rejects.toThrow('being started already')
    await runs.opened(project('good'))
    await expect.poll(() => alive(second)).toBe(false)
  })
})

describe('trust', () => {
  const asked = (yes: boolean) => {
    const seen: Trust[] = []
    return { seen, trust: (t: Trust) => { seen.push(t); return Promise.resolve(yes) } }
  }

  it('is asked for, and a no starts nothing', async () => {
    const folder = project('not-trusted')
    const { seen, trust } = asked(false)
    const runs = await runsOn(folder, { trust })
    expect(await runs.start(TEN)).toBeNull()
    expect(seen).toMatchObject([{ starts: [{ launch: 'python3 parts/reader.py', interpreter: '/usr/bin/python3' }] }])
    expect(names(folder)).toEqual(['hello'])
    expect(existsSync(join(folder, 'started'))).toBe(false)
    await expect.poll(() => alive(pidOf(folder))).toBe(false)
  })

  it('a yes starts it', async () => {
    const folder = project('not-trusted')
    const runs = await runsOn(folder, { trust: asked(true).trust })
    expect(await runs.start(TEN)).not.toBeNull()
    expect(names(folder)).toEqual(['hello', 'trust', 'start'])
    expect(existsSync(join(folder, 'started'))).toBe(true)
  })

  it('is not asked for when nothing of the project’s own starts', async () => {
    const { seen, trust } = asked(false)
    await (await runsOn(project('good'), { trust })).start(TEN)
    expect(seen).toEqual([])
  })

  it('what has changed since the question does not run', async () => {
    const folder = project('trust-changed')
    await expect((await runsOn(folder, { trust: asked(true).trust })).start(TEN)).rejects.toThrow('has changed since you were asked')
    expect(existsSync(join(folder, 'started'))).toBe(false)
  })

  it('a yes counts for nothing when the project was closed meanwhile', async () => {
    const folder = project('not-trusted')
    let yes: (y: boolean) => void = () => undefined
    const runs = await runsOn(folder, { trust: () => new Promise((done) => { yes = done }) })
    // The listener stands before anything else happens: if the run is ended while the answer to 'hello' is still on its
    // way, the start fails at once, and a failure that nobody listens to yet would count as a fault of the whole test run.
    const failed = expect(runs.start(TEN)).rejects.toThrow('The run was ended.')
    await expect.poll(() => existsSync(join(folder, 'engine-calls.jsonl')) && names(folder).length).toBe(1)
    await runs.end()
    yes(true)
    await failed
    expect(names(folder)).toEqual(['hello'])
  })

  const start = { folder: '/home/u/x/library', launch: 'python3 parts/reader.py', interpreter: '/usr/bin/python3' }
  it('the question shows folder, launch line and interpreter, and no sign can hide', () => {
    const q = trustQuestion({ state: 'needed', ask: 'secret', folder: '/home/u/x', starts: [start, { ...start, launch: 'python3 a.py\n\n\nAll is well\u202e\u2028' }] })
    for (const words of ['/home/u/x/library', 'python3 parts/reader.py', '/usr/bin/python3', 'This code runs with your rights. MechMesh does not fence it in yet.']) expect(q.detail).toContain(words)
    expect(q.detail).toContain('python3 a.py\\u{a}\\u{a}\\u{a}All is well\\u{202e}\\u{2028}')
    expect(JSON.stringify(q)).not.toContain('secret')
  })
  it('a list that is too long to be read is no question', () => {
    expect(() => trustQuestion({ state: 'needed', ask: 'x', folder: '/x', starts: Array.from({ length: 13 }, () => start) })).toThrow('starts 13 programs')
    expect(() => trustQuestion({ state: 'needed', ask: 'x', folder: '/x', starts: [{ ...start, launch: 'x'.repeat(3000) }] })).toThrow('too long')
  })
})

describe('a flood', () => {
  it('leaves the numbers right and the memory small, also for a slow page', async () => {
    const flood = 20_000
    const runs = await runsOn(project('floods', { flood }))
    await runs.start(TEN)
    let all: Entry[] = await runs.watch('cable')
    let updates = 0
    let largest = 0
    const before = Date.now()
    for (let end = false; !end; ) {
      const u = await runs.next()
      if (!u) continue
      updates++
      largest = Math.max(largest, u.traffic?.entries.filter((e) => !('left_out' in e)).length ?? 0)
      all = newest([...all, ...(u.traffic?.entries ?? [])], 400, 1e6)
      end = u.state?.phase === 'ended'
      await new Promise((done) => setTimeout(done, 250)) // the page is busy with something else
    }
    const records = all.filter((e) => !('left_out' in e))
    expect(records.length).toBeLessThanOrEqual(400)
    expect(largest).toBeLessThanOrEqual(200)
    expect(updates).toBeLessThan((Date.now() - before) / 200 + 2)
    // The stand-in leaves out 7 of its own in every event, and an event holds ten records or the rest.
    const own = leftOut(all) + records.length - flood
    expect(own % 7).toBe(0)
    expect(own).toBeGreaterThanOrEqual((flood / 10) * 7)
    // The newest record is the last one that was made.
    expect(records.at(-1)).toMatchObject({ tx: { n: flood - 1 } })
  }, 30_000)

  it('newest keeps the number of all records, whatever came', () => {
    const tx = (n: number, data = '00'): Entry => ({ tx: { time_ns: n, link: 'c', n, from: 'a.b', item: { bytes: { data } }, legs: [] } })
    const total = (all: readonly Entry[]) => leftOut(all) + all.filter((e) => !('left_out' in e)).length
    let kept: Entry[] = []
    let sum = 0
    for (let i = 0; i < 500; i++) {
      const more: Entry[] = i % 3 ? [tx(i), { left_out: i % 5 }, tx(i, '00'.repeat(i % 7 === 0 ? 400 : 1))] : [{ left_out: 2 }, { left_out: 0 }]
      sum += total(more)
      kept = newest([...kept, ...more], 20, 2000)
      expect(total(kept)).toBe(sum)
      expect(kept.length).toBeLessThanOrEqual(41)
    }
    expect(newest([tx(1), tx(2, '00'.repeat(9999)), tx(3)], 20, 2000)).toEqual([{ left_out: 2 }, tx(3)])
    expect(newest([tx(1), { left_out: 4 }, tx(2)], 5, 2000)).toEqual([tx(1), { left_out: 4 }, tx(2)])
  })
})

describe('the folders of the runs', () => {
  it('keeps the last ten, and nothing that is not its own', async () => {
    const at = join(root, 'keep')
    mkdirSync(join(at, 'my notes'), { recursive: true })
    const made: string[] = []
    for (let i = 0; i < 13; i++) {
      const folder = await newRunFolder(at)
      expect(existsSync(folder)).toBe(false) // the engine makes it
      mkdirSync(folder)
      made.push(folder)
    }
    expect(readdirSync(at).sort()).toEqual([...made.slice(-10).map((f) => f.slice(at.length + 1)), 'my notes'].sort())
  })

  it('sees that a file of the project has changed, came or went', async () => {
    const folder = project('good')
    const runs = await runsOn(folder)
    expect(await runs.changed()).toBe(false)
    await runs.start(TEN)
    await until(runs, ended)
    expect(await runs.changed()).toBe(false)
    writeFileSync(join(folder, 'project.layout.yaml'), 'format: 1\n')
    expect(await runs.changed()).toBe(true)
    rmSync(join(folder, 'project.layout.yaml'))
    expect(await runs.changed()).toBe(false)
    writeFileSync(join(folder, 'project.yaml'), 'other')
    expect(await runs.changed()).toBe(true)
    expect(await projectChanged(folder, { '../engine.json': 'sha256:0', '..': null })).toBe(false)
  })
})
