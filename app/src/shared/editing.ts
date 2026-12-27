// What the page and the shell say to each other about changing a project.
// The forms of the program are in the *.gen.ts files; this file holds only what the app adds.
import type { Done, Operation, Refusal, Result, PlacedResult } from './edit.gen'
import type { Fits } from './fits.gen'
import type { Library } from './library.gen'
import type { Answer } from './source'
import type { Values } from './values.gen'

export type { Operation, Refusal, Result, PlacedResult, Fits, Library, Values }

/** The words for undo and redo. null: there is nothing to undo or redo. A patch never comes to the page. */
export interface Titles {
  undo: string | null
  redo: string | null
}

export interface EditState extends Titles {
  /** false: the project can only be looked at, and `why` says why. */
  editable: boolean
  why: string | null
  values: Values | null
}

/** What became of one edit, undo or redo. */
export type Outcome = Titles &
  (
    | {
        kind: 'done'
        done: Pick<Done, 'title' | 'names' | 'notes' | 'gone' | 'result'>
        /** false: this step is too large to keep, so it cannot be undone, and neither can the earlier ones. */
        kept: boolean
      }
    /** Nothing was written. `reread`: the files were changed outside; this is the project as it is now. */
    | { kind: 'refused'; refusal: Refusal; reread: Result | null }
    /** Another project was opened while the program worked. There is nothing to show. */
    | { kind: 'stale' }
  )

/** The files were changed by somebody else. The history is gone. */
export interface Outside extends Titles {
  result: Result
  message: string
}

export type Created = { folder: string; notes: string[] } | { refused: string }

export interface EditBridge {
  /** The values and the two titles of the open project. */
  state(): Promise<Answer<EditState>>
  /** One or more operations: all are done, or none. */
  apply(ops: Operation[]): Promise<Answer<Outcome>>
  undo(): Promise<Answer<Outcome>>
  redo(): Promise<Answer<Outcome>>
  /** null: the files are as the app last saw them (or an edit runs; ask again when it has ended). */
  outside(): Promise<Answer<Outside | null>>
  /** Only after an edit of the open project was refused with `busy`. The answer is a sentence. */
  breakLock(): Promise<Answer<string>>
  library(): Promise<Answer<Library>>
  /** Where a link from this port may end. `without`: a link that is left out, to plug its end elsewhere. */
  fits(port: string, without?: string): Promise<Answer<Fits>>
  /** Shows the folder dialog of the system and makes a project there. null: the person closed the dialog. */
  newProject(): Promise<Answer<Created | null>>
}
