// The run view and the forms of contract number 1: an item of any kind is shown, and what a schema allows is taken.
import { describe, expect, it } from 'vitest'
import type { Entry } from '../../src/shared/run'
import { form } from '../../src/shell/engine-client'
import { rowsOf } from '../../src/window/run/traffic'
import { itemKinds, leavesOf, sampleItems, samplesOf, sentItem } from '../samples'

const event = form('control_Event')
const traffic = (records: unknown[]) => ({ event: { traffic: { link: 'cable', records, skipped: 0 } } })
const items = sampleItems()
const rx = (n: number, lost: number[] = []): Entry => ({ rx: { link: 'cable', time_ns: 1000 * n + 5, n, to: 'b.x', lost } })

describe('items of every kind', () => {
  it('there is a sample of each kind of the schema', () => {
    expect([...new Set(items.flatMap((i) => Object.keys(i)))].sort()).toEqual(itemKinds().sort())
  })

  it.each(items.map((item) => [JSON.stringify(item).slice(0, 70), item] as const))('%s is taken and shown', (_, item) => {
    expect(event(traffic([sentItem(1, item)]))).toBe(true)
    const [row, ...more] = rowsOf([sentItem(1, item), rx(1)])
    expect(more).toEqual([])
    expect(row).toMatchObject({ time_ns: 1000, from: 'a.x', arrivals: [{ to: 'b.x', arrived: 1, open: 0, lost: 0, last_ns: 1005 }] })
    if ('bytes' in item) expect(row).toMatchObject({ kind: 'sent', bytes: [...Buffer.from(item.bytes.data, 'hex')] })
    else {
      if (row?.kind !== 'item') throw new Error('It has no row of its own.')
      expect(row.what).toBe(Object.keys(item)[0])
      expect(row.fields.map((f) => f.value)).toEqual(leavesOf(item))
    }
  })

  it('a kind that the schema does not know is refused, and the general way would show it without a change of the app', () => {
    const later = { smoke: { colour: 'white', rings: [1, 2], from: { chimney: true }, note: '', nothing: null, none: [] } }
    expect(event(traffic([sentItem(1, items[0])]))).toBe(true)
    expect(event(traffic([sentItem(1, later)]))).toBe(false)
    expect(rowsOf([sentItem(1, later)])).toMatchObject([{
      kind: 'item',
      what: 'smoke',
      fields: [['colour', 'white'], ['rings.0', '1'], ['rings.1', '2'], ['from.chimney', 'true'], ['note', '""'], ['nothing', 'null'], ['none', '[]']].map(([name, value]) => ({ name, value })),
    }])
  })

  it('an item that is sent again has a row and a key of its own, and says why', () => {
    const [again] = samplesOf('recording/record-line', 'good').filter((s) => s.name.endsWith('/tx-again.json')).map((s) => s.value as Extract<Entry, { tx: unknown }>)
    if (!again) throw new Error('The sample is gone.')
    const { attempt, tied_with, ...first } = again.tx
    const rows = rowsOf([{ tx: first }, again, { rx: { link: 'can', time_ns: 5000000001, n: again.tx.n, to: 'b.can', lost: [0] } }])
    expect(new Set(rows.map((r) => r.key)).size).toBe(2)
    expect(rows).toMatchObject([{ arrivals: [{ open: 1, lost: 0 }] }, { arrivals: [{ open: 0, lost: 1 }] }])
    const names = rows.map((r) => (r.kind === 'item' ? r.fields.filter((f) => /^(attempt|tied)/.test(f.name)) : []))
    expect(names).toEqual([[], [{ name: 'attempt', value: String(attempt) }, { name: 'tied_with.0', value: tied_with?.[0] }]])
  })

  it('bytes are not joined over an item of another kind', () => {
    const byte = (n: number, first: number) => sentItem(n, { bytes: { data: '55', timing: { run_ns: 1000, first, half_bits: 20, baud: 9600 } } })
    expect(rowsOf([byte(1, 0), byte(2, 1)])).toHaveLength(1)
    expect(rowsOf([byte(1, 0), sentItem(2, { level: 'low' }), byte(3, 1)]).map((r) => r.kind)).toEqual(['sent', 'item', 'sent'])
  })
})
