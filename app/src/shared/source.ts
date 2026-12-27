import type { EditBridge } from './editing'
import type { Findings } from './findings.gen'
import type { RunBridge } from './run'
import type { SystemView } from './system-view.gen'

/** A prepared project that comes with the app. */
export interface Example {
  folder: string
  name: string
  file: string
  description: string | null
  counts: Findings['counts']
}

/** A project folder of the person, that was opened before. */
export interface RecentFolder {
  folder: string
  name: string
}

/** What the first page shows. */
export interface StartPage {
  examples: Example[]
  /** Example projects in real folders, which can run. */
  runnable: RecentFolder[]
  recent: RecentFolder[]
  /** null: the mechmesh program was found. Else a sentence that says why not. */
  noProgram: string | null
}

/**
 * Where the app gets everything it draws. The app itself has no rules and reads no project file.
 *
 * There are two implementations. FixtureSource reads the prepared examples.
 * ProgramSource starts the `mechmesh` program on a project folder.
 */
export interface SystemSource {
  /** Reads a project and makes it the current one. A second call for the same folder reads it again. */
  open(folder: string): Promise<SystemView>
  /** Checks the current project. Without a variant: as written and with every variant, as the command line does. */
  check(variant?: string): Promise<Findings>
}

/**
 * An answer on its way from the shell to the page. An error is a sentence for people. `details` are words of the
 * mechmesh program that we did not write: at most 600 letters, shown apart from the sentence and only as text.
 */
export type Answer<T> = { ok: T } | { error: string; details?: string }

/** What the menu asks the page to do. */
export type MenuCommand = 'open-folder' | 'check-again' | 'new-project' | 'undo' | 'redo'

/** What the preload script gives to the page. */
export interface Bridge {
  startPage(): Promise<Answer<StartPage>>
  /** Only a folder that the shell itself named: an example, a remembered folder, a chosen or a dropped one. */
  open(folder: string): Promise<Answer<SystemView>>
  check(variant?: string): Promise<Answer<Findings>>
  /** Shows the folder dialog of the system. null: the person closed it. */
  chooseFolder(): Promise<Answer<string | null>>
  /** The folder that was dropped on the window. The preload script takes its path; the page cannot make one up. */
  droppedFolder(file: File): Promise<Answer<string>>
  /** The folder given on the command line, or null. */
  startFolder(): Promise<Answer<string | null>>
  onMenu(listener: (command: MenuCommand) => void): () => void
  run: RunBridge
  edit: EditBridge
}
