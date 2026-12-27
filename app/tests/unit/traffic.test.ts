import { describe, expect, it } from 'vitest'
import type { Entry } from '../../src/shared/run'
import { rowsOf } from '../../src/window/run/traffic'

type Tx = Extract<Entry, { tx: unknown }>['tx']
/** One byte as the engine reports it: number, moment, place in its run, legs. */
const tx = (n: number, data: string, timing?: Partial<NonNullable<Extract<Tx['item'], { bytes: unknown }>['bytes']['timing']>>, from = 'a.uart', to = ['b.uart']): Entry => {
  const time_ns = 1000 + n * 10
  return { tx: { link: 'l', time_ns, n, from, item: { bytes: { data, ...(timing ? { timing: { run_ns: 1000, first: n, of: 99, ...timing } } : {}) } }, legs: to.map((t) => ({ to: t, planned_ns: time_ns + 5 })) } } as unknown as Entry
}
const rx = (n: number, lost: number[] = [], to = 'b.uart'): Entry => ({ rx: { link: 'l', time_ns: 1005 + n * 10, n, to, lost } })
const T = {}

describe('rows of the traffic', () => {
  it('joins what followed without a pause, and says what became of it', () => {
    const [row, ...more] = rowsOf([tx(0, '68', T), rx(0), tx(1, '69', T), rx(1, [0]), tx(2, '0a', T)])
    expect(more).toEqual([])
    expect(row).toMatchObject({ kind: 'sent', from: 'a.uart', time_ns: 1000, bytes: [0x68, 0x69, 0x0a], lost: new Set([1]), arrivals: [{ to: 'b.uart', arrived: 2, lost: 1, open: 1, last_ns: 1025 }] })
  })

  it('does not join over a pause, a gap, another sender or a piece that is missing, nor without times', () => {
    const kinds = (e: Entry[]) => rowsOf(e).map((r) => (r.kind === 'sent' ? r.bytes.length : r.kind))
    expect(kinds([tx(0, '01', T), tx(1, '02', { run_ns: 1010 })])).toEqual([1, 1])
    expect(kinds([tx(0, '01', T), { left_out: 3 }, tx(1, '02', T)])).toEqual([1, 'gap', 1])
    expect(kinds([tx(0, '01', T), tx(1, '02', T, 'b.uart', ['a.uart'])])).toEqual([1, 1])
    expect(kinds([tx(0, '01', T), tx(2, '02', T)])).toEqual([1, 1])
    expect(kinds([tx(0, '0102'), tx(1, '03')])).toEqual([2, 1])
  })

  it('both directions at once stay apart, each in its own row', () => {
    const rows = rowsOf([tx(0, '01', T), tx(1, '0a', { run_ns: 1001, first: 0 }, 'b.uart', ['a.uart']), tx(2, '02', { first: 1 }), tx(3, '0b', { run_ns: 1001, first: 1 }, 'b.uart', ['a.uart'])])
    expect(rows.map((r) => (r.kind === 'sent' ? r.bytes : r.kind))).toEqual([[1, 2], [10, 11]])
  })

  it('an arrival whose sending was left out says so and invents nothing', () => {
    expect(rowsOf([{ left_out: 9 }, rx(4, [0])])).toMatchObject([{ kind: 'gap', count: 9 }, { kind: 'arrived', to: 'b.uart', lost: 1, time_ns: 1045 }])
  })

  it('several receivers have a fate each', () => {
    expect(rowsOf([tx(0, '01', T, 'a.uart', ['b.uart', 'c.uart']), rx(0, [0], 'c.uart')])).toMatchObject([{ arrivals: [{ to: 'b.uart', open: 1, lost: 0 }, { to: 'c.uart', open: 0, lost: 1 }] }])
  })

  it('a row does not grow without end', () => {
    const rows = rowsOf(Array.from({ length: 200 }, (_, i) => tx(i, '55', T)))
    expect(rows.map((r) => (r.kind === 'sent' ? r.bytes.length : 0))).toEqual([64, 64, 64, 8])
  })
})
