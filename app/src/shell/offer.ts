import type { Actions, WrittenEvent } from '../shared/control.gen'

/** The longest text that a person can type for a value or a time. */
const LONGEST = 200

/** The same event gives the same text, in whatever order its names stand. */
const textOf = (event: object) => JSON.stringify(Object.entries(event).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
const isObject = (x: unknown): x is Record<string, unknown> => typeof x === 'object' && x !== null && !Array.isArray(x)

function typed(text: unknown, what: string): string {
  if (typeof text !== 'string' || text.trim() === '') throw new Error(`Type ${what} first.`)
  if (text.length > LONGEST || /\p{Cc}/u.test(text)) throw new Error(`This is not ${what}: it is too long, or it holds signs that cannot be typed.`)
  return text
}

/**
 * What the engine offered in its form actions-1. The page can ask for these actions and for nothing else, and it can add
 * only what the action allows. Whether the typed texts mean something is for the engine to say.
 */
export class Offer {
  private readonly actions = new Map<string, { event: WrittenEvent; wantsValue: boolean; canLast: boolean }>()

  constructor({ things }: Actions) {
    for (const { actions } of things) for (const a of actions) this.actions.set(textOf(a.event), { event: a.event, wantsValue: a.value !== undefined, canLast: a.can_last })
  }

  /** The event for the call act, or an error with a sentence. */
  eventFor(wish: unknown): WrittenEvent {
    if (!isObject(wish) || !isObject(wish['event']) || Object.keys(wish).some((k) => !['event', 'to', 'for'].includes(k))) throw new Error('This cannot be done: the wish does not have the right form.')
    const found = this.actions.get(textOf(wish['event']))
    if (!found) throw new Error('The engine did not offer this action, so it was not sent.')
    const { to, for: lasts } = wish
    if (!found.wantsValue && to !== undefined) throw new Error('This action takes no value.')
    if (!found.canLast && lasts !== undefined) throw new Error('This action cannot be undone after a time.')
    return { ...found.event, ...(found.wantsValue ? { to: typed(to, 'a value') } : {}), ...(lasts === undefined ? {} : { for: typed(lasts, 'a time') }) }
  }
}
