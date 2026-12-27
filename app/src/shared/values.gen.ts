/* Made by scripts/make-types.mjs from proto/values.schema.json. Do not edit. */

/**
 * One thing of a project. The kind is needed beside the path, because a body and a part may have the same name.
 */
export type Thing =
  | {
      kind: 'project'
      /**
       * The project itself has no path.
       */
      path: ''
    }
  | {
      kind: 'part' | 'port' | 'link' | 'body'
      /**
       * As in the system view. port: the path of its part, a dot, and the name of the port: robot1/gps.uart. A counted name (joint, joint.can) means all copies.
       */
      path: string
    }
/**
 * Which value of a thing, as a list of names: ["settings", "rate"]. Never one text with dots, because a name can hold a dot itself.
 *
 * @minItems 1
 */
export type Key = [string, ...string[]]
/**
 * Who says the value. project: the project file, at this thing. all-copies: the project file, at the counted name. assembly: the definition of the assembly around the thing. type: the definition of the part or link, as its usual value. setting: it follows from another setting, such as a frequency from a channel number. nobody: there is no value. The system view uses four of these words with the same meaning; it says project for all-copies.
 */
export type From = 'project' | 'all-copies' | 'assembly' | 'type' | 'setting' | 'nobody'

/**
 * What a panel shows about each thing: every value that the thing can have, who says it, and whether an edit can change it. It describes the project as it is written, without any variant. Texts may come from strangers: show them as text, never as HTML.
 */
export interface Values {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'values-1'
  /**
   * false: the project could not be read, or its values are too many to send. 'things' is then empty, and nothing can be changed in a panel.
   */
  complete: boolean
  /**
   * One entry for each thing of the system view, and one for each counted name, which stands for all its copies. A port that an assembly hands on has the values of the port inside, and they are set there.
   */
  things: ThingValues[]
}
export interface ThingValues {
  on: Thing
  /**
   * Which entry of the library answer has the fields of this thing; for a port, the entry of its part. Inside an assembly it can differ from the type in the system view, which is written as in the file of the assembly. null: only the general fields count.
   */
  type: string | null
  /**
   * Each key at most once. For each key the library answer has a field that says what can be typed.
   */
  values: Value[]
}
export interface Value {
  key: Key
  /**
   * The value as a person would type it: 5Hz, 115200, true. A list has a comma between its values, and no brackets: 0.2m, 0m, 0.35m. At a counted name a text such as j$(index) stands as it is written, and at each copy it is worked out. null: no value.
   */
  text: string | null
  from: From
  can_set: boolean
  /**
   * One sentence, exactly when can_set is false.
   */
  why_not: string | null
  /**
   * The variants that set this value, and to what. An edit changes the project as written, so they still win in their variant.
   */
  variants: {
    variant: string
    text: string
  }[]
}
