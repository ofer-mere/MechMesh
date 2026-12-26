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
