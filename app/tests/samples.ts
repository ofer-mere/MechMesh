// The samples of proto/samples, read where they lie, so that a new kind of item is tested here as soon as it has a sample.
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Entry, LinkRecord } from '../src/shared/run'

const PROTO = resolve(__dirname, '../../proto')
const read = (file: string) => JSON.parse(readFileSync(file, 'utf8')) as unknown
type Item = Extract<LinkRecord, { tx: unknown }>['tx']['item']

/** The samples of one form from all milestones: samplesOf('control/event', 'good'). */
export function samplesOf(form: string, kind: 'good' | 'bad'): { name: string; value: unknown }[] {
  return readdirSync(resolve(PROTO, 'samples'), { withFileTypes: true })
    .map((m) => `${m.name}/${form}/${kind}`)
    .filter((folder) => existsSync(resolve(PROTO, 'samples', folder)))
    .flatMap((folder) => readdirSync(resolve(PROTO, 'samples', folder)).map((f) => ({ name: `${folder}/${f}`, value: read(resolve(PROTO, 'samples', folder, f)) })))
}

/** Every item that a good sample holds as a link carries it: in a record tx, or in an arrival at a part. */
export function sampleItems(): Item[] {
  const items: Item[] = []
  const look = (value: unknown, name: string) => {
    if (typeof value !== 'object' || value === null) return
    if ((name === 'tx' || name === 'arrivals') && 'item' in value) items.push(value.item as Item)
    for (const [k, v] of Object.entries(value)) look(v, Array.isArray(value) ? name : k)
  }
  for (const form of ['control/answer', 'control/event', 'recording/record-line', 'contract/to-part']) for (const s of samplesOf(form, 'good')) look(s.value, '')
  return [...new Map(items.map((i) => [JSON.stringify(i), i])).values()]
}

/** The names of all kinds of item, as the schema lists them. */
export const itemKinds = () => (read(resolve(PROTO, 'contract.schema.json')) as { $defs: { Item: { oneOf: { required: [string] }[] } } }).$defs.Item.oneOf.map((k) => k.required[0])

/** An item on its way from a.x to b.x, on the link that the tests watch. */
export const sentItem = (n: number, item: unknown): Entry => ({ tx: { time_ns: 1000 * n, link: 'cable', n, from: 'a.x', item, legs: [{ to: 'b.x', planned_ns: 1000 * n + 5 }] } }) as Entry

/** All single values in it, as text. */
export const leavesOf = (value: unknown): string[] => (typeof value === 'object' && value !== null ? Object.values(value).flatMap(leavesOf) : [String(value)])
