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

export type Row =
  /** What one port sent without a pause, as far as the records say so. */
  | { kind: 'sent'; key: string; time_ns: number; from: string; bytes: number[]; lost: ReadonlySet<number>; arrivals: Arrival[] }
  /** Something arrived, but the record of what was sent is not in the list any more. */
  | { kind: 'arrived'; key: string; time_ns: number; to: string; lost: number }
  | { kind: 'gap'; key: string; count: number }

/** A row never gets longer than this. */
export const LONGEST = 64

const bytesOf = (hex: string) => Array.from({ length: hex.length / 2 }, (_, i) => parseInt(hex.slice(i * 2, i * 2 + 2), 16))

interface Sent {
  row: Extract<Row, { kind: 'sent' }> & { lost: Set<number> }
  /** Where its bytes begin in the row. */
  at: number
}

/**
 * Turns the records of a link into rows. It knows nothing of the kind of link: an arrival belongs to what was sent with
 * the same number, and pieces are joined only where their own times say that one followed the other without a pause.
 */
export function rowsOf(entries: readonly Entry[]): Row[] {
  const rows: Row[] = []
  const sent = new Map<number, Sent>()
  /** For each sending port: the row that may go on, and which piece would continue it. */
  let going = new Map<string, { row: Sent['row']; run: number; next: number }>()
  entries.forEach((e, i) => {
    if ('left_out' in e) {
      rows.push({ kind: 'gap', key: `gap ${i}`, count: e.left_out })
      going = new Map()
    } else if ('tx' in e) {
      const { n, from, item, legs, time_ns } = e.tx
      const bytes = bytesOf(item.bytes.data)
      const { timing } = item.bytes
      const before = going.get(from)
      const joins = before && timing && before.run === timing.run_ns && before.next === timing.first && before.row.bytes.length + bytes.length <= LONGEST && legs.every((l, k) => before.row.arrivals[k]?.to === l.to)
      const row = joins ? before.row : { kind: 'sent' as const, key: `sent ${n}`, time_ns, from, bytes: [], lost: new Set<number>(), arrivals: legs.map((l) => ({ to: l.to, arrived: 0, lost: 0, open: 0, last_ns: 0 })) }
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
        rows.push({ kind: 'arrived', key: `arrived ${n} ${to}`, time_ns, to, lost: lost.length })
        return
      }
      for (const place of lost) of.row.lost.add(of.at + place)
      Object.assign(a, { open: a.open - 1, arrived: a.arrived + 1, lost: a.lost + lost.length, last_ns: Math.max(a.last_ns, time_ns) })
    }
  })
  return rows
}
