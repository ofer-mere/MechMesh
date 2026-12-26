import { readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import type { Findings } from '../src/shared/findings.gen'
import type { Part, SystemView } from '../src/shared/system-view.gen'

export const FIXTURES = resolve(__dirname, '../fixtures')
export const read = (...path: string[]): unknown => JSON.parse(readFileSync(join(...path), 'utf8'))
export const fixtures = readdirSync(FIXTURES).map((name) => ({
  name,
  view: read(FIXTURES, name, 'view.json') as SystemView,
  findings: read(FIXTURES, name, 'findings.json') as Findings,
}))

/** A made-up fleet: `count` parts in robots of ten, joined by cables, a CAN bus and power, all on one radio channel. */
export function bigProject(count: number): { view: SystemView; findings: Findings } {
  const from = fixtures.find((f) => f.name === 'ground-robot')
  if (!from) throw new Error('The fixture ground-robot is missing')
  const part = (path: string): Part => {
    const p = from.view.parts.find((x) => x.path === path)
    if (!p) throw new Error(`ground-robot has no part ${path}`)
    return p
  }
  const link = (path: string) => {
    const l = from.view.links.find((x) => x.path === path)
    if (!l) throw new Error(`ground-robot has no link ${path}`)
    return l
  }
  const kinds = ['computer', 'switch', 'lidar', 'wifi', 'battery', 'drive_left', 'drive_right', 'safety_board', 'camera', 'gps']
  const robots = Math.ceil(count / kinds.length)
  const view: SystemView = { ...from.view, project: { ...from.view.project, name: `fleet of ${count} parts` }, parts: [], links: [], bodies: [], layout: { parts: [], links: [] } }
  const radio = { ...link('wifi_air'), path: 'fleet_air', ends: [] as SystemView['links'][number]['ends'] }
  for (let r = 1; r <= robots; r++) {
    const own = kinds.slice(0, count - (r - 1) * kinds.length)
    for (const k of own) view.parts.push({ ...part(k), path: `r${r}_${k}`, body: `robot${r}` })
    view.bodies.push({ path: `robot${r}`, inside: null, motion: 'fixed', moved_by: null, attached_to: null })
    const names = new Set(own)
    for (const l of ['computer_eth', 'lidar_eth', 'wifi_eth', 'camera_usb', 'drive_can', 'power_24v']) {
      const ends = link(l).ends.filter((e) => names.has(e.part)).map((e) => ({ ...e, part: `r${r}_${e.part}` }))
      if (ends.length > 1) view.links.push({ ...link(l), path: `r${r}_${l}`, ends })
    }
    if (names.has('wifi')) radio.ends.push({ part: `r${r}_wifi`, port: 'antenna', side: null, fits: true })
  }
  view.links.push(radio)
  const some = view.parts.filter((_, i) => i % 7 === 0)
  const findings: Findings = {
    ...from.findings,
    findings: some.map((p) => ({ level: 'not-checked', rule: 'sky', text: `nobody knows what ${p.path} will see`, file: from.findings.file, line: null, variant: null, place: p.path, on: { kind: 'part', path: p.path } })),
    counts: { error: 0, warning: 0, 'not-checked': some.length, placeholder: 0, notice: 0, accepted: 0 },
  }
  return { view, findings }
}
