/* Made by scripts/make-types.mjs from proto/fits.schema.json. Do not edit. */

/**
 * The answer to: where may a link from this port end, and why not elsewhere? It speaks only about the new link and its two ends. What the link does to the whole system, such as power or addresses, comes as findings after it was made.
 */
export type FitsAnswer =
  | {
      ok: Fits
    }
  | {
      error: Error
    }
/**
 * sha256 over the bytes of the file. null: there is no such file.
 */
export type Fingerprint = string | null

export interface Fits {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'fits-1'
  /**
   * The port that was asked about.
   */
  from:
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
   * The project that this answer is about.
   */
  files: Files
  /**
   * Every type that an entry of 'ends' names.
   */
  link_types: {
    /**
     * As it is written in this project: lib/gps-receiver. The word in front is the name that the project gives the library, so it differs from project to project.
     */
    type: string
    /**
     * For people.
     */
    name: string
    shape: 'cable' | 'bus' | 'air' | 'service'
  }[]
  /**
   * Every other port of the system view, and every bus, air and service. Copies are listed one by one, never the counted name.
   */
  ends: PossibleEnd[]
}
/**
 * Which bytes of a project an answer was made from. Two equal maps mean the same project files. A client sends the map back with an edit, so that nobody writes over a file that has changed since.
 */
export interface Files {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'files-1'
  files: FileMap
}
/**
 * The name of each project file, without a folder: project.yaml, project.layout.yaml.
 */
export interface FileMap {
  [k: string]: Fingerprint
}
export interface PossibleEnd {
  /**
   * A port. Or a link: then the question is whether the port can join it.
   */
  on:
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
   * fits: it can be joined, and the checker has no error and no warning about it. mistake: it can be joined, and something must then be repaired, such as two different speeds. no: nothing joins the two, or a port is taken.
   */
  verdict: 'fits' | 'mistake' | 'no'
  /**
   * The types of link that can join the two, the best one first. Empty exactly when the verdict is no.
   *
   * Items: As it is written in this project: lib/gps-receiver. The word in front is the name that the project gives the library, so it differs from project to project.
   */
  types: string[]
  /**
   * Why not, or what must be repaired. null exactly when the verdict is fits.
   */
  text: string | null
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
