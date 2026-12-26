import { describe, expect, it } from 'vitest'
import { assembliesAround, draw, hiddenBy, linkHasNode, type Drawing, type Opened } from '../../src/map/drawing'
import { overlap, type Point, type Rect } from '../../src/map/geometry'
import { onTheMap } from '../../src/map/things'
import type { SystemView } from '../../src/shared/system-view.gen'
import { bigProject, fixtures } from '../fixtures'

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
