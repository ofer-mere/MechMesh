// The drawing of the top view and the order of the report: pure functions, looked at without a window.
import { describe, expect, it } from 'vitest'
import type { Report } from '../../src/shared/control.gen'
import { labelWords, notModelled } from '../../src/window/report/gather'
import { boundsOf, canDraw, fit, gridLines, grown, lengthWords, roundLength, toScreen, zoomed } from '../../src/window/top/plane'

const ROOM = { w: 800, h: 600 }

describe('the top view', () => {
  it('draws east to the right and north up', () => {
    const camera = { x: 0, y: 0, scale: 10 }
    expect(toScreen([0, 0, 0, 0], camera, ROOM)).toEqual({ x: 400, y: 300 })
    expect(toScreen([5, 2, 9, 0], camera, ROOM)).toEqual({ x: 450, y: 280 })
  })
  it('fits every body into the window, also far from the middle of the world and for one body alone', () => {
    for (const places of [[[0, 0, 0, 0], [100, 3, 0, 0]], [[5e6, 5e6, 0, 0], [5e6 + 1, 5e6 + 40, 0, 0]], [[7, 7, 0, 0]], [[-1e9, 0, 0, 0], [1e9, 1e9, 0, 0]]] as [number, number, number, number][][]) {
      const camera = fit(boundsOf(places), ROOM)
      for (const p of places) {
        const { x, y } = toScreen(p, camera, ROOM)
        expect(x > 20 && x < 780 && y > 20 && y < 580, JSON.stringify([p, x, y])).toBe(true)
      }
    }
    expect(Number.isFinite(fit(null, ROOM).scale)).toBe(true)
  })
  it('does not draw what is too far away or no number', () => {
    expect([canDraw([1e11, 0, 0, 0]), canDraw([NaN, 0, 0, 0]), canDraw([1e9, -1e9, 0, 0])]).toEqual([false, false, true])
    expect(boundsOf([[1e300, 0, 0, 0]])).toBeNull()
  })
  it('keeps its picture while a body stays inside, and grows by more than needed', () => {
    const b = { west: 0, east: 10, south: 0, north: 10 }
    expect(grown(b, { west: 2, east: 9, south: 1, north: 10 })).toBe(b)
    expect(grown(b, { west: 2, east: 11, south: 1, north: 10 })?.east).toBeGreaterThan(11)
  })
  it('has a scale in round lengths, and a grid that stays in the window', () => {
    for (let scale = 1e-9; scale < 1e6; scale *= 3.7) {
      const m = roundLength(scale, 140)
      expect(m * scale).toBeLessThanOrEqual(140.001)
      expect(m * scale).toBeGreaterThan(50)
      const lines = gridLines(12345, 800, scale, m)
      expect(lines.length).toBeLessThan(20)
      for (const l of lines) expect(Math.abs(l - 12345) * scale).toBeLessThanOrEqual(400.01)
    }
    expect([lengthWords(2000), lengthWords(5), lengthWords(0.2), lengthWords(0.005)]).toEqual(['2 km', '5 m', '20 cm', '5 mm'])
    expect(zoomed({ x: 0, y: 0, scale: 1 }, 1e99).scale).toBeLessThan(1e6)
  })
})

describe('the report', () => {
  it('turns "not modelled" around and leaves nothing out', () => {
    const realism: Report['realism'] = {
      parts: { a: { modelled: 'traffic', not_modelled: ['heat', 'heat', 'noise'] }, b: { modelled: { conversation: 'traffic', content: 'cheese' }, not_modelled: ['heat'] } },
      links: { a: { modelled: 'traffic', not_modelled: ['noise'] } },
    }
    expect(notModelled(realism)).toEqual([
      { what: 'heat', of: [{ kind: 'part', path: 'a' }, { kind: 'part', path: 'b' }] },
      { what: 'noise', of: [{ kind: 'part', path: 'a' }, { kind: 'link', path: 'a' }] },
    ])
    expect(labelWords(realism.parts['b']?.modelled ?? 'none')).toBe('conversation: traffic, content: cheese')
  })
})
