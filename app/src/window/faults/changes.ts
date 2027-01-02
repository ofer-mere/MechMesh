import type { Happening } from '../../shared/run'
import type { Thing } from '../../map/things'
import { valueText } from '../run/words'

/** What was done to a thing, in words. */
export interface Told {
  /** null: a note, which is about no single thing. */
  on: Thing | null
  /** Which property of the thing: two changes of one property follow each other. */
  what: string
  words: string
  /** The thing is as it was before: repaired, plugged in, started again. */
  isBack: boolean
  /** The part begins anew, also if it had power. */
  isRestart?: true
}

type Does = Happening['does']
type Value = Parameters<typeof valueText>[0]
const set = (key: string, value: Value) => ({ what: `value ${key}`, words: `${key} set to ${valueText(value)}`, isBack: false })
const plug = (port: string, inside: boolean): Told => ({ on: { kind: 'port', path: port }, what: 'plug', words: inside ? 'plug put in' : 'plug pulled out', isBack: inside })

/** One change in words. Every kind that the form happened knows is here; the compiler looks for one that is forgotten. */
export function tell(does: Does): Told {
  if ('note' in does) return { on: null, what: 'note', words: does.note.text, isBack: false }
  if ('port' in does) {
    const { port, change } = does.port
    return 'plug' in change ? plug(port, change.plug.inside) : { on: { kind: 'port', path: port }, ...set(change.value.key, change.value.value) }
  }
  if ('part' in does) {
    const { part, change } = does.part
    const { key, value } = 'setting' in change ? change.setting : change.fault
    return { on: { kind: 'part', path: part }, ...set(key, value) }
  }
  if ('link' in does) return tellLink(does.link)
  if ('restart' in does) return { on: { kind: 'part', path: does.restart.part }, what: 'supply', words: 'started again', isBack: true, isRestart: true }
  const { part, on } = does.power
  return { on: { kind: 'part', path: part }, what: 'supply', words: on ? 'switched on' : 'switched off', isBack: on }
}

function tellLink({ link, change }: Extract<Does, { link: unknown }>['link']): Told {
  const on = { kind: 'link', path: link } as const
  if (change === 'cut') return { on, what: 'cut', words: 'cut', isBack: false }
  if (change === 'restore') return { on, what: 'cut', words: 'repaired', isBack: true }
  if ('plug' in change) return plug(change.plug.port, change.plug.inside)
  if ('port_value' in change) return { on: { kind: 'port', path: change.port_value.port }, ...set(change.port_value.key, change.port_value.value) }
  if ('set' in change) {
    const { key, value, from } = change.set
    const sender = from === undefined ? '' : ` for what ${'port' in from ? from.port : from.side} sends`
    return { on, what: `value ${key}${sender}`, words: `${key} set to ${valueText(value)}${sender}`, isBack: false }
  }
  const { port, on: isFed } = change.power
  return { on, what: `supply at ${port}`, words: isFed ? `${port}: power is back` : `${port}: no power`, isBack: isFed }
}

/** The newest change of one property of one thing. */
export interface Change extends Told {
  on: Thing
  at_ns: number
  number: number
  /** The change that holds again when this one is undone. */
  before: Change | null
  /**
   * For the supply of a part: when it last began anew, as far as it was told. null: never. Switching on a part that has
   * power starts nothing, also if the part has crashed.
   */
  began_ns: number | null
}
export type Changes = ReadonlyMap<string, Change>

/**
 * Keeps the newest change of each property. It is what was told, and not what holds now: news can be left out, so nobody
 * may show it as the present value. What is undone is gone again, and the change before it comes back: two changes of
 * one property never overlap, so one step back is enough.
 */
export function withChanges(changes: Changes, news: readonly Happening[]): Changes {
  const out = new Map(changes)
  for (const { time_ns, number, phase, does } of news) {
    const { on, ...told } = tell(does)
    if (on === null) continue
    const id = `${on.kind}:${on.path} ${told.what}`
    const last = out.get(id)
    if (phase === 'undo' && !told.isBack && told.what !== 'supply') {
      if (last?.number === number && last.before) out.set(id, last.before)
      else out.delete(id)
      continue
    }
    const before = last === undefined ? null : last.number === number ? last.before : { ...last, before: null }
    const begins = told.isRestart === true || (told.isBack && last?.isBack === false)
    out.set(id, { on, ...told, at_ns: time_ns, number, before, began_ns: begins ? time_ns : (last?.began_ns ?? null) })
  }
  return out
}
