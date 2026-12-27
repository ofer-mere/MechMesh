import type { Finding, Findings } from '../shared/findings.gen'
import type { SystemView } from '../shared/system-view.gen'

export type Thing = Finding['on']
export const PROJECT: Thing = { kind: 'project', path: '' }

/** Every thing of a project that a finding can be about, as "kind:path". */
function thingsOf(view: SystemView): Set<string> {
  return new Set([
    'project:',
    ...view.parts.flatMap((p) => [`part:${p.path}`, ...p.ports.map((port) => `port:${p.path}.${port.name}`)]),
    ...view.links.map((l) => `link:${l.path}`),
    ...view.bodies.map((b) => `body:${b.path}`),
  ])
}

export const isOnMap = (view: SystemView, thing: Thing) => thingsOf(view).has(`${thing.kind}:${thing.path}`)

/** A finding about a thing that is not on the map belongs to the whole project. So no finding can get lost. */
export function onTheMap(view: SystemView, findings: Findings): Findings {
  const things = thingsOf(view)
  return { ...findings, findings: findings.findings.map((f) => (things.has(`${f.on.kind}:${f.on.path}`) ? f : { ...f, on: PROJECT })) }
}

/**
 * From about this many ports on, one change takes more than 2 s, because the program answers every change with the whole
 * project. Measured on 27 December 2026 on one PC (6 cores of 2017) with parts of 21 ports: 1.5 to 2.0 s with 300
 * parts, 3.2 to 3.8 s with 600.
 */
const LARGE = 7000
export const isLarge = (view: SystemView) => view.parts.reduce((sum, p) => sum + p.ports.length, 0) > LARGE
