/* Made by scripts/make-types.mjs from proto/files.schema.json. Do not edit. */

/**
 * sha256 over the bytes of the file. null: there is no such file.
 */
export type Fingerprint = string | null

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
