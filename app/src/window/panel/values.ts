// What the panel shows about one thing, and what it sends when a person has typed something. No React here.
//
// The values come from the answer `values-1`, and how to type each one from the answer `library-1`. Nothing in this
// file knows the name of a value, a part or a port: a new one needs no change here.
import type { Thing as Chosen } from '../../map/things'
import type { Finding } from '../../shared/findings.gen'
import type { Library, Operation, Values } from '../../shared/editing'
import type { Field } from '../../shared/library.gen'
import type { From, Key, Thing, Value } from '../../shared/values.gen'

export interface Row {
  /** Different for every row of a thing. */
  id: string
  /** The last word of the key: what stands before the input. */
  name: string
  /** The name of the same value in the system view: rate, world.origin.latitude. */
  fact: string
  value: Value
  field: Field
}

export interface Group {
  id: string
  /** The words that all keys of the group begin with. Empty: values that stand directly at the thing. */
  key: string[]
  /**
   * The values are sent together, when the person leaves the group. They stand deeper than others, below one name,
   * and the file format can ask for some of them together: latitude and longitude.
   */
  together: boolean
  rows: Row[]
}

/** The same thing in the stricter words of the edit request: the project has an empty path. */
export const exact = ({ kind, path }: Chosen): Thing => (kind === 'project' ? { kind, path: '' } : { kind, path })

const same = (a: Chosen, b: Chosen) => a.kind === b.kind && a.path === b.path
const fits = (pattern: readonly string[], key: readonly string[]) => pattern.length === key.length && pattern.every((word, i) => word === '*' || word === key[i])

/** Fields of the type first, because they know more. In the end a plain text input: also a value without a field can be typed. */
function fieldFor(key: Key, lists: readonly (readonly Field[])[]): Field {
  for (const list of lists) {
    const found = list.find((f) => f.key.join('\n') === key.join('\n')) ?? list.find((f) => fits(f.key, key))
    if (found) return found
  }
  return { key, help: null, kind: 'text', unit: null, default: null, least: null, most: null, choices: [], needed: false }
}

function fieldLists(library: Library | null, on: Chosen, type: string | null): Field[][] {
  if (!library) return []
  const general = library.fields[on.kind]
  const part = library.parts.find((p) => p.type === type)
  if (on.kind === 'port') {
    const name = on.path.slice(on.path.lastIndexOf('.') + 1)
    const port = part?.ports.find((p) => (p.count === null ? p.name === name : name.startsWith(p.name) && /^\d*$/.test(name.slice(p.name.length))))
    return [port?.fields ?? [], general]
  }
  const own = on.kind === 'link' ? library.links.find((l) => l.type === type) : part
  return [own?.fields ?? [], general]
}

/** null: nothing is known about the values of this thing, so it can only be looked at. */
export function groupsOf(values: Values | null, library: Library | null, on: Chosen): Group[] | null {
  const thing = values?.things.find((t) => same(t.on, on))
  if (!thing) return null
  const lists = fieldLists(library, on, thing.type)
  const groups = new Map<string, Group>()
  for (const value of thing.values) {
    const above = value.key.slice(0, -1)
    const id = JSON.stringify(above)
    const group = groups.get(id) ?? { id, key: above, together: above.length > 1, rows: [] }
    groups.set(id, group)
    group.rows.push({ id: JSON.stringify(value.key), name: value.key.at(-1) ?? '', fact: factOf(value.key), value, field: fieldFor(value.key, lists) })
  }
  return [...groups.values()]
}

/** The system view leaves the word "settings" out of its names. */
const factOf = (key: Key) => (key[0] === 'settings' && key.length > 1 ? key.slice(1) : key).join('.')

/** The value is written in the project at this very thing, so it can also be taken out there. */
export const isOwn = (value: Value) => value.from === 'project' && value.text !== null

export const ORIGIN: Record<From, string> = {
  project: 'written in the project',
  'all-copies': 'written for all copies',
  assembly: 'written in the assembly',
  type: 'factory value',
  setting: 'follows from a setting',
  nobody: 'not set',
}

/** What may be typed, in a few words. null: there is nothing to say. */
export function hintOf({ least, most, unit }: Field): string | null {
  if (least !== null && most !== null) return `${least} to ${most}`
  if (least !== null) return `at least ${least}`
  if (most !== null) return `at most ${most}`
  return unit === null ? null : `with a unit, such as ${unit}`
}

/** An empty input means: take the value out of the project, so that the usual one counts again. */
export function opsFor(on: Thing, group: Group, typed: Readonly<Record<string, string>>): Operation[] {
  const sets: Operation[] = []
  const out: Row[] = []
  for (const row of group.rows) {
    const text = typed[row.id]
    if (text === undefined || text === (isOwn(row.value) ? row.value.text : '')) continue
    if (text === '') out.push(row)
    else sets.push({ set: { on, key: row.value.key, typed: text } })
  }
  const own = group.rows.filter((row) => isOwn(row.value))
  // Values that need each other cannot be taken out one after another, so the name above them goes.
  if (group.together && sets.length === 0 && out.length > 1 && out.length === own.length) return [{ unset: { on, key: group.key as Key } }]
  return [...sets, ...out.map((row) => ({ unset: { on, key: row.value.key } }))]
}

/** Takes all that is written of a group out of the project. */
export const emptied = (group: Group) => Object.fromEntries(group.rows.filter((r) => isOwn(r.value)).map((r) => [r.id, '']))

/** The findings about one value. The checker names it in the place, or as the first word of its sentence. */
export function findingsAt(row: Row, all: readonly Row[], on: Chosen, findings: readonly Finding[]): Finding[] {
  const place = [...(on.path === '' ? [] : [on.path]), ...row.value.key].join('.')
  const alike = all.filter((r) => r.name === row.name && isOwn(r.value))
  return findings.filter((f) => same(f.on, on) && (f.place === place || (f.text.startsWith(`${row.name}: `) && (alike.length === 0 || alike.includes(row)))))
}

/** The key of the project that the sentence of a finding names, for example world.origin. */
export function namedKey(text: string, project: readonly Group[] | null): string | null {
  const words = new Set(text.split(/[^\w.]+/).map((w) => w.replace(/\.+$/, '')))
  return project?.map((g) => g.key.join('.')).find((name) => name.includes('.') && [...words].some((w) => w === name || w.startsWith(`${name}.`))) ?? null
}
