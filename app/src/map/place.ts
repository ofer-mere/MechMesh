import { around, overlap, type Point, type Rect, type Size } from './geometry'

/**
 * A simple layout of our own. Things that are joined stand in columns around the busiest one:
 * its neighbours in the next column, their neighbours in the one after that. A line therefore
 * joins two columns that stand side by side, and never has to pass a third.
 */

export interface Item extends Size {
  id: string
  /** Stands below all others and is as wide as they are: a power rail. */
  rail?: boolean
}

export const GAP = { column: 88, row: 26, block: 60 }
/** The shape that we aim for: a little wider than high, as the map in the window. */
const SHAPE = 1.45
const cost = ({ w, h }: Size) => Math.max(w / SHAPE, h)

/** `turn`: the columns may also be rows, if that gives a better shape. Good for big areas, not for boxes with ports at their sides. */
export function arrange(items: readonly Item[], joined: readonly (readonly [string, string])[], turn = false): { places: Map<string, Rect>; size: Size } {
  const free = items.filter((i) => !i.rail)
  const rails = items.filter((i) => i.rail)
  const near = new Map(free.map((i) => [i.id, new Set<string>()]))
  for (const [a, b] of joined) {
    if (a === b || !near.has(a) || !near.has(b)) continue
    near.get(a)?.add(b)
    near.get(b)?.add(a)
  }
  const size = new Map(free.map((i) => [i.id, i]))
  const turned = new Map(free.map((i) => [i.id, { w: i.h, h: i.w }]))
  const blocks = groups(free.map((i) => i.id), near).flatMap((ids) => {
    const flat = columns(ids, near, size)
    if (!turn) return [flat]
    const upright = new Map([...columns(ids, near, turned)].map(([id, q]) => [id, { x: q.y, y: q.x, w: q.h, h: q.w }]))
    return [cost(around([...upright.values()])) < cost(around([...flat.values()])) ? upright : flat]
  })
  const places = pack(blocks)
  const all = around([...places.values()])
  let { h } = all
  let { w } = all
  for (const rail of rails) {
    const r = { x: 0, y: h === 0 ? 0 : h + GAP.block * 0.6, w: Math.max(rail.w, all.w), h: rail.h }
    places.set(rail.id, r)
    h = r.y + r.h
    w = Math.max(w, r.w)
  }
  return { places, size: { w, h } }
}

/** The free spot nearest to a wish (the middle of the thing), looked for in rings around it. */
export function freeSpot(size: Size, wish: Point, taken: readonly Rect[], gap = GAP.row): Rect {
  const step = 20
  const first = { x: Math.round((wish.x - size.w / 2) / 10) * 10, y: Math.round((wish.y - size.h / 2) / 10) * 10 }
  for (let ring = 0; ; ring++) {
    let best: Rect | null = null
    let least = Infinity
    for (let i = -ring; i <= ring; i++) {
      for (let j = -ring; j <= ring; j += Math.abs(i) === ring ? 1 : 2 * ring) {
        const r = { x: first.x + i * step, y: first.y + j * step, w: size.w, h: size.h }
        const far = Math.hypot(i, j)
        if (far >= least || taken.some((t) => overlap(t, r, gap))) continue
        least = far
        best = r
      }
    }
    if (best) return best
  }
}

/** Groups of names that are joined with each other, directly or through others. */
function groups(ids: readonly string[], near: ReadonlyMap<string, ReadonlySet<string>>): string[][] {
  const seen = new Set<string>()
  const out: string[][] = []
  for (const first of ids) {
    if (seen.has(first)) continue
    seen.add(first)
    const group = [first]
    for (const id of group) {
      for (const n of near.get(id) ?? []) {
        if (seen.has(n) || !ids.includes(n)) continue
        seen.add(n)
        group.push(n)
      }
    }
    out.push(group)
  }
  return out
}

function steps(from: string, near: ReadonlyMap<string, ReadonlySet<string>>): Map<string, number> {
  const far = new Map([[from, 0]])
  for (const [id, d] of far) for (const n of near.get(id) ?? []) if (!far.has(n)) far.set(n, d + 1)
  return far
}

function columns(ids: readonly string[], near: ReadonlyMap<string, ReadonlySet<string>>, size: ReadonlyMap<string, Size>): Map<string, Rect> {
  const h = (id: string) => size.get(id)?.h ?? 0
  const w = (id: string) => size.get(id)?.w ?? 0
  // The middle: the thing with most neighbours; among equals, the one that is nearest to all others, then the biggest.
  const most = Math.max(...ids.map((id) => near.get(id)?.size ?? 0))
  const busiest = ids.filter((id) => near.get(id)?.size === most).slice(0, 40)
  const reach = new Map(busiest.map((id) => [id, Math.max(...steps(id, near).values())]))
  const better = (a: string, b: string) => (reach.get(a) ?? 0) - (reach.get(b) ?? 0) || w(b) * h(b) - w(a) * h(a)
  const centre = busiest.reduce((a, b) => (better(b, a) < 0 ? b : a))
  const far = steps(centre, near)

  // Each branch goes to the side that has less so far.
  const column = new Map([[centre, 0]])
  const load = { left: 0, right: 0 }
  const tall = (b: readonly string[]) => b.reduce((s, id) => s + h(id) + GAP.row, 0)
  for (const branch of groups(ids.filter((id) => id !== centre), near).sort((a, b) => tall(b) - tall(a))) {
    const side = load.left < load.right ? 'left' : 'right'
    load[side] += tall(branch)
    for (const id of branch) column.set(id, (far.get(id) ?? 0) * (side === 'left' ? -1 : 1))
  }

  const numbers = [...new Set(column.values())].sort((a, b) => Math.abs(a) - Math.abs(b) || a - b)
  const members = new Map(numbers.map((n) => [n, [...column].filter(([, c]) => c === n).map(([id]) => id)]))
  const y = new Map<string, number>([[centre, 0]]) // the middle of each thing
  const wish = (id: string, of: (n: string) => boolean) => {
    const them = [...(near.get(id) ?? [])].filter((n) => y.has(n) && of(n)).map((n) => y.get(n) ?? 0)
    return them.length ? them.reduce((a, b) => a + b, 0) / them.length : 0
  }
  const settle = (n: number, of: (id: string) => boolean) => {
    const list = members.get(n) ?? []
    const wanted = new Map(list.map((id) => [id, wish(id, of)]))
    list.sort((a, b) => (wanted.get(a) ?? 0) - (wanted.get(b) ?? 0))
    let end = -Infinity
    let off = 0
    for (const id of list) {
      const top = Math.max((wanted.get(id) ?? 0) - h(id) / 2, end)
      y.set(id, top + h(id) / 2)
      off += top + h(id) / 2 - (wanted.get(id) ?? 0)
      end = top + h(id) + GAP.row
    }
    for (const id of list) y.set(id, (y.get(id) ?? 0) - off / list.length)
  }
  const inner = (n: number) => (id: string) => Math.abs(column.get(id) ?? 0) < Math.abs(n)
  for (let round = 0; round < 3; round++) {
    for (const n of numbers) if (n !== 0) settle(n, round === 0 ? inner(n) : () => true)
  }

  // A long chain is broken into lines, as a text is.
  const strips = [...numbers].sort((p, q) => p - q).map((n) => {
    const list = members.get(n) ?? []
    const wide = Math.max(...list.map(w))
    return { w: wide, places: list.map((id): [string, Rect] => [id, { x: (wide - w(id)) / 2, y: Math.round((y.get(id) ?? 0) - h(id) / 2), w: w(id), h: h(id) }]) }
  })
  // A very high column (many robots on one radio channel) becomes a few columns beside each other.
  const longest = Math.max(...strips.map((s) => s.places.length))
  let best: { places: Map<string, Rect>; cost: number } | null = null
  const attempt = (strips: readonly Strip[], rows: number, price: number) => {
    const places = new Map<string, Rect>()
    const each = Math.ceil(strips.length / rows)
    let down = 0
    for (let first = 0; first < strips.length; first += each) {
      const row = strips.slice(first, first + each)
      const top = Math.min(...row.flatMap((s) => s.places.map(([, r]) => r.y)))
      let x = 0
      for (const s of row) {
        for (const [id, r] of s.places) places.set(id, { ...r, x: r.x + x, y: r.y - top + down })
        x += s.w + GAP.column
      }
      down = Math.max(...[...places.values()].map((r) => r.y + r.h)) + GAP.block
    }
    const c = cost(around([...places.values()])) * price
    if (!best || c < best.cost) best = { places, cost: c }
  }
  // Breaking has a price: the lines get longer.
  for (let rows = 1; rows <= Math.min(4, strips.length); rows++) attempt(strips, rows, 1 + 0.25 * (rows - 1))
  for (let lanes = 2; lanes <= Math.min(8, longest / 3); lanes++) attempt(strips.flatMap((s) => split(s, lanes)), 1, 1.4)
  return (best as { places: Map<string, Rect> } | null)?.places ?? new Map<string, Rect>()
}

interface Strip {
  w: number
  places: [string, Rect][]
}

/** One column as several, if it has enough things for that. Each is as high as its share, around the same middle. */
function split(strip: Strip, lanes: number): Strip[] {
  if (strip.places.length < lanes * 3) return [strip]
  const each = Math.ceil(strip.places.length / lanes)
  const { y, h } = around(strip.places.map(([, r]) => r))
  return Array.from({ length: Math.ceil(strip.places.length / each) }, (_, n) => {
    const places = strip.places.slice(n * each, (n + 1) * each)
    let at = y + h / 2 - places.reduce((sum, [, r]) => sum + r.h + GAP.row, -GAP.row) / 2
    return {
      w: strip.w,
      places: places.map(([id, r]): [string, Rect] => {
        const place = { ...r, y: Math.round(at) }
        at += r.h + GAP.row
        return [id, place]
      }),
    }
  })
}

/** Puts blocks beside and below each other, the big ones first. */
function pack(blocks: readonly Map<string, Rect>[]): Map<string, Rect> {
  const all = blocks.map((places) => ({ places, box: around([...places.values()]) })).sort((a, b) => b.box.w * b.box.h - a.box.w * a.box.h)
  const area = all.reduce((s, { box }) => s + (box.w + GAP.block) * (box.h + GAP.block), 0)
  const width = Math.max(all[0]?.box.w ?? 0, Math.sqrt(area * SHAPE))
  const out = new Map<string, Rect>()
  let at: Point = { x: 0, y: 0 }
  let deep = 0
  for (const { places, box } of all) {
    if (at.x > 0 && at.x + box.w > width) {
      at = { x: 0, y: at.y + deep + GAP.block }
      deep = 0
    }
    for (const [id, r] of places) out.set(id, { ...r, x: Math.round(r.x - box.x + at.x), y: Math.round(r.y - box.y + at.y) })
    at = { x: at.x + box.w + GAP.block, y: at.y }
    deep = Math.max(deep, box.h)
  }
  return out
}

