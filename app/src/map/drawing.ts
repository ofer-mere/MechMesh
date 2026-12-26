import type { Finding } from '../shared/findings.gen'
import type { Body, Link, Part, Port, SystemView } from '../shared/system-view.gen'
import { around, overlap, type Point, type Rect } from './geometry'
import { arrange, GAP, type Item } from './place'
import { motionWords, nameOf } from './words'
import { route, type End, type Wanted } from './route'

/** What the person has opened. The rest of the drawing follows from the system view. */
export interface Opened {
  /** Assemblies that show their inside. */
  assemblies: ReadonlySet<string>
  /** Parts that also show the ports that no link uses. */
  ports: ReadonlySet<string>
}

export interface PartBox extends Rect {
  kind: 'part'
  id: string
  part: Part
  rows: Port[]
  /** Ports that no link uses. They are behind one row, "3 more ports", until a person opens it. */
  folded: Port[]
  canFold: boolean
}
/** A bus, an air or a service. Also a cable that has lost one of its ends, so that it does not disappear. */
export interface LinkBox extends Rect {
  kind: 'link'
  id: string
  link: Link
}
/** An opened assembly, with its parts inside. */
export interface AssemblyFrame extends Rect {
  kind: 'assembly'
  id: string
  part: Part
}
export interface BodyFrame extends Rect {
  kind: 'body'
  id: string
  body: Body
  /** Other things lie in this area too, so only the name is drawn and no border. */
  open: boolean
}
export type Box = PartBox | LinkBox | AssemblyFrame | BodyFrame
export interface Line {
  id: string
  link: Link
  /** Which ends of the link this line draws: both for a cable, one for all others. */
  ends: number[]
  points: Point[]
  side: string | null
  fits: boolean
}
export interface Drawing {
  boxes: Box[]
  lines: Line[]
}

export const PART = { width: 212, head: 54, row: 24, foot: 30, more: 26 }
const FRAME = { side: 24, top: 42, bottom: 24 }
const isPower = (link: Link) => link.class === 'power'

export const partId = (path: string) => `part:${path}`
export const linkId = (path: string) => `link:${path}`
export const bodyId = (path: string) => `body:${path}`

/** The assemblies around a path, from the outside in: robot1/arm/gps is in robot1 and robot1/arm. */
export const assembliesAround = (path: string) => path.split('/').slice(0, -1).map((_, i, all) => all.slice(0, i + 1).join('/'))

/** The outermost closed assembly around a path, or null if it can be seen. */
export const hiddenBy = (path: string, opened: Opened) => assembliesAround(path).find((a) => !opened.assemblies.has(a)) ?? null

export function linkHasNode(link: Link): boolean {
  return link.shape !== 'cable' || link.ends.length !== 2
}

export function draw(view: SystemView, findings: readonly Finding[], opened: Opened): Drawing {
  const parts = view.parts.filter((p) => hiddenBy(p.path, opened) === null)
  const links = view.links.filter((l) => hiddenBy(l.path, opened) === null)
  const bodies = view.bodies.filter((b) => hiddenBy(b.path, opened) === null)

  // ---- boxes and their sizes
  const used = new Set(view.links.flatMap((l) => l.ends.map((e) => `${e.part}.${e.port}`)))
  for (const f of findings) if (f.on.kind === 'port') used.add(f.on.path)
  const partBoxes = new Map<string, PartBox>()
  for (const part of parts) {
    if (part.kind === 'assembly' && opened.assemblies.has(part.path)) continue
    const isUsed = (p: Port) => used.has(`${part.path}.${p.name}`) || (p.stands_for !== null && used.has(`${p.stands_for.part}.${p.stands_for.port}`))
    const free = part.ports.filter((p) => !isUsed(p))
    const canFold = free.length > 2
    const folded = canFold && !opened.ports.has(part.path) ? free : []
    const rows = part.ports.filter((p) => !folded.includes(p))
    const h = PART.head + rows.length * PART.row + (canFold ? PART.more : 0) + PART.foot
    partBoxes.set(part.path, { kind: 'part', id: partId(part.path), part, rows, folded, canFold, x: 0, y: 0, w: PART.width, h })
  }
  const linkBoxes = new Map<string, LinkBox>()
  for (const link of links) {
    if (!linkHasNode(link)) continue
    // The name is written larger when the map is seen from far away.
    const words = Math.max(nameOf(link).length * 11.5, (link.type_name ?? link.type).length * 7.4)
    linkBoxes.set(link.path, { kind: 'link', id: linkId(link.path), link, x: 0, y: 0, w: Math.min(260, Math.max(130, 34 + words)), h: 46 })
  }

  /** The box that shows this end: the part, or the closed assembly around it. */
  const shownBy = (part: string) => partBoxes.get(hiddenBy(part, opened) ?? part)

  // ---- places
  const placed = new Map<string, Rect>()
  const frames: (AssemblyFrame | BodyFrame)[] = []
  const chosen = new Map([...view.layout.parts.map((p) => [partId(p.path), p] as const), ...view.layout.links.map((p) => [linkId(p.path), p] as const)])

  /** Places everything directly inside one assembly (null: the project) and returns its frame, from 0,0. */
  const placeScope = (scope: string | null): Rect => {
    const own = parts.filter((p) => p.inside === scope)
    const ownLinks = links.filter((l) => l.inside === scope)
    const sizes = new Map<string, Item>()
    const homeOf = new Map<string, string>() // part, or what is inside it: the item that stands for it in this scope
    for (const p of own) {
      const box = partBoxes.get(p.path)
      const size = box ?? placeScope(p.path)
      sizes.set(partId(p.path), { id: partId(p.path), w: size.w, h: size.h })
    }
    const at = scope === null ? chosen : new Map<string, Point>()
    // An opened assembly is much bigger than the box that the person placed, so it gets a new place.
    const isPinned = (id: string) => at.has(id) && (id.startsWith('link:') || partBoxes.has(id.slice(5)))
    const names = new Set(own.map((p) => p.path))
    const itemOf = (part: string) => [part, ...assembliesAround(part)].find((x) => names.has(x))

    // Parts on the same body stand together.
    const groups = new Map<string, string[]>()
    for (const b of bodies.filter((x) => x.inside === scope)) groups.set(bodyId(b.path), [])
    for (const p of own) {
      const group = p.body === null ? undefined : groups.get(bodyId(p.body))
      if (group) {
        group.push(partId(p.path))
        homeOf.set(partId(p.path), bodyId(p.body ?? ''))
      } else homeOf.set(partId(p.path), partId(p.path))
    }
    const ends = (l: Link) => [...new Set(l.ends.map((e) => itemOf(e.part)).filter((x) => x !== undefined))].map(partId)
    const outside: Item[] = []
    for (const l of ownLinks) {
      const box = linkBoxes.get(l.path)
      if (!box) continue
      const item: Item = { id: box.id, w: box.w, h: isPower(l) && l.shape === 'bus' ? 34 : box.h, rail: isPower(l) && l.shape === 'bus' && !isPinned(box.id) }
      box.h = item.h
      sizes.set(box.id, item)
      const homes = new Set(ends(l).map((e) => homeOf.get(e)))
      const [home] = homes
      const group = homes.size === 1 && home ? groups.get(home) : undefined
      if (group && home) {
        group.push(box.id)
        homeOf.set(box.id, home)
      } else {
        outside.push(item)
        homeOf.set(box.id, box.id)
      }
    }
    // Power lines do not decide who stands beside whom: nearly every part has one.
    const joined = ownLinks.flatMap((l): [string, string][] => {
      if (isPower(l)) return []
      const e = ends(l)
      return linkBoxes.has(l.path) ? e.map((x) => [linkId(l.path), x]) : e[0] && e[1] ? [[e[0], e[1]]] : []
    })
    const top: Item[] = [...outside]
    const local = new Map<string, Rect>() // places inside a body, before the body has its own place
    const pinned: Rect[] = []
    const pin = (id: string) => {
      const p = at.get(id)
      const s = sizes.get(id)
      if (!p || !s) return
      const r = { x: p.x, y: p.y, w: s.w, h: s.h }
      placed.set(id, r)
      pinned.push(r)
    }
    for (const id of sizes.keys()) if (isPinned(id)) pin(id)

    const late: { group: string; items: Item[] }[] = []
    for (const [group, ids] of groups) {
      const free = ids.filter((id) => !isPinned(id)).flatMap((id) => sizes.get(id) ?? [])
      if (free.length < ids.length) {
        late.push({ group, items: free })
        continue
      }
      const inside = arrange(free, joined)
      for (const [id, r] of inside.places) local.set(id, { ...r, x: r.x + FRAME.side, y: r.y + FRAME.top })
      top.push({ id: group, w: Math.max(inside.size.w + 2 * FRAME.side, 210), h: inside.size.h + FRAME.top + (ids.length ? FRAME.bottom : 0) })
    }
    for (const p of own) if (homeOf.get(partId(p.path)) === partId(p.path)) top.push(...[sizes.get(partId(p.path))].filter((x) => x !== undefined))

    // Free things on a body with pinned ones go below them, and further down until nothing is in the way.
    for (const { group, items } of late) {
      const { places, size } = arrange(items, joined)
      if (items.length === 0) continue
      const mates = around((groups.get(group) ?? []).flatMap((id) => placed.get(id) ?? []))
      const block = { x: mates.x, y: mates.y + mates.h + GAP.block, w: size.w, h: size.h }
      for (let hit; (hit = pinned.find((r) => overlap(r, block, GAP.row))); ) block.y = hit.y + hit.h + GAP.row + 1
      for (const [id, r] of places) placed.set(id, { ...r, x: r.x + block.x, y: r.y + block.y })
      pinned.push(block)
    }
    const rest = arrange(
      top.filter((i) => !isPinned(i.id)),
      joined.map(([a, b]) => [homeOf.get(a) ?? a, homeOf.get(b) ?? b] as const),
      true,
    )
    const taken = around(pinned)
    const shift = pinned.length ? { x: taken.x + taken.w + GAP.column + 2 * FRAME.side, y: taken.y } : { x: 0, y: 0 }
    for (const [id, r] of rest.places) placed.set(id, { ...r, x: r.x + shift.x, y: r.y + shift.y })
    for (const [group, ids] of groups) {
      const home = placed.get(group)
      if (home) for (const id of ids) {
        const r = local.get(id)
        if (r) placed.set(id, { ...r, x: r.x + home.x, y: r.y + home.y })
      }
    }
    const all = around([...sizes.keys(), ...groups.keys()].flatMap((id) => placed.get(id) ?? []))
    const edge = scope === null ? { side: 0, top: 0, bottom: 0 } : FRAME
    inScope.set(scope, { ids: [...sizes.keys(), ...groups.keys()], from: { x: all.x - edge.side, y: all.y - edge.top } })
    return { x: 0, y: 0, w: Math.max(all.w + 2 * edge.side, 210), h: all.h + edge.top + edge.bottom }
  }
  const inScope = new Map<string | null, { ids: string[]; from: Point }>()
  placeScope(null)

  // Things inside an opened assembly have places of their own frame. Move them to the frame, from the outside in.
  const settle = (scope: string | null) => {
    for (const p of parts) {
      if (p.inside !== scope || partBoxes.has(p.path)) continue
      const frame = placed.get(partId(p.path))
      const inside = inScope.get(p.path)
      if (!frame || !inside) continue
      for (const id of inside.ids) {
        const r = placed.get(id)
        if (r) placed.set(id, { ...r, x: r.x - inside.from.x + frame.x, y: r.y - inside.from.y + frame.y })
      }
      frames.push({ kind: 'assembly', id: partId(p.path), part: p, ...frame })
      settle(p.path)
    }
  }
  settle(null)

  const solid: (PartBox | LinkBox)[] = [...partBoxes.values(), ...linkBoxes.values()].map((b) => ({ ...b, ...placed.get(b.id) }))
  const at = new Map(solid.map((b) => [b.id, b]))
  const wholes = [...solid.map((b) => ({ id: b.id, r: b })), ...frames.map((f) => ({ id: f.id, r: f }))]
  for (const body of bodies) {
    const own = placed.get(bodyId(body.path))
    const mine = new Set(parts.filter((p) => p.body === body.path).map((p) => partId(p.path)))
    if (own) {
      frames.push({ kind: 'body', id: bodyId(body.path), body, open: false, ...own })
      continue
    }
    const r = around(wholes.filter((x) => mine.has(x.id)).map((x) => x.r))
    const area = { x: r.x - FRAME.side, y: r.y - FRAME.top, w: r.w + 2 * FRAME.side, h: r.h + FRAME.top + FRAME.bottom }
    const links = new Set(linkBoxes.keys())
    const foreign = wholes.some((x) => !mine.has(x.id) && !links.has(x.id.slice(5)) && overlap(x.r, area)) || frames.some((f) => f.kind === 'body' && overlap(f, area))
    frames.push({ kind: 'body', id: bodyId(body.path), body, open: foreign, ...area })
  }

  // ---- lines
  const wanted: Wanted[] = []
  const lines = new Map<string, Omit<Line, 'points'>>()
  for (const link of links) {
    const ends = link.ends.map((e): End | null => {
      const box = shownBy(e.part)
      const spot = box && at.get(box.id)
      if (!box || !spot) return null
      const row = box.rows.findIndex((p) => (box.part.path === e.part ? p.name === e.port : p.stands_for?.part === e.part && p.stands_for.port === e.port))
      return { box: spot, port: row < 0 ? null : spot.y + PART.head + (row + 0.5) * PART.row }
    })
    const node = at.get(linkId(link.path))
    const add = (id: string, numbers: number[], from: End | null | undefined, to: End | null | undefined) => {
      if (!from || !to) return
      const them = numbers.flatMap((n) => link.ends[n] ?? [])
      lines.set(id, { id, link, ends: numbers, side: them.length === 1 ? (them[0]?.side ?? null) : null, fits: them.every((e) => e.fits) })
      wanted.push({ id, link: link.path, from, to })
    }
    // From the bus to the port, so that the dashes of two lines that lie on each other fall together.
    if (node) ends.forEach((e, i) => { add(`${linkId(link.path)}#${i}`, [i], { box: node, port: null }, e) })
    else add(linkId(link.path), [0, 1], ends[0], ends[1])
  }
  // Lines also keep away from the names of the areas.
  const names = frames.map((f) => {
    const letters = f.kind === 'body' ? nameOf({ path: f.body.path, label: null }).length + motionWords(f.body).length + 5 : (f.part.label ?? f.part.path).length + (f.part.type_name ?? f.part.type).length + 14
    return { x: f.x + 6, y: f.y + 5, w: Math.min(f.w - 12, letters * 8), h: 24 }
  })
  const paths = route([...solid, ...names], wanted)
  return {
    // Frames first: they lie behind. A frame around another frame lies furthest behind.
    boxes: [...frames.sort((a, b) => b.w * b.h - a.w * a.h), ...solid],
    lines: [...lines.values()].map((l) => ({ ...l, points: paths.get(l.id) ?? [] })),
  }
}
