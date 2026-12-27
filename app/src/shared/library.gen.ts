/* Made by scripts/make-types.mjs from proto/library.schema.json. Do not edit. */

/**
 * The answer to: what can be added to this project, and which values can each thing have? Texts come from libraries and may come from strangers: show them as text, never as HTML.
 */
export type LibraryAnswer =
  | {
      ok: Library
    }
  | {
      error: Error
    }
export type Word = string
/**
 * As it is written in this project: lib/gps-receiver. The word in front is the name that the project gives the library, so it differs from project to project.
 */
export type TypeName = string
/**
 * Which value of a thing, as a list of names: ["settings", "rate"]. Never one text with dots, because a name can hold a dot itself.
 *
 * @minItems 1
 */
export type Key = [string, ...string[]]
/**
 * Each key at most once, in the order in which to show them.
 */
export type Fields = Field[]

export interface Library {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'library-1'
  /**
   * What can travel through a port, and how to draw it. The class of a port or link in the system view is an id of this list.
   */
  classes: PortClass[]
  /**
   * Every type of part that can be placed, sorted by its type. Definitions that only serve as a base for others are left out.
   */
  parts: PartType[]
  /**
   * Every type of link, sorted by its type.
   */
  links: LinkType[]
  /**
   * The fields that do not depend on the type of the thing. For a key that stands in both places, the field of the type counts, because it knows more: the usual value, or the choices.
   */
  fields: {
    project: Fields
    body: Fields
    part: Fields
    port: Fields
    link: Fields
  }
}
export interface PortClass {
  id: Word
  /**
   * For people.
   */
  name: string
  /**
   * One sentence.
   */
  text: string
  /**
   * How to draw a link of this class. quiet: it stays in the background, because it says little about the network.
   */
  line: 'normal' | 'quiet'
  /**
   * Is there anything to say about how realistic such a link is?
   */
  shows_realism: boolean
}
export interface PartType {
  type: TypeName
  /**
   * For people: GPS receiver.
   */
  name: string
  /**
   * One sentence from the definition.
   */
  summary: string | null
  /**
   * Who makes the product. null: the definition does not say it, or it is no product.
   */
  maker: string | null
  /**
   * assembly: a group with parts inside.
   */
  kind: 'component' | 'assembly'
  /**
   * One word to sort a list of parts by. Any word may come.
   */
  group: Word
  /**
   * true: the definition says that all its values are invented.
   */
  placeholder_values: boolean
  /**
   * Of the usual way to run it. null: that way has no such label, or there is none.
   */
  realism: null | {
    /**
     * From low to high: format/vocabulary/realism.yaml.
     */
    lowest: 'none' | 'placeholder' | 'traffic' | 'behaviour'
    /**
     * From low to high: format/vocabulary/realism.yaml.
     */
    highest: 'none' | 'placeholder' | 'traffic' | 'behaviour'
    /**
     * How much is modelled for each aspect, if the definition says it one by one. Empty: one level for everything, and lowest and highest are equal.
     */
    aspects: {
      /**
       * The aspect: format/vocabulary/realism.yaml.
       */
      name: 'timing' | 'content' | 'conversation' | 'sharing' | 'faults'
      /**
       * From low to high: format/vocabulary/realism.yaml.
       */
      level: 'none' | 'placeholder' | 'traffic' | 'behaviour'
    }[]
    /**
     * How that was checked.
     */
    checked: 'not-checked' | 'documentation' | 'recordings' | 'real-device'
    /**
     * What the definition says is left out, in its words.
     */
    not_modelled: string[]
  }
  ports: PortOfType[]
  fields: Fields
}
export interface PortOfType {
  name: string
  /**
   * null: one port with this name. Else the ports are called name1, name2 and so on.
   */
  count: number | null
  /**
   * A port type of the vocabulary. null: an assembly hands on a port that is not there.
   */
  type: string | null
  /**
   * null: the type is not known, or it can be more than one.
   */
  class: Word | null
  /**
   * Only those about which this port says more than the general fields of a port.
   */
  fields: Fields
}
/**
 * What a panel needs to draw one input.
 */
export interface Field {
  /**
   * The key of the value. The name * stands for any one name: ["from", "*", "loss"] is the loss of what one end sends.
   */
  key: Key
  /**
   * One sentence for people.
   */
  help: string | null
  /**
   * What is typed: quantity (a number with a unit), whole, number, switch (true or false), choice (one of choices), text, position (three quantities), file, body (the name of a body), and others. A reader draws a kind that it does not know as a plain text input.
   */
  kind: Word
  /**
   * An example of a unit that fits: ms. null: no unit.
   */
  unit: string | null
  /**
   * What counts if nobody writes a value, as text. null: nothing.
   */
  default: string | null
  /**
   * The lowest value that is allowed.
   */
  least: string | null
  /**
   * The highest value that is allowed.
   */
  most: string | null
  /**
   * All values that are allowed. Empty: they cannot be listed.
   */
  choices: string[]
  /**
   * true: the thing cannot do without it, and nothing counts if nobody writes it.
   */
  needed: boolean
}
export interface LinkType {
  type: TypeName
  /**
   * For people: CAN bus.
   */
  name: string
  /**
   * One sentence from the definition.
   */
  summary: string | null
  /**
   * As for a part.
   */
  maker: string | null
  /**
   * As in the system view.
   */
  shape: 'cable' | 'bus' | 'air' | 'service'
  /**
   * true: the definition says that all its values are invented.
   */
  placeholder_values: boolean
  /**
   * Of the usual way to run it.
   */
  realism: null | {
    /**
     * From low to high: format/vocabulary/realism.yaml.
     */
    lowest: 'none' | 'placeholder' | 'traffic' | 'behaviour'
    /**
     * From low to high: format/vocabulary/realism.yaml.
     */
    highest: 'none' | 'placeholder' | 'traffic' | 'behaviour'
    /**
     * How much is modelled for each aspect, if the definition says it one by one. Empty: one level for everything, and lowest and highest are equal.
     */
    aspects: {
      /**
       * The aspect: format/vocabulary/realism.yaml.
       */
      name: 'timing' | 'content' | 'conversation' | 'sharing' | 'faults'
      /**
       * From low to high: format/vocabulary/realism.yaml.
       */
      level: 'none' | 'placeholder' | 'traffic' | 'behaviour'
    }[]
    /**
     * How that was checked.
     */
    checked: 'not-checked' | 'documentation' | 'recordings' | 'real-device'
    /**
     * What the definition says is left out, in its words.
     */
    not_modelled: string[]
  }
  fields: Fields
}
export interface Error {
  /**
   * A fixed word for programs: not-trusted
   */
  code: string
  /**
   * A sentence for the user.
   */
  text: string
}
