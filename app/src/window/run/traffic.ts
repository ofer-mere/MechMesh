import type { Entry } from '../../shared/run'

/** What became of a row at one receiver. */
export interface Arrival {
  to: string
  arrived: number
  lost: number
  /** Items that have not arrived yet, as far as the records say. */
  open: number
  /** The latest moment: when the last item arrived, or is expected. */
  last_ns: number
}

/** One fact about an item: the path of its name inside the item, and its value as text. */
export interface Field {
  name: string
  value: string
}

export type Row =
  /** What one port sent without a pause, as far as the records say so. */
  | { kind: 'sent'; key: string; time_ns: number; from: string; bytes: number[]; lost: ReadonlySet<number>; arrivals: Arrival[] }
  /** Anything that is not bytes, told by the names and values that it brings itself. */
  | { kind: 'item'; key: string; time_ns: number; from: string; what: string; fields: Field[]; arrivals: Arrival[] }
  /** Something arrived, but the record of what was sent is not in the list any more. */
  | { kind: 'arrived'; key: string; time_ns: number; to: string; lost: number }
  | { kind: 'gap'; key: string; count: number }

/** A row never gets longer than this. */
export const LONGEST = 64

const bytesOf = (hex: string) => Array.from({ length: hex.length / 2 }, (_, i) => parseInt(hex.slice(i * 2, i * 2 + 2), 16))

/**
 * The general way to show a value of which the app knows nothing: every value in it, with the path of its name.
 * {"data":{"data":"01"}} gives data.data = 01. A value without parts has the empty name.
 */
export function fieldsOf(value: unknown, name = ''): Field[] {
  const parts = typeof value === 'object' && value !== null ? Object.entries(value) : []
  if (parts.length > 0) return parts.flatMap(([k, v]) => fieldsOf(v, name === '' ? k : `${name}.${k}`))
  return [{ name, value: typeof value === 'string' && value !== '' ? value : JSON.stringify(value) }]
}

type BytesRow = Extract<Row, { kind: 'sent' }> & { lost: Set<number> }
interface Sent {
  row: BytesRow | Extract<Row, { kind: 'item' }>
  /** Where its bytes begin in the row. */
  at: number
}

/**
 * Turns the records of a link into rows. It knows nothing of the kind of link. Bytes are told apart, because a stream is
 * cut into pieces that a person wants to read as one; every other kind of item goes the general way. An arrival belongs to what was sent with
 * the same number, and pieces are joined only where their own times say that one followed the other without a pause.
 */
export function rowsOf(entries: readonly Entry[]): Row[] {
  const rows: Row[] = []
  const sent = new Map<number, Sent>()
  /** For each sending port: the row that may go on, and which piece would continue it. */
  let going = new Map<string, { row: BytesRow; run: number; next: number }>()
  entries.forEach((e, i) => {
    if ('left_out' in e) {
      rows.push({ kind: 'gap', key: `gap ${i}`, count: e.left_out })
      going = new Map()
    } else if ('tx' in e) {
      const { n, from, item, legs, time_ns, attempt, tied_with } = e.tx
      const key = `sent ${n} ${attempt ?? 0}` // an item that was not taken is sent again under its number
      const arrivals = legs.map((l) => ({ to: l.to, arrived: 0, lost: 0, open: 0, last_ns: 0 }))
      if (!('bytes' in item)) {
        const [what = '', value] = Object.entries(item)[0] ?? []
        const fields = [...fieldsOf(value), ...(attempt === undefined ? [] : fieldsOf(attempt, 'attempt')), ...(tied_with === undefined ? [] : fieldsOf(tied_with, 'tied_with'))]
        const row = { kind: 'item' as const, key, time_ns, from, what, fields, arrivals: arrivals.map((a, k) => ({ ...a, open: 1, last_ns: legs[k]?.planned_ns ?? 0 })) }
        rows.push(row)
        sent.set(n, { row, at: 0 })
        going.delete(from)
        return
      }
      const bytes = bytesOf(item.bytes.data)
      const { timing } = item.bytes
      const before = going.get(from)
      const joins = before && timing && before.run === timing.run_ns && before.next === timing.first && before.row.bytes.length + bytes.length <= LONGEST && legs.every((l, k) => before.row.arrivals[k]?.to === l.to)
      const row = joins ? before.row : { kind: 'sent' as const, key, time_ns, from, bytes: [], lost: new Set<number>(), arrivals }
      if (!joins) rows.push(row)
      sent.set(n, { row, at: row.bytes.length })
      row.bytes.push(...bytes)
      legs.forEach((l, k) => {
        const a = row.arrivals[k]
        if (a) Object.assign(a, { open: a.open + 1, last_ns: Math.max(a.last_ns, l.planned_ns) })
      })
      if (timing) going.set(from, { row, run: timing.run_ns, next: timing.first + bytes.length })
    } else {
      const { n, to, lost, time_ns } = e.rx
      const of = sent.get(n)
      const a = of?.row.arrivals.find((x) => x.to === to)
      if (!of || !a) {
        rows.push({ kind: 'arrived', key: `arrived ${n} ${to} ${time_ns}`, time_ns, to, lost: lost.length })
        return
      }
      if (of.row.kind === 'sent') for (const place of lost) of.row.lost.add(of.at + place)
      Object.assign(a, { open: a.open - 1, arrived: a.arrived + 1, lost: a.lost + lost.length, last_ns: Math.max(a.last_ns, time_ns) })
    }
  })
  return rows
}
