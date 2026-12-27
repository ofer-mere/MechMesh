import type { Answer } from '../shared/source'

/** A fault with a sentence for people, and beside it the words of the program, which we did not write. */
export class Fault extends Error {
  readonly details: string | undefined

  constructor(sentence: string, details = '') {
    super(sentence)
    this.details = details.slice(0, 600) || undefined
  }
}

/** What the page gets for a fault. */
export function answerOf(e: unknown): Answer<never> {
  const error = e instanceof Error ? e.message : String(e)
  return e instanceof Fault && e.details !== undefined ? { error, details: e.details } : { error }
}
