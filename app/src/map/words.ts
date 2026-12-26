import type { Finding, Findings } from '../shared/findings.gen'
import type { Body, Link, Part, Realism, Value, Way } from '../shared/system-view.gen'

export type Level = Finding['level']

/** From the worst to the least. The words of the count are those of the command line. */
export const LEVELS: readonly { level: Level; count: string; title: string; one: string }[] = [
  { level: 'error', count: 'errors', title: 'Errors', one: 'Error' },
  { level: 'warning', count: 'warnings', title: 'Warnings', one: 'Warning' },
  { level: 'not-checked', count: 'not checked', title: 'Not checked', one: 'Not checked' },
  { level: 'placeholder', count: 'about invented values', title: 'About invented values', one: 'About invented values' },
  { level: 'notice', count: 'to know', title: 'To know', one: 'To know' },
  { level: 'accepted', count: 'accepted', title: 'Accepted', one: 'Accepted' },
]

export const MEANING: Record<Level, string> = {
  error: 'Something does not fit, or a file cannot be understood',
  warning: 'Probably a mistake, but the file can be used',
  'not-checked': 'A fact is missing, so nobody knows. This never counts as passed',
  placeholder: 'Invented values stand in the place of real ones',
  notice: 'Nothing is wrong, but you should know it',
  accepted: 'The project accepted this finding and says why',
}

const rank = new Map(LEVELS.map((l, i) => [l.level, i]))

export function worst(levels: Iterable<Level>): Level | null {
  let best: Level | null = null
  for (const l of levels) if (best === null || (rank.get(l) ?? 9) < (rank.get(best) ?? 9)) best = l
  return best
}

/** The last line of the command line. */
export const countLine = (counts: Findings['counts']) =>
  LEVELS.filter((l) => l.level !== 'accepted')
    .map((l) => `${counts[l.level]} ${l.count}`)
    .join(', ')

const lastWord = (path: string) => path.slice(path.lastIndexOf('/') + 1)
export const nameOf = (thing: { path: string; label: string | null }) => thing.label ?? lastWord(thing.path)

export const kindOf = (part: Part) =>
  part.type_name ?? (part.kind === 'unknown' ? 'Not described yet' : `${part.type} was not found`)

const CHECKED: Record<NonNullable<Realism>['checked'], string> = {
  'not-checked': 'not checked',
  documentation: 'checked against documents',
  recordings: 'checked against recordings',
  'real-device': 'checked against the real device',
}

/** How realistic a part or link is, in a few words. */
export function realismWords(way: Way, realism: Realism): { model: string; checked: string | null } {
  if (realism) return { model: realism.lowest === realism.highest ? realism.lowest : `${realism.lowest} to ${realism.highest}`, checked: CHECKED[realism.checked] }
  if (way === null) return { model: 'silent in a run', checked: null }
  if (way.kind === 'real') return { model: 'the real device', checked: null }
  if (way.kind === 'replay') return { model: 'a recording', checked: null }
  if (way.kind === 'left-out') return { model: 'left out of the run', checked: null }
  return { model: 'not known', checked: null }
}

export const WAY: Record<NonNullable<Way>['kind'], string> = {
  model: 'a model',
  program: 'real programs on Linux',
  stepped: 'an outside simulator',
  replay: 'a recording',
  real: 'the real device',
  'left-out': 'left out of the run',
  'not-found': 'this way does not exist',
}

export const SHAPE: Record<Link['shape'], string> = { cable: 'Cable', bus: 'Bus', air: 'Shared air', service: 'Service' }

/** The words on a row of a box: what the project says about this port, else its type. */
export function portHint(port: { type: string; values: readonly Value[] }): string {
  const own = port.values.filter((v) => v.from === 'project' || v.from === 'assembly')
  const first = own.find((v) => v.name === 'address') ?? own[0]
  if (!first) return port.type
  return /^-?[\d.]+$/.test(first.text) ? `${first.name} ${first.text}` : first.text
}

/** What moves a body, in a few words. */
export function motionWords({ motion, moved_by, attached_to }: Body): string {
  const on = attached_to === null ? '' : `, on ${attached_to}`
  if (motion === 'moved') return `moved by ${moved_by ?? 'nobody'}${on}`
  if (motion === 'not-said') return `nobody says what moves it${on}`
  return attached_to === null ? 'stands still' : `fixed on ${attached_to}` // it moves when that body moves
}
