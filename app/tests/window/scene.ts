// What the tests of the top view, of changes by a click and of the report share: a project for tests/stand-in/faults.mjs.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Page } from '@playwright/test'
import type { Actions, Report } from '../../src/shared/control.gen'
import { APP, settled, start } from './open'

export interface Scene {
  scenarios?: Record<string, number>
  things?: Actions['things']
  bodies?: number
  about?: string
  events?: { at_ns: number; does: object; phase?: unknown }[]
  lives?: object[]
  links?: Record<string, object>
  state?: object
  skipped?: number
  /** No state says that a part is gone or that a plug is out. */
  silent?: boolean
  /** The first state comes before the answer to start. */
  early?: boolean
  report?: Partial<Report>
}

/** A report in which nothing stands but what has to. */
export const EMPTY: Report = {
  form: 'report-1', program: '0.0.1', project: { name: 'scene', files: { 'project.yaml': `sha256:${'0'.repeat(64)}` }, seed: '1' }, end_ns: 10e9, hosting: { processes: 'one', order: 'by-name' }, pc: { system: 'linux', processor: 'x86_64' }, real_time_ms: 12,
  realism: { parts: {}, links: {} }, stand_ins: [], tests: [], events: [], by_hand: [], links: {}, lives: [], notes: [], findings: [],
}

/** What can be done in the scene, in the words of actions-1. One action at the end is of a kind that no app knows yet. */
export const THINGS: Actions['things'] = [
  { on: { kind: 'link', path: 'drive_can' }, actions: [
    { event: { cut: 'drive_can' }, label: 'Cut the link', can_last: true },
    { event: { restore: 'drive_can' }, label: 'Repair the link', can_last: false },
    { event: { set: 'drive_can.disturbed' }, label: 'Disturb frames', can_last: true, value: { kind: 'share', least: '0%', most: '100%', usual: '0%' } },
  ] },
  { on: { kind: 'port', path: 'drive_left.can' }, actions: [{ event: { unplug: 'drive_left.can' }, label: 'Pull the plug', can_last: true }, { event: { plug_in: 'drive_left.can' }, label: 'Put the plug in', can_last: false }] },
  { on: { kind: 'part', path: 'drive_left' }, actions: [{ event: { power_off: 'drive_left' }, label: 'Switch off', can_last: true }, { event: { power_on: 'drive_left' }, label: 'Switch on', can_last: false }] },
  { on: { kind: 'part', path: 'gps' }, actions: [
    { event: { set: 'gps.mode' }, label: 'Mode', can_last: false, value: { kind: 'choice', choices: ['clear', 'jammed'] } },
    { event: { heat: 'gps', by: '<b>40</b>' }, label: 'Heat the part', can_last: true },
  ] },
]

/** A folder with the map of the fixture ground-robot, and the app on it. */
export async function play(name: string, scene: Scene, more: { answers?: object } = {}) {
  const root = resolve(APP, '../.cache/tmp/scene', name)
  rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  const folder = resolve(root, 'project')
  mkdirSync(folder, { recursive: true })
  writeFileSync(resolve(folder, 'project.yaml'), 'format: 1\n')
  writeFileSync(resolve(folder, 'stand-in.json'), JSON.stringify({ fixture: 'ground-robot' }))
  writeFileSync(resolve(folder, 'scene.json'), JSON.stringify(scene))
  if (more.answers) writeFileSync(resolve(folder, 'answers.json'), JSON.stringify(more.answers))
  const opened = await start(folder, { MECHMESH_BIN: resolve(APP, 'tests/stand-in/faults.mjs'), MECHMESH_USER_DATA: resolve(root, 'app-data') })
  await settled(opened.page)
  const file = resolve(folder, 'engine-calls.jsonl')
  /** The calls that reached the engine, by name. */
  const sent = (name: string) => (existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((l) => (JSON.parse(l) as { call: Record<string, unknown> }).call) : []).filter((c) => name in c).map((c) => c[name])
  return { ...opened, folder, sent }
}

export const press = (page: Page, name: string) => page.locator('.run-bar').getByRole('button', { name, exact: true }).click()
/** The words of the sign that stands beside a thing on the map. They are drawn by a rule, so no text of the page has them. */
export const signOf = (page: Page, selector: string, side: '::before' | '::after') =>
  page.locator(selector).first().evaluate((e, s) => { const c = getComputedStyle(e, s).content; return c === 'none' || c === 'normal' ? '' : c.replace(/^"|"$/g, '') }, side)
