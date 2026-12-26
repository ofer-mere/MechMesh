/* Made by scripts/make-types.mjs from proto/findings.schema.json. Do not edit. */

/**
 * What the checker found in one project, for the project as written and for each of its variants. The command line prints each finding as level[rule] FILE:LINE [VARIANT] PLACE: TEXT, and leaves out what is null or empty.
 */
export interface Findings {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'findings-1'
  /**
   * The project file that was checked, as in SystemView.project.file.
   */
  file: string
  /**
   * How many findings of each level. The same numbers as in the last line of the command line. That line does not name the accepted ones.
   */
  counts: {
    /**
     * Something does not fit, or a file cannot be understood.
     */
    error: number
    /**
     * Probably a mistake, but the file can be used.
     */
    warning: number
    /**
     * A fact is missing, so nobody knows. This never counts as passed.
     */
    'not-checked': number
    /**
     * Invented values stand in the place of real ones.
     */
    placeholder: number
    /**
     * Nothing is wrong, but people should know it.
     */
    notice: number
    /**
     * The project accepted the finding and says why.
     */
    accepted: number
  }
  /**
   * In the order of the command line.
   */
  findings: Finding[]
}
export interface Finding {
  /**
   * See docs/checker/README.md.
   */
  level: 'error' | 'warning' | 'not-checked' | 'placeholder' | 'notice' | 'accepted'
  /**
   * The name of the rule, for example must-match.
   */
  rule: string
  /**
   * One sentence for people. It may hold text from the project file: show it as text, never as HTML.
   */
  text: string
  /**
   * The file with the mistake. It can be another file than the project, such as a definition or the layout file. null: the checker names only a definition; 'place' then holds its name.
   */
  file: string | null
  /**
   * null if the checker does not know it. Today only the first two steps, reading and shape, know it.
   */
  line: number | null
  /**
   * null: the project as written. Else the finding was made with this variant.
   */
  variant: string | null
  /**
   * The exact place, in the words of the command line: gps.uart.baud, or scenarios.one.events[1]. Empty: the whole file.
   */
  place: string
  /**
   * The thing on the map that this finding is about, or that holds the exact place. It always exists in the system view.
   */
  on: {
    /**
     * Needed beside the path, because a body and a part may have the same name. project: about no single thing on the map (a scenario, the world, a file).
     */
    kind: 'project' | 'part' | 'port' | 'link' | 'body'
    /**
     * project: empty. port: the path of its part, a dot, and the name of the port: robot1/gps.uart. Port names hold no dot. Else the path as in the system view.
     */
    path: string
  }
}
