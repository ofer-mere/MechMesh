// Changes by a click: what may be sent, what a change is called, and which signs stand on the map.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { afterAll, afterEach, describe, expect, it } from 'vitest'
import type { Actions } from '../../src/shared/control.gen'
import type { Happening } from '../../src/shared/run'
import { engineCommand } from '../../src/shell/engine-client'
import { Offer } from '../../src/shell/offer'
import { newRunFolder, projectChanged } from '../../src/shell/run-folders'
import { Runs } from '../../src/shell/runs'
import { tell, withChanges, type Changes } from '../../src/window/faults/changes'
import { isKnown } from '../../src/window/faults/known'
import { marksOf } from '../../src/window/faults/marks'
import { fixtures } from '../fixtures'
import { samplesOf } from '../samples'

const [sample] = samplesOf('actions/actions', 'good').filter((s) => s.name.endsWith('three-things.json')).map((s) => s.value as Actions)
if (!sample) throw new Error('The sample three-things.json is missing')

describe('only what the engine offered can be sent', () => {
  const offer = new Offer(sample)
  it('gives the event as it was offered, with the value and the time that were typed', () => {
    expect(offer.eventFor({ event: { cut: 'can' } })).toEqual({ cut: 'can' })
    expect(offer.eventFor({ event: { cut: 'can' }, for: '2s' })).toEqual({ cut: 'can', for: '2s' })
    expect(offer.eventFor({ event: { set: 'can.disturbed' }, to: '5%', for: '2s' })).toEqual({ set: 'can.disturbed', to: '5%', for: '2s' })
  })
  it('refuses everything else', () => {
    const bad: unknown[] = [
      null, 'cut', [], {}, { event: null }, { event: [] }, { event: 'cut' },
      { event: { cut: 'power' } }, { event: { trust: 'secret' } }, { event: { cut: 'can', for: '2s' } }, { event: {} }, { event: { cut: ['can'] } },
      { event: { cut: 'can' }, trust: { ask: 'x' } }, { event: { cut: 'can' }, to: '5%' }, { event: { cut: 'can' }, for: 2 }, { event: { cut: 'can' }, for: '' },
      { event: { set: 'can.disturbed' } }, { event: { set: 'can.disturbed' }, to: ' ' }, { event: { set: 'can.disturbed' }, to: { text: '5%' } },
      { event: { set: 'can.disturbed' }, to: '5%\n{"id":9,"call":{"trust":{"ask":"x"}}}' }, { event: { set: 'can.disturbed' }, to: '5'.repeat(201) },
      { event: { restart: 'button' }, for: '2s' }, { event: { set: 'button.mode' }, to: 'soft', for: '2s' },
    ]
    for (const wish of bad) expect(() => offer.eventFor(wish), JSON.stringify(wish)).toThrow()
  })
})

describe('the run of the shell', () => {
  const APP = resolve(__dirname, '../..')
  const CACHE = resolve(APP, '../.cache/tmp')
  mkdirSync(CACHE, { recursive: true })
  const root = mkdtempSync(join(CACHE, 'faults-test-'))
  const open: Runs[] = []
  afterEach(async () => { await Promise.all(open.splice(0).map((r) => r.end())) })
  afterAll(() => { rmSync(root, { recursive: true, force: true }) })
  const runsOn = async (name: string, asked: () => void = () => undefined) => {
    const folder = join(root, name)
    cpSync(join(APP, 'tests/stand-in/examples/first-run'), folder, { recursive: true })
    writeFileSync(join(folder, 'scene.json'), JSON.stringify({ scenarios: { drive: 600e9 }, things: sample.things }))
    const runs = new Runs({
      command: (f) => engineCommand({ file: process.execPath, args: [join(APP, 'tests/stand-in/faults.mjs')], env: {} }, { env: process.env, beside: [] }, APP, f),
      trust: () => { asked(); return Promise.resolve(false) },
      out: () => newRunFolder(join(root, 'runs')),
      changed: projectChanged,
    })
    open.push(runs)
    await runs.opened(folder)
    return { runs, sent: () => (existsSync(join(folder, 'engine-calls.jsonl')) ? readFileSync(join(folder, 'engine-calls.jsonl'), 'utf8').trim().split('\n').map((l) => (JSON.parse(l) as { call: Record<string, unknown> }).call) : []) }
  }

  it('sends nothing before the engine has offered it, and nothing for an older run', async () => {
    const { runs, sent } = await runsOn('old runs')
    await expect(runs.actions(1)).rejects.toThrow()
    const first = await runs.start({ scenario: 'drive', speed: 1, paused: true })
    if (!first) throw new Error('no run')
    await expect(runs.act(first.run, { event: { cut: 'can' } })).rejects.toThrow('has not said yet')
    await runs.actions(first.run)
    expect(await runs.act(first.run, { event: { cut: 'can' } })).toHaveProperty('at_ns')
    const second = await runs.start({ scenario: 'drive', speed: 1, paused: true })
    if (!second) throw new Error('no run')
    await expect(runs.act(second.run, { event: { cut: 'can' } })).rejects.toThrow('has not said yet') // the offer of the first run is gone
    await runs.actions(second.run)
    for (const ask of [() => runs.act(first.run, { event: { cut: 'can' } }), () => runs.actions(first.run), () => runs.results(first.run)]) await expect(ask()).rejects.toThrow('another run')
    expect(sent().filter((c) => 'act' in c)).toEqual([{ act: { cut: 'can' } }])
    await expect(runs.results(second.run)).rejects.toThrow('No run has ended yet.')
  })
  it('refuses a scenario that the engine does not have, before anybody is asked for leave', async () => {
    let asked = 0
    const { runs, sent } = await runsOn('no scenario', () => { asked++ })
    await expect(runs.start({ scenario: 'dance', speed: 1, paused: true })).rejects.toThrow('There is no scenario dance.')
    expect(asked).toBe(0)
    expect(sent().map((c) => Object.keys(c)[0])).toEqual(['hello'])
  })
})

describe('changes in words', () => {
  const at = (time_ns: number, number: number, does: unknown, phase: unknown = 'do') => ({ time_ns, by: 'scenario', number, phase, does }) as Happening
  const loss = (text: string) => ({ link: { link: 'eth', change: { set: { key: 'loss', value: { decimal: text } } } } })
  it('has words for every change that the samples hold', () => {
    const all = samplesOf('recording/record-line', 'good').flatMap(({ value }) => (typeof value === 'object' && value !== null && 'event' in value ? [(value as { event: Happening }).event] : []))
    expect(all.length).toBeGreaterThan(5)
    for (const e of all) expect(tell(e.does).words, JSON.stringify(e.does)).toMatch(/^[^{}]{3,}$/)
  })
  it('keeps the newest of each property, and an undo brings back the one before', () => {
    const key = 'link:eth value loss'
    let c: Changes = withChanges(new Map(), [at(1, 0, loss('0.1')), at(2, 1, loss('0.5'))])
    expect(c.get(key)).toMatchObject({ at_ns: 2, words: 'loss set to 0.5' })
    c = withChanges(c, [at(3, 1, loss('0.1'), 'undo')])
    expect(c.get(key)).toMatchObject({ at_ns: 1, words: 'loss set to 0.1' })
    c = withChanges(c, [at(4, 0, loss('0'), 'undo')])
    expect(c.has(key)).toBe(false)
  })
})

describe('signs on the map', () => {
  const view = fixtures.find((f) => f.name === 'ground-robot')?.view
  if (!view) throw new Error('The fixture ground-robot is missing')
  const CLOSED = { assemblies: new Set<string>(), ports: new Set<string>() }
  const down = { delivered: 0, in_flight: 0, lost: 0, sent: 0, up: false }
  it('are there for what is down, without power, pulled out or changed, and not for the rest', () => {
    expect(marksOf(view, CLOSED, {}, [], new Map())).toEqual([])
    const changes = withChanges(new Map(), [{ time_ns: 2e9, by: 'hand', number: 1, phase: 'do', does: { port: { port: 'gps.uart', change: { plug: { inside: false } } } } }])
    const marks = marksOf(view, CLOSED, { links: { drive_can: down, lidar_eth: down, wifi_eth: { ...down, up: true } }, parts: { imu: { powered: false }, gps: { powered: true } } }, [{ part: 'lidar', time_ns: 1e9, what: 'crashed', text: '' }], changes)
    expect(marks.map((m) => `${m.at} ${m.id}: ${m.words}`).sort()).toEqual([
      'box link:drive_can: ✕ does not work now', 'box part:imu: ⏻ no power', 'box part:lidar: ✕ crashed at 1 s', 'line lidar_eth: ✕ does not work now', 'port gps.uart: ⏏ pulled out at 2 s',
    ])
    expect(marks.every((m) => m.isDown)).toBe(true)
  })
  it('a closed group counts what is down in it', () => {
    const team = fixtures.find((f) => f.name === 'team')?.view
    const inner = team?.parts.filter((p) => p.path.includes('/'))
    if (!team || !inner || inner.length < 2) throw new Error('The fixture team has no groups')
    const parts = Object.fromEntries(inner.slice(0, 2).map((p) => [p.path, { powered: false }]))
    const marks = marksOf(team, CLOSED, { parts }, [], new Map())
    expect(marks.length).toBeGreaterThan(0)
    expect(marks.every((m) => /^✕ \d+ inside do(es)? not work$/.test(m.words))).toBe(true)
  })
})

it('an action is known only if every word of its event is', () => {
  const action = (event: Record<string, string>) => ({ event, label: 'x', can_last: false })
  expect(sample.things.flatMap((t) => t.actions).every(isKnown)).toBe(true)
  for (const event of [{ heat: 'gps' }, { cut: 'can', slowly: 'yes' }, { cut: 'can', restore: 'can' }, { from: 'a' }]) expect(isKnown(action(event as unknown as Record<string, string>))).toBe(false)
})
