/* Made by scripts/make-types.mjs from proto/actions.schema.json. Do not edit. */

/**
 * What a person can do to each thing while a run goes on. The list is fixed for one run: it is made once when the run is prepared and does not change until the next start. A program that shows buttons has no list of its own: a new kind of fault in a definition appears here by itself. An action is done with the call act. Texts may come from strangers: show them as text, never as HTML.
 */
export interface Actions {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'actions-1'
  /**
   * In the order of the system view. A thing to which nothing can be done is not here.
   */
  things: ThingActions[]
}
export interface ThingActions {
  on: {
    kind: 'part' | 'port' | 'link'
    /**
     * The full name, as in the system view: robot1/gps, robot1/gps.uart.
     */
    path: string
  }
  /**
   * @minItems 1
   */
  actions: [Action, ...Action[]]
}
/**
 * The call act gets the event, with the text for `to` if there is a value, and with `for` if the person wants it.
 */
export interface Action {
  /**
   * Verb and thing, ready to send: {"cut": "can"} or {"set": "can.delay"}.
   */
  event: WrittenEvent
  /**
   * The sentence for the button: Cut the link.
   */
  label: string
  /**
   * true: `for` and a time may be added, and the action is undone after that time.
   */
  can_last: boolean
  /**
   * Given exactly when the event is a set: what the person must type for `to`.
   */
  value?: Field
}
/**
 * One event as it stands in a scenario of the project file, without at: {"cut": "can", "for": "2s"}. Each value is the text that a person would write there. The checker reads it, as it reads the project file. It takes effect as soon as possible; the answer is that moment, or one sentence that says why not, and then nothing has happened.
 */
export interface WrittenEvent {
  [k: string]: string
}
export interface Field {
  /**
   * The kind of quantity or the word of the vocabulary: time, share, frequency, switch, text, choice.
   */
  kind: string
  /**
   * As a person writes it, with its unit: 0ms
   */
  least?: string
  most?: string
  /**
   * Only one of these.
   *
   * @minItems 1
   */
  choices?: [string, ...string[]]
  /**
   * The value at the beginning of the run.
   */
  usual?: string
}
