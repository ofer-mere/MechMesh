import type { Findings } from './findings.gen'
import type { SystemView } from './system-view.gen'

/** A project that can be opened without choosing a folder. */
export interface Example {
  folder: string
  name: string
  file: string
  description: string | null
  counts: Findings['counts']
}

/**
 * Where the app gets everything it draws. The app itself has no rules and reads no project file.
 *
 * There is one implementation today, FixtureSource: it reads prepared answers from app/fixtures.
 * The next one will start the `mechmesh` program and pass its answers on.
 */
export interface SystemSource {
  examples(): Promise<Example[]>
  /** Reads a project and makes it the current one. */
  open(folder: string): Promise<SystemView>
  /** Checks the current project. Without a variant: as written and with every variant, as the command line does. */
  check(variant?: string): Promise<Findings>
}

/** An answer on its way from the shell to the page. An error is a sentence for people. */
export type Answer<T> = { ok: T } | { error: string }

/** What the preload script gives to the page. */
export interface Bridge {
  examples(): Promise<Answer<Example[]>>
  open(folder: string): Promise<Answer<SystemView>>
  check(variant?: string): Promise<Answer<Findings>>
  /** The folder given on the command line, or null. */
  startFolder(): Promise<Answer<string | null>>
}
