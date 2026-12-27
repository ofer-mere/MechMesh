import { around, type Point, type Rect } from './geometry'

/**
 * Finds right-angled lines that go around the boxes, so that no line runs behind a part.
 * It is a shortest-path search (A*) on the lines that run just beside the edges of the boxes.
 */

/** One end of a line: a port in the side of a box, or a box that may be reached anywhere on its edge. */
export type End = { box: Rect; port: number } | { box: Rect; port: null }

export interface Wanted {
  id: string
  /** Lines of one link may lie on each other. */
  link: string
  from: End
  to: End
}

const BESIDE = [13, 22, 31, 40, 49] // distances from a box at which a line may run
const CLEAR = 6 // a line never comes nearer than this to a box that it does not belong to
const NEAR = 6 // two lines closer than this look like one
const COST = { bend: 26, shared: 4, merged: 0.55 }

interface Track {
  at: number
  a: number
  b: number
  link: string
}

export function route(boxes: readonly Rect[], wanted: readonly Wanted[]): Map<string, Point[]> {
  const out = new Map<string, Point[]>()
  const used = { h: [] as Track[], v: [] as Track[] }
  const length = (w: Wanted) => Math.abs(w.from.box.x - w.to.box.x) + Math.abs(w.from.box.y - w.to.box.y)
  for (const w of [...wanted].sort((a, b) => length(a) - length(b) || a.id.localeCompare(b.id))) {
    const path = search(boxes, w, used, 220) ?? search(boxes, w, used, Infinity) ?? straight(w)
    out.set(w.id, path)
    path.forEach((p, i) => {
      const q = path[i + 1]
      if (!q) return
      if (p.y === q.y) used.h.push({ at: p.y, a: Math.min(p.x, q.x), b: Math.max(p.x, q.x), link: w.link })
      else if (p.x === q.x) used.v.push({ at: p.x, a: Math.min(p.y, q.y), b: Math.max(p.y, q.y), link: w.link })
    })
  }
  return out
}

const centre = (e: End): Point => ({ x: e.box.x + e.box.w / 2, y: e.port ?? e.box.y + e.box.h / 2 })

/** Only when there is no way around, for example because a person put one box on another. */
function straight(w: Wanted): Point[] {
  return [centre(w.from), centre(w.to)]
}

/** A line without a search, for a box that is on its way: out at the side that faces the other box, and once over. */
export function direct(from: End, to: End): Point[] {
  const [a, b] = [centre(from), centre(to)]
  const side = (e: End, other: Point) => (other.x >= centre(e).x ? e.box.x + e.box.w : e.box.x)
  const [x1, x2] = [side(from, b), side(to, a)]
  const middle = (x1 + x2) / 2
  return simple([{ x: x1, y: a.y }, { x: middle, y: a.y }, { x: middle, y: b.y }, { x: x2, y: b.y }])
}

const same = (a: Rect, b: Rect) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h

function search(boxes: readonly Rect[], w: Wanted, used: { h: readonly Track[]; v: readonly Track[] }, margin: number): Point[] | null {
  const span = around([w.from.box, w.to.box])
  const inside = (r: Rect) => r.x + r.w > span.x - margin && r.x < span.x + span.w + margin && r.y + r.h > span.y - margin && r.y < span.y + span.h + margin
  const own = (r: Rect) => same(r, w.from.box) || same(r, w.to.box)
  const near = boxes.filter((b) => inside(b))

  const xs = new Set<number>()
  const ys = new Set<number>()
  for (const b of near) {
    for (const d of BESIDE) {
      xs.add(b.x - d).add(b.x + b.w + d)
      ys.add(b.y - d).add(b.y + b.h + d)
    }
  }
  for (const e of [w.from, w.to]) {
    ys.add(centre(e).y)
    if (e.port === null) {
      xs.add(centre(e).x).add(e.box.x).add(e.box.x + e.box.w)
      ys.add(e.box.y).add(e.box.y + e.box.h)
    }
  }
  const X = [...xs].sort((a, b) => a - b)
  const Y = [...ys].sort((a, b) => a - b)
  const [nx, ny] = [X.length, Y.length]
  const xi = new Map(X.map((x, i) => [x, i]))
  const yi = new Map(Y.map((y, i) => [y, i]))
  const node = (x: number, y: number) => (xi.get(x) ?? 0) * ny + (yi.get(y) ?? 0)

  // Which steps of the grid are closed: right[n] is the step from n to the next x, down[n] to the next y.
  const right = new Float64Array(nx * ny).fill(1)
  const down = new Float64Array(nx * ny).fill(1)
  const range = (list: readonly number[], a: number, b: number): [number, number] => [firstAbove(list, a), firstAbove(list, b, true)]
  for (const b of near) {
    const c = own(b) ? 0 : CLEAR
    const [l, r, t, o] = [b.x - c, b.x + b.w + c, b.y - c, b.y + b.h + c]
    const [x0, x1] = range(X, l, r)
    const [y0, y1] = range(Y, t, o)
    for (let i = Math.max(0, x0 - 1); i < x1; i++) for (let j = y0; j < y1; j++) right[i * ny + j] = Infinity
    for (let i = x0; i < x1; i++) for (let j = Math.max(0, y0 - 1); j < y1; j++) down[i * ny + j] = Infinity
  }
  // Steps on which another line already runs cost more; on a line of the same link, less.
  for (const s of used.h) {
    const [y0, y1] = range(Y, s.at - NEAR, s.at + NEAR)
    if (y0 >= y1) continue
    const [x0, x1] = range(X, s.a - 0.5, s.b + 0.5)
    for (let j = y0; j < y1; j++) for (let i = x0; i < x1 - 1; i++) right[i * ny + j] = (right[i * ny + j] ?? 1) * (s.link === w.link ? (Y[j] === s.at ? COST.merged : COST.shared) : COST.shared)
  }
  for (const s of used.v) {
    const [x0, x1] = range(X, s.at - NEAR, s.at + NEAR)
    if (x0 >= x1) continue
    const [y0, y1] = range(Y, s.a - 0.5, s.b + 0.5)
    for (let i = x0; i < x1; i++) for (let j = y0; j < y1 - 1; j++) down[i * ny + j] = (down[i * ny + j] ?? 1) * (s.link === w.link ? (X[i] === s.at ? COST.merged : COST.shared) : COST.shared)
  }

  const doors = (e: End): Map<number, Point> => {
    const found = new Map<number, Point>()
    const { box, port } = e
    if (port !== null) {
      found.set(node(box.x - 13, port), { x: box.x, y: port })
      found.set(node(box.x + box.w + 13, port), { x: box.x + box.w, y: port })
      return found
    }
    const y = centre(e).y
    found.set(node(box.x - 13, y), { x: box.x, y })
    found.set(node(box.x + box.w + 13, y), { x: box.x + box.w, y })
    for (const x of X) {
      if (x < box.x + 12 || x > box.x + box.w - 12) continue
      found.set(node(x, box.y - 13), { x, y: box.y })
      found.set(node(x, box.y + box.h + 13), { x, y: box.y + box.h })
    }
    return found
  }
  const starts = doors(w.from)
  const goals = doors(w.to)
  const goalBox = around([...goals.keys()].map((n) => ({ x: X[Math.floor(n / ny)] ?? 0, y: Y[n % ny] ?? 0, w: 0, h: 0 })))

  // A state is a place and the direction of arrival: 0 along x, 1 along y.
  const cost = new Float64Array(nx * ny * 2).fill(Infinity)
  const before = new Int32Array(nx * ny * 2).fill(-1)
  const queue = new Heap()
  const guess = (n: number) => {
    const [x, y] = [X[Math.floor(n / ny)] ?? 0, Y[n % ny] ?? 0]
    return (Math.max(goalBox.x - x, 0, x - goalBox.x - goalBox.w) + Math.max(goalBox.y - y, 0, y - goalBox.y - goalBox.h)) * COST.merged
  }
  const direction = (at: Point, door: Point) => (at.y === door.y ? 0 : 1)
  const point = (n: number): Point => ({ x: X[Math.floor(n / ny)] ?? 0, y: Y[n % ny] ?? 0 })
  const blocked = (n: number, door: Point) => {
    const p = point(n)
    const stub: Rect = { x: Math.min(p.x, door.x), y: Math.min(p.y, door.y), w: Math.abs(p.x - door.x), h: Math.abs(p.y - door.y) }
    return near.some((b) => !own(b) && stub.x < b.x + b.w && b.x < stub.x + stub.w + 0.1 && stub.y < b.y + b.h && b.y < stub.y + stub.h + 0.1)
  }
  for (const [n, door] of starts) {
    if (blocked(n, door)) continue
    const s = n * 2 + direction(point(n), door)
    cost[s] = 0
    queue.push(s, guess(n))
  }
  for (;;) {
    const s = queue.pop()
    if (s === undefined) return null
    const n = s >> 1
    const d = s & 1
    const door = goals.get(n)
    const here = cost[s] ?? Infinity
    if (door && direction(point(n), door) === d && !blocked(n, door)) {
      const nodes = [n]
      for (let b = before[s] ?? -1; b >= 0; b = before[b] ?? -1) nodes.push(b >> 1)
      const path = nodes.reverse().map(point)
      return simple([starts.get(nodes[0] ?? -1) ?? centre(w.from), ...path, door])
    }
    const i = Math.floor(n / ny)
    const j = n % ny
    const go = (m: number, along: number, length: number, factor: number) => {
      const c = here + length * factor + (along === d ? 0 : COST.bend)
      const t = m * 2 + along
      if (c >= (cost[t] ?? Infinity)) return
      cost[t] = c
      before[t] = s
      queue.push(t, c + guess(m))
    }
    const [x, y] = [X[i] ?? 0, Y[j] ?? 0]
    if (i + 1 < nx) go(n + ny, 0, (X[i + 1] ?? 0) - x, right[n] ?? Infinity)
    if (i > 0) go(n - ny, 0, x - (X[i - 1] ?? 0), right[n - ny] ?? Infinity)
    if (j + 1 < ny) go(n + 1, 1, (Y[j + 1] ?? 0) - y, down[n] ?? Infinity)
    if (j > 0) go(n - 1, 1, y - (Y[j - 1] ?? 0), down[n - 1] ?? Infinity)
  }
}

/** The first place in a sorted list that is above the value (or not below it). */
function firstAbove(list: readonly number[], value: number, orEqual = false): number {
  let [a, b] = [0, list.length]
  while (a < b) {
    const m = (a + b) >> 1
    const x = list[m] ?? 0
    if (orEqual ? x >= value : x > value) b = m
    else a = m + 1
  }
  return a
}

/** Without the points that lie on a straight piece. */
function simple(path: readonly Point[]): Point[] {
  return path.filter((p, i) => {
    const [a, b] = [path[i - 1], path[i + 1]]
    return !a || !b || !((a.x === p.x && p.x === b.x) || (a.y === p.y && p.y === b.y))
  })
}

class Heap {
  private readonly items: { s: number; c: number }[] = []

  push(s: number, c: number) {
    const a = this.items
    let i = a.length
    a.push({ s, c })
    while (i > 0) {
      const up = (i - 1) >> 1
      const [x, y] = [a[i], a[up]]
      if (!x || !y || y.c <= x.c) break
      a[i] = y
      a[up] = x
      i = up
    }
  }

  pop(): number | undefined {
    const a = this.items
    const top = a[0]
    const last = a.pop()
    if (!top || !last) return undefined
    if (a.length === 0) return top.s
    a[0] = last
    for (let i = 0; ; ) {
      let least = i
      for (const k of [2 * i + 1, 2 * i + 2]) if ((a[k]?.c ?? Infinity) < (a[least]?.c ?? Infinity)) least = k
      if (least === i) return top.s
      const [x, y] = [a[i], a[least]]
      if (!x || !y) return top.s
      a[i] = y
      a[least] = x
      i = least
    }
  }
}
