// Where boxes are put by a person, and how that is written down. Plain functions, no window needed.
import type { Library, Operation } from '../shared/editing'
import type { Layout, Place, SystemView } from '../shared/system-view.gen'
import { inSteps, PART, type BodyFrame, type Drawing } from './drawing'
import type { Point, Size } from './geometry'

type PlaceOperation = Extract<Operation, { place: unknown }>
export type PartType = Library['parts'][number]

/** A box that was put somewhere. */
export interface Put extends Place {
  kind: 'part' | 'link'
}

/** The boxes that the project can have a place for: not the areas of bodies, and nothing inside an assembly. */
function placeable({ boxes }: Drawing): Put[] {
  return boxes.flatMap((b): Put[] => {
    if (b.kind === 'body') return []
    const { path, inside } = b.kind === 'link' ? b.link : b.part
    return inside === null ? [{ kind: b.kind === 'link' ? 'link' : 'part', path, x: b.x, y: b.y }] : []
  })
}

/**
 * What must be stored when a box is put somewhere: its place, and the place of every shown box that has none yet.
 * Without the others, the app would arrange them again around the first stored one, and they would jump.
 */
export function toStore(drawing: Drawing, layout: Layout, put: Put): Put[] {
  const has = { part: new Set(layout.parts.map((p) => p.path)), link: new Set(layout.links.map((p) => p.path)) }
  const others = placeable(drawing).filter((b) => !has[b.kind].has(b.path) && !(b.kind === put.kind && b.path === put.path))
  return [put, ...others].map((b) => ({ ...b, x: inSteps(b.x), y: inSteps(b.y) }))
}

export function placeOperation(puts: readonly Put[]): PlaceOperation {
  const [first, ...rest] = puts.map(({ kind, path, x, y }): { on: { kind: Put['kind']; path: string }; at: [number, number] } => ({ on: { kind, path }, at: [x, y] }))
  if (!first) throw new Error('There is no box to place')
  return { place: { places: [first, ...rest] } }
}

/** The layout with boxes that were put somewhere and are not stored yet. Always in the same order, so that equal layouts are equal texts. */
export function withPuts(layout: Layout, puts: readonly Put[]): Layout {
  const merge = (kind: Put['kind'], list: readonly Place[]) => {
    const all = new Map(list.map(({ path, x, y }) => [path, { path, x, y }]))
    for (const { path, x, y } of puts.filter((p) => p.kind === kind)) all.set(path, { path, x, y })
    return [...all.values()].sort((a, b) => (a.path < b.path ? -1 : 1))
  }
  return { parts: merge('part', layout.parts), links: merge('link', layout.links) }
}

/**
 * A free name for a new part, made from its type as the program makes it. The page needs the name before the program
 * has made one, because the place of the part travels in the same request. The program still judges it.
 */
export function nameFor(type: string, view: Pick<SystemView, 'parts' | 'links'>, promised: readonly string[]): string {
  const plain = type.slice(type.indexOf('/') + 1).toLowerCase().replace(/[^a-z0-9]/g, '_')
  const word = /^[a-z]/.test(plain) ? plain : `part_${plain}`
  const taken = new Set([...view.parts.flatMap((p) => [p.path, ...(p.copy_of ? [p.copy_of.path] : [])]), ...view.links.map((l) => l.path), ...promised])
  for (let n = 1; ; n++) {
    const name = n === 1 ? word : `${word}${/[0-9]$/.test(word) ? '_' : ''}${n}`
    if (!taken.has(name)) return name
  }
}

/** How large the box of a new part will be: nothing is joined to it yet, so more than two ports are folded away. */
export function sizeOf(type: PartType): Size {
  const ports = type.ports.reduce((n, p) => n + (p.count ?? 1), 0)
  return { w: PART.width, h: PART.head + (ports > 2 ? PART.more : ports * PART.row) + PART.foot }
}

/** The body whose area holds a point: the smallest one, if areas lie in each other. */
export function bodyAt({ boxes }: Drawing, { x, y }: Point): string | null {
  const areas = boxes.filter((b): b is BodyFrame => b.kind === 'body' && b.body.inside === null && !b.open && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)
  return areas.sort((a, b) => a.w * a.h - b.w * b.h)[0]?.body.path ?? null
}
