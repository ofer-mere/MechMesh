import type { Action } from '../../shared/control.gen'

/**
 * The words of an event that this page understands. The list of actions comes from the engine; this says only whether
 * the page knows what it would send. Anything else is shown as text.
 */
const VERBS = new Set(['cut', 'restore', 'power_off', 'power_on', 'restart', 'unplug', 'plug_in', 'set'])
const BESIDE = new Set(['as', 'from'])
export function isKnown({ event }: Action): boolean {
  const names = Object.keys(event)
  return names.filter((n) => VERBS.has(n)).length === 1 && names.every((n) => VERBS.has(n) || BESIDE.has(n))
}
