import type { Place } from '../../shared/control.gen'

// The drawing of the top view: where a point of the world is on the screen. It moves no body: all places come from the
// engine, in metres, x to the east and y to the north.

export interface Bounds {
  west: number
  east: number
  south: number
  north: number
}
/** What the window looks at: the point in its middle, and how many pixels a metre has. */
export interface Camera {
  x: number
  y: number
  scale: number
}
export interface Room {
  w: number
  h: number
}

/** Farther away nothing is drawn: the numbers of a picture are not exact enough there. Ten million km. */
export const FAR = 1e10
export const canDraw = ([x, y]: Place) => Math.abs(x) <= FAR && Math.abs(y) <= FAR

export function boundsOf(places: Iterable<Place>): Bounds | null {
  let b: Bounds | null = null
  for (const p of places) {
    if (!canDraw(p)) continue
    const [x, y] = p
    b = b === null ? { west: x, east: x, south: y, north: y } : { west: Math.min(b.west, x), east: Math.max(b.east, x), south: Math.min(b.south, y), north: Math.max(b.north, y) }
  }
  return b
}

/**
 * The bounds that the picture is fitted to. They only grow, and then by a fifth more than needed, so the picture does not
 * change its scale ten times a second while a body moves away.
 */
export function grown(old: Bounds | null, now: Bounds | null): Bounds | null {
  if (now === null || old === null) return now ?? old
  if (now.west >= old.west && now.east <= old.east && now.south >= old.south && now.north <= old.north) return old
  const [west, east] = [Math.min(old.west, now.west), Math.max(old.east, now.east)]
  const [south, north] = [Math.min(old.south, now.south), Math.max(old.north, now.north)]
  const more = Math.max(east - west, north - south) / 5
  return { west: west < old.west ? west - more : west, east: east > old.east ? east + more : east, south: south < old.south ? south - more : south, north: north > old.north ? north + more : north }
}

const LEAST = 1e-9
const MOST = 1e5
export const zoomed = (c: Camera, by: number): Camera => ({ ...c, scale: Math.min(MOST, Math.max(LEAST, c.scale * by)) })

/** All of it in the window, with room for names at the edge. A single point gets ten metres around it. */
export function fit(b: Bounds | null, { w, h }: Room): Camera {
  if (b === null) return { x: 0, y: 0, scale: Math.min(w, h) / 20 }
  const [wide, high] = [Math.max(b.east - b.west, 1e-3), Math.max(b.north - b.south, 1e-3)]
  const isPoint = wide <= 1e-3 && high <= 1e-3
  const scale = Math.min(Math.max(w - 140, w / 2) / (isPoint ? 10 : wide), Math.max(h - 110, h / 2) / (isPoint ? 10 : high))
  return zoomed({ x: (b.west + b.east) / 2, y: (b.south + b.north) / 2, scale }, 1)
}

export const toScreen = ([x, y]: Place, c: Camera, { w, h }: Room) => ({ x: w / 2 + (x - c.x) * c.scale, y: h / 2 - (y - c.y) * c.scale })

/** The round length (1, 2 or 5 and noughts, in metres) that is at most `pixels` long. */
export function roundLength(scale: number, pixels: number): number {
  const most = pixels / scale
  const ten = 10 ** Math.floor(Math.log10(most))
  return ([5, 2, 1].find((n) => n * ten <= most * (1 + 1e-9)) ?? 1) * ten
}
export const lengthWords = (m: number) => (m >= 1000 ? `${Number((m / 1000).toPrecision(3))} km` : m >= 1 ? `${Number(m.toPrecision(3))} m` : m >= 0.01 ? `${Number((m * 100).toPrecision(3))} cm` : `${Number((m * 1000).toPrecision(3))} mm`)

/** Where the lines of the grid stand in one direction, as places in the world. */
export function gridLines(middle: number, pixels: number, scale: number, step: number): number[] {
  const first = Math.ceil((middle - pixels / 2 / scale) / step)
  const last = Math.floor((middle + pixels / 2 / scale) / step)
  return Array.from({ length: Math.max(0, Math.min(200, last - first + 1)) }, (_, i) => (first + i) * step)
}
