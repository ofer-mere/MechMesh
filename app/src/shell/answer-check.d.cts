/** The form of answer-check.cjs, which scripts/make-validators.mjs writes from the schemas in proto/. */
import type { Answer, NewAnswer } from '../shared/edit.gen'
import type { Fits } from '../shared/fits.gen'
import type { Library } from '../shared/library.gen'

export interface Check<T = unknown> {
  (data: unknown): data is T
  errors?: { instancePath: string; message?: string }[] | null
}
type Or<T> = { ok: T } | { error: { text: string } }
export declare const view: Check
export declare const findings: Check
export declare const values: Check
export declare const files: Check
export declare const library: Check<Or<Library>>
export declare const fits: Check<Or<Fits>>
export declare const edit_Answer: Check<Answer>
export declare const edit_NewAnswer: Check<NewAnswer>
