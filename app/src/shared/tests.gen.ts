/* Made by scripts/make-types.mjs from proto/tests.schema.json. Do not edit. */

/**
 * What the command mechmesh test leaves behind, tests.json: one entry for each scenario that ran.
 */
export interface Tests {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'tests-1'
  /**
   * In the order in which they ran.
   */
  scenarios: ScenarioResult[]
}
export interface ScenarioResult {
  /**
   * The name of the scenario. Empty if the project ran without one: then its report has no `scenario`, and that counts as the empty name.
   */
  name: string
  /**
   * Where its recording and its report lie, seen from the folder of tests.json.
   */
  folder: string
  /**
   * Missing: the run could not begin or did not end. That is not passed.
   */
  verdict?:
    /**
     * stopped: the user stopped the run before its end, and until then nothing had failed.
     */
    'passed' | 'failed' | 'stopped'
  /**
   * crashed: a part crashed that expect_crash does not name. The two about tests count only if nothing else failed.
   */
  reason?: 'crashed' | 'refused' | 'no-answer' | 'message-too-long' | 'link-failed' | 'test-failed' | 'test-invalid'
  /**
   * A sentence for the user, if it did not pass.
   */
  text?: string
}
