import { describe, expect, it } from 'vitest'
import { assembliesAround, carried, draw as drawWith, hiddenBy, linkHasNode, quietClasses, type Drawing, type Opened } from '../../src/map/drawing'
import { overlap, type Point, type Rect } from '../../src/map/geometry'
import { freeSpot } from '../../src/map/place'
import { bodyAt, nameFor, toStore, withPuts } from '../../src/map/putting'
import { onTheMap } from '../../src/map/things'
import type { SystemView } from '../../src/shared/system-view.gen'
import type { Library } from '../../src/shared/library.gen'
import { bigProject, fixtures, read } from '../fixtures'

const { ok: library } = read(__dirname, '../../prepared/library.json') as { ok: Library }
const QUIET = quietClasses(library.classes)
const draw = (view: SystemView, findings: Parameters<typeof drawWith>[1], opened: Opened) => drawWith(view, findings, opened, QUIET)
const CLOSED: Opened = { assemblies: new Set(), ports: new Set() }
const everything = (view: SystemView): Opened => ({
  assemblies: new Set(view.parts.filter((p) => p.kind === 'assembly').map((p) => p.path)),
  ports: new Set(view.parts.map((p) => p.path)),
})
const states = fixtures.flatMap((f) => [
  { ...f, how: 'closed', opened: CLOSED },
  { ...f, how: 'opened', opened: everything(f.view) },
])
const sorted = (x: Iterable<string>) => [...x].sort()
const isSolid = (b: Drawing['boxes'][number]) => b.kind === 'part' || b.kind === 'link'

describe('every thing is drawn exactly once', () => {
  it.each(fixtures)('$name, with everything opened', ({ view, findings }) => {
    const { boxes, lines } = draw(view, findings.findings, everything(view))
    // Lists, not sets: a thing that is drawn twice makes the lists differ.
    expect(sorted(boxes.flatMap((b) => (b.kind === 'part' || b.kind === 'assembly' ? [b.part.path] : [])))).toEqual(sorted(view.parts.map((p) => p.path)))
    expect(sorted(boxes.flatMap((b) => (b.kind === 'body' ? [b.body.path] : [])))).toEqual(sorted(view.bodies.map((b) => b.path)))
    expect(sorted(boxes.flatMap((b) => (b.kind === 'part' ? [...b.rows, ...b.folded].map((p) => `${b.part.path}.${p.name}`) : [])))).toEqual(
      sorted(view.parts.filter((p) => p.kind !== 'assembly').flatMap((p) => p.ports.map((port) => `${p.path}.${port.name}`))),
    )
    // A link is one line (a cable) or one node with a line for each end.
    expect(sorted([...boxes.flatMap((b) => (b.kind === 'link' ? [b.link.path] : [])), ...lines.filter((l) => l.ends.length === 2).map((l) => l.link.path)])).toEqual(sorted(view.links.map((l) => l.path)))
    expect(sorted(lines.flatMap((l) => l.ends.map((e) => `${l.link.path}#${e}`)))).toEqual(sorted(view.links.flatMap((l) => l.ends.map((_, i) => `${l.path}#${i}`))))
  })

  it.each(fixtures)('$name, as it opens: only the outside', ({ view, findings }) => {
    const { boxes, lines } = draw(view, findings.findings, CLOSED)
    const outside = view.links.filter((l) => l.inside === null)
    expect(sorted(boxes.flatMap((b) => (b.kind === 'part' ? [b.part.path] : [])))).toEqual(sorted(view.parts.filter((p) => p.inside === null).map((p) => p.path)))
    expect(sorted(boxes.flatMap((b) => (b.kind === 'link' ? [b.link.path] : [])))).toEqual(sorted(outside.filter(linkHasNode).map((l) => l.path)))
    expect(sorted(lines.flatMap((l) => l.ends.map((e) => `${l.link.path}#${e}`)))).toEqual(sorted(outside.flatMap((l) => l.ends.map((_, i) => `${l.path}#${i}`))))
  })
})

describe('every finding has a place', () => {
  it.each(fixtures)('$name', ({ view, findings }) => {
    expect(onTheMap(view, findings)).toEqual(findings) // the checker named only things that exist
    const opened: Opened = { assemblies: new Set(findings.findings.flatMap((f) => assembliesAround(f.on.path))), ports: new Set() }
    const { boxes, lines } = draw(view, findings.findings, opened)
    for (const { on } of findings.findings) {
      if (on.kind === 'project') continue
      const found = {
        part: () => boxes.some((b) => (b.kind === 'part' || b.kind === 'assembly') && b.part.path === on.path),
        port: () => boxes.some((b) => b.kind === 'part' && b.rows.some((p) => `${b.part.path}.${p.name}` === on.path)), // a row, not folded away
        link: () => boxes.some((b) => b.kind === 'link' && b.link.path === on.path) || lines.some((l) => l.link.path === on.path),
        body: () => boxes.some((b) => b.kind === 'body' && b.body.path === on.path),
      }[on.kind]()
      expect(found, `${on.kind} ${on.path}`).toBe(true)
    }
  })
  it('a finding about a thing that nobody knows goes to the project', () => {
    const [f] = fixtures.filter((x) => x.name === 'arm')
    const [first] = f?.findings.findings ?? []
    if (!f || !first) throw new Error('no fixture')
    const odd = onTheMap(f.view, { ...f.findings, findings: [{ ...first, on: { kind: 'part', path: 'ghost' } }] })
    expect(odd.findings[0]?.on).toEqual({ kind: 'project', path: '' })
  })
  it('hiddenBy names the outermost closed assembly', () => {
    expect(hiddenBy('a/b/c', CLOSED)).toBe('a')
    expect(hiddenBy('a/b/c', { ...CLOSED, assemblies: new Set(['a']) })).toBe('a/b')
    expect(hiddenBy('a/b/c', { ...CLOSED, assemblies: new Set(['a', 'a/b']) })).toBeNull()
  })
})

function crashes({ boxes }: Drawing): string[] {
  const solid = boxes.filter(isSolid)
  const frames = boxes.filter((b) => b.kind === 'assembly')
  const out: string[] = []
  solid.forEach((a, i) => {
    for (const b of solid.slice(i + 1)) if (overlap(a, b)) out.push(`${a.id} on ${b.id}`)
  })
  // An opened assembly holds its own things and nothing else.
  for (const f of frames)
    for (const b of solid) {
      const path = b.kind === 'part' ? b.part.path : b.link.path
      const own = path.startsWith(`${f.part.path}/`)
      const within = b.x >= f.x && b.y >= f.y && b.x + b.w <= f.x + f.w && b.y + b.h <= f.y + f.h
      if (own ? !within : overlap(f, b)) out.push(`${b.id} and the frame ${f.id}`)
    }
  return out
}

/** Does a level or upright piece of line go through the inside of a box? */
const through = (a: Point, b: Point, r: Rect) =>
  Math.min(a.x, b.x) < r.x + r.w - 1 && Math.max(a.x, b.x) > r.x + 1 && Math.min(a.y, b.y) < r.y + r.h - 1 && Math.max(a.y, b.y) > r.y + 1

describe('the places', () => {
  it.each(states)('$name, $how: no box lies on another', ({ view, findings, opened }) => {
    expect(crashes(draw(view, findings.findings, opened))).toEqual([])
  })
  it.each(states)('$name, $how: no line goes through a box', ({ view, findings, opened }) => {
    const drawing = draw(view, findings.findings, opened)
    const bad = drawing.lines.flatMap((l) => l.points.slice(1).flatMap((p, i) => {
      const q = l.points[i]
      return q ? drawing.boxes.filter((b) => isSolid(b) && through(q, p, b)).map((b) => `${l.id} through ${b.id}`) : []
    }))
    expect(bad).toEqual([])
    for (const l of drawing.lines) expect(l.points.length, l.id).toBeGreaterThan(1)
  })
  it('the places that a person chose are kept', () => {
    const f = fixtures.find((x) => x.name === 'remote-rover')
    if (!f) throw new Error('no fixture')
    expect(f.view.layout.parts.length).toBeGreaterThan(2)
    expect(f.view.layout.parts.length).toBeLessThan(f.view.parts.length) // the mixed case: some are placed, some are not
    const { boxes } = draw(f.view, f.findings.findings, CLOSED)
    for (const p of f.view.layout.parts) expect(boxes.find((b) => b.id === `part:${p.path}`)).toMatchObject({ x: p.x, y: p.y })
    for (const l of f.view.layout.links) expect(boxes.find((b) => b.id === `link:${l.path}`)).toMatchObject({ x: l.x, y: l.y })
  })
  it('the same project gives the same drawing', () => {
    for (const { view, findings } of fixtures) expect(draw(view, findings.findings, CLOSED)).toEqual(draw(view, findings.findings, CLOSED))
  })
  it('300 parts', () => {
    const { view, findings } = bigProject(300)
    const start = performance.now()
    const drawing = draw(view, findings.findings, CLOSED)
    console.log(`drawing 300 parts and ${drawing.lines.length} lines took ${Math.round(performance.now() - start)} ms`)
    expect(drawing.boxes.filter((b) => b.kind === 'part')).toHaveLength(300)
    expect(crashes(drawing)).toEqual([])
  })
})

describe('what a person puts somewhere', () => {
  const spots = (d: Drawing) => new Map(d.boxes.filter((b) => b.kind !== 'body').map((b) => [b.id, { x: b.x, y: b.y }]))
  it.each(states)('$name, $how: the first move moves no other box', ({ view, findings, opened }) => {
    const bare = { ...view, layout: { parts: [], links: [] } }
    const before = draw(bare, findings.findings, opened)
    const [one] = before.boxes.filter((b) => b.kind === 'part' && b.part.inside === null)
    if (one?.kind !== 'part') return // nothing to move: an unreadable project, or only opened assemblies
    const free = Math.ceil(before.boxes.reduce((x, b) => Math.max(x, b.x + b.w), 0) / 10) * 10 + 100
    const puts = toStore(before, bare.layout, { kind: 'part', path: one.part.path, x: free, y: one.y })
    const after = draw({ ...bare, layout: withPuts(bare.layout, puts) }, findings.findings, opened)
    expect(spots(after)).toEqual(new Map([...spots(before)].map(([id, p]) => [id, id === one.id ? { x: free, y: one.y } : p])))
    // One line for each box: the boxes inside an assembly have no place of their own.
    expect(puts.map((p) => p.path).sort()).toEqual([...view.parts.filter((p) => p.inside === null).map((p) => p.path), ...view.links.filter((l) => l.inside === null && linkHasNode(l)).map((l) => l.path)].sort())
    for (const p of puts) expect([p.x % 10, p.y % 10].map(Math.abs)).toEqual([0, 0])
    // From then on a move is one line.
    expect(toStore(after, withPuts(bare.layout, puts), { kind: 'part', path: one.part.path, x: 0, y: 0 })).toEqual([{ kind: 'part', path: one.part.path, x: 0, y: 0 }])
  })
  it('a part without a place gets a free one near its neighbour', () => {
    const f = fixtures.find((x) => x.name === 'ground-robot')
    if (!f) throw new Error('no fixture')
    const before = draw(f.view, f.findings.findings, CLOSED)
    const cable = f.view.links.find((l) => !linkHasNode(l))
    const [a, b] = cable?.ends ?? []
    if (!a || !b) throw new Error('no cable')
    const all = toStore(before, { parts: [], links: [] }, { kind: 'part', path: a.part, x: 0, y: 0 }).filter((p) => p.path !== a.part)
    const view = { ...f.view, parts: f.view.parts.map((p) => (p.path === a.part ? { ...p, body: null } : p)), layout: withPuts({ parts: [], links: [] }, all) }
    const after = draw(view, f.findings.findings, CLOSED)
    expect(crashes(after)).toEqual([])
    const at = (part: string) => after.boxes.find((x) => x.id === `part:${part}`)
    const [p, q] = [at(a.part), at(b.part)]
    if (!p || !q) throw new Error('not drawn')
    expect(Math.hypot(p.x - q.x, p.y - q.y)).toBeLessThan(900)
  })
  it('the lines of a box that is on its way end at it, and no other line changes', () => {
    const f = fixtures.find((x) => x.name === 'ground-robot')
    if (!f) throw new Error('no fixture')
    const d = draw(f.view, f.findings.findings, CLOSED)
    const box = d.boxes.find((b) => b.kind === 'part' && d.lines.some((l) => l.between.some((j) => j.box === b.id)))
    if (!box) throw new Error('no box')
    const to = { x: box.x + 500, y: box.y - 300 }
    const lines = carried(d, box.id, to)
    expect(sorted(lines.keys())).toEqual(sorted(d.lines.filter((l) => l.between.some((j) => j.box === box.id)).map((l) => l.id)))
    for (const points of lines.values()) expect([points[0], points.at(-1)].some((p) => p && (p.x === to.x || p.x === to.x + box.w) && p.y > to.y && p.y < to.y + box.h)).toBe(true)
  })
  it('a new part gets a free name, as the program would make it', () => {
    const [f] = fixtures.filter((x) => x.name === 'ground-robot')
    const [first] = f?.view.parts ?? []
    if (!f || !first) throw new Error('no fixture')
    const view = { links: [], parts: [{ ...first, path: 'gps_receiver' }, { ...first, path: 'wheel1', copy_of: { path: 'wheel', number: 1 } }] }
    expect(nameFor('lib/gps-receiver', view, [])).toBe('gps_receiver2')
    expect(nameFor('lib/gps-receiver', view, ['gps_receiver2'])).toBe('gps_receiver3')
    expect(nameFor('lib/wheel', view, [])).toBe('wheel2')
    expect(nameFor('lib/robotiq-2f85', { parts: [{ ...first, path: 'robotiq_2f85' }], links: [] }, [])).toBe('robotiq_2f85_2')
    expect(nameFor('lib/3d-camera', view, [])).toBe('part_3d_camera')
  })
  it('a free spot is free, and the wish itself if nothing is there', () => {
    const size = { w: 100, h: 50 }
    expect(freeSpot(size, { x: 50, y: 25 }, [])).toEqual({ x: 0, y: 0, ...size })
    const taken = [{ x: -200, y: -200, w: 500, h: 500 }]
    const spot = freeSpot(size, { x: 50, y: 25 }, taken)
    expect(overlap(spot, taken[0] ?? spot, 25)).toBe(false)
  })
  it('the body under a point', () => {
    const f = fixtures.find((x) => x.name === 'ground-robot')
    if (!f) throw new Error('no fixture')
    const d = draw(f.view, f.findings.findings, CLOSED)
    const area = d.boxes.find((b) => b.kind === 'body')
    if (area?.kind !== 'body') throw new Error('no body')
    expect(bodyAt(d, { x: area.x + 5, y: area.y + area.h - 5 })).toBe(area.body.path)
    expect(bodyAt(d, { x: -5000, y: -5000 })).toBeNull()
  })
})

describe('quiet links', () => {
  it('are those whose class the library calls quiet, whatever its name is', () => {
    const f = fixtures.find((x) => x.name === 'ground-robot')
    const bus = f?.view.links.find((l) => l.class !== null && QUIET.has(l.class) && linkHasNode(l))
    if (!f || !bus) throw new Error('no fixture')
    const view = JSON.parse(JSON.stringify(f.view).replaceAll(`"class":"${String(bus.class)}"`, '"class":"x-new"')) as SystemView
    const wide = (quiet: ReadonlySet<string>) => drawWith(view, [], CLOSED, quiet).boxes.find((b) => b.id === `link:${bus.path}`)?.w ?? 0
    expect(wide(new Set(['x-new']))).toBeGreaterThan(400)
    expect(wide(QUIET)).toBeLessThan(400)
  })
})
