// What the page and the shell say to each other about changing a project.
// The forms of the program are in the *.gen.ts files; this file holds only what the app adds.
import type { Done, Operation, Refusal, Result, PlacedResult } from './edit.gen'
import type { Fits } from './fits.gen'
import type { Library } from './library.gen'
import type { Packed } from './source'
import type { Values } from './values.gen'

export type { Operation, Refusal, Result, PlacedResult, Fits, Library, Values }

/** The words for undo and redo. null: there is nothing to undo or redo. A patch never comes to the page. */
export interface Titles {
  undo: string | null
  redo: string | null
}

export interface EditState extends Titles {
  /**
   * The number of this opening of the project. The page sends it back with everything it asks, so that nothing that a
   * person does on one project is done on another one. It is a counter: the page can name no folder with it.
   */
  project: number
  /** false: the project can only be looked at, and `why` says why. */
  editable: boolean
  why: string | null
  values: Values | null
  /** Why steps can no longer be undone, if it was not said yet: the page says it once. */
  forgotten: string | null
  /** The number of the last question whose list is still true. null: none, or the project was changed since. */
  question: number | null
}

/** The project could not be read again. It can only be looked at until it can. */
export interface Unread {
  message: string
  details?: string
}

/** What became of one edit, undo or redo. */
export type Outcome = Titles &
  (
    | {
        kind: 'done'
        done: Pick<Done, 'title' | 'names' | 'notes' | 'gone' | 'result'>
        /** Why steps can no longer be undone or redone since this one. null: they still can. */
        forgotten: string | null
      }
    /** There was no step to undo or redo, so nothing was done, and that is no mistake of the person. */
    | { kind: 'nothing'; forgotten: string | null }
    /** Nothing was written. `reread`: the files were changed outside; this is the project as it is now. */
    | {
        kind: 'refused'
        refusal: Refusal
        reread: Result | null
        unread?: Unread | null
        /** With `has-uses` and `busy`: the number of the question to the person. The answer is sent with it. */
        question?: number
      }
    /**
     * The answer of the program cannot be used, so nobody knows from it what was done. `changed`: the files are not
     * the ones from before, so the change may have been made. `reread` is the project as it is now.
     */
    | { kind: 'unknown'; message: string; details?: string; changed: boolean; reread: Result | null; unread: Unread | null }
    /** The program is over its time limit and still works. `late` gives what becomes of it. */
    | { kind: 'working'; message: string }
    /**
     * Another project is open now, so there is nothing to show. `made`: was the change made all the same, in the
     * project for which it was meant? null: nobody knows. It cannot be undone here.
     */
    | { kind: 'stale'; made: boolean | null }
  )

/** The files were changed by somebody else. The history is gone. */
export interface Outside extends Titles {
  /** null: the project cannot be read any more, and `message` says so. */
  result: Result | null
  message: string
  details?: string
}

/** What the page tells the shell, so that closing the window drops nothing in silence. */
export interface PageCount {
  /** Actions of the person that wait or are on their way. */
  unfinished: number
  /** How often, since the page was loaded, an action was not made. */
  notMade: number
}

export type Created = { folder: string; notes: string[] } | { refused: string }

/** `project` is the number of `EditState`. With another number than that of the open project nothing is done. */
export interface EditBridge {
  /** The values and the two titles of the open project. */
  state(): Promise<Packed<EditState>>
  /**
   * One or more operations: all are done, or none. `answers`: this is what the person answered to the question with
   * this number. It is done only if the project is still the one that the question was about.
   */
  apply(ops: Operation[], project: number | null, answers?: number): Promise<Packed<Outcome>>
  undo(project: number | null): Promise<Packed<Outcome>>
  redo(project: number | null): Promise<Packed<Outcome>>
  /** After `working`: waits for the end of the program, however long it takes. */
  late(project: number | null): Promise<Packed<Outcome>>
  /** null: the files are as the app last saw them (or an edit runs; ask again when it has ended). */
  outside(project: number | null): Promise<Packed<Outside | null>>
  /** Only after an edit of the open project was refused with `busy`. The answer is a sentence. */
  breakLock(project: number | null): Promise<Packed<string>>
  library(project: number | null): Promise<Packed<Library>>
  /** Where a link from this port may end. `without`: a link that is left out, to plug its end elsewhere. */
  fits(port: string, without: string | undefined, project: number | null): Promise<Packed<Fits>>
  /** Shows the folder dialog of the system and makes a project there. null: the person closed the dialog. */
  newProject(): Promise<Packed<Created | null>>
  /** The person closed the project: the shell has no open project then. */
  closed(): Promise<Packed<void>>
  /** Called whenever one of the two counts changes. */
  report(count: PageCount): Promise<Packed<void>>
  /**
   * The person wants to close the window, and it waits for `saving` changes. null: it stays open after all, because a
   * change was not made. The listener answers with the counts of the page at that moment.
   */
  onClosing(listener: (saving: number | null) => PageCount): () => void
}
