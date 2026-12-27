/** The form of answer-check.cjs, which scripts/make-validators.mjs writes from the schemas in proto/. */
export interface Check {
  (data: unknown): boolean
  errors?: { instancePath: string; message?: string }[] | null
}
export declare const view: Check
export declare const findings: Check
export declare const values: Check
export declare const files: Check
export declare const library: Check
export declare const fits: Check
export declare const edit_Answer: Check
export declare const edit_NewAnswer: Check
