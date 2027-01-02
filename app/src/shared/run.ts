import type { Acted, Happened, LifeEvent, Speed, State, TextEvent, Traffic, WrittenEvent } from './control.gen'
import type { Answer } from './source'

/** What the page wants of a run. The folder of the project and the folder of the recording are the shell's own. */
export interface RunWish {
  scenario?: string
  /** For a project without a scenario. */
  duration_ns?: number
  speed: Speed
  /** true: wait before the first instant. */
  paused: boolean
}

/**
 * What a person wants to do to a thing of the run. `event` is one of those that the engine offered in its form actions-1,
 * unchanged; the shell refuses any other. So nobody can send an event of their own through this channel.
 */
export interface ActWish {
  event: WrittenEvent
  /** What was typed for the value. Given exactly when the action wants one. */
  to?: string
  /** After this time it is undone. Only for an action that can last. */
  for?: string
}

/** One thing that was changed in the run, by the scenario, a script or a hand. */
export type Happening = Happened['events'][number]

/** One record of a link: something was sent, or it arrived. */
export type LinkRecord = Traffic['records'][number]

/** A list of records, oldest first. Where records were left out, their number stands in the list. */
export type Entry = LinkRecord | { left_out: number }

const sizeOf = (r: LinkRecord) => ('tx' in r ? JSON.stringify(r.tx.item).length + r.tx.legs.length * 40 : r.rx.lost.length * 4) + 60

/**
 * Keeps the newest records, at most `most` of them and about `size` letters. All others are counted at the place where they
 * were. So records and left-out numbers together always make the number of all records that there ever were.
 */
export function newest(entries: readonly Entry[], most: number, size: number): Entry[] {
  let at = entries.length
  let room = most
  let letters = size
  for (; at > 0; at--) {
    const e = entries[at - 1]
    if (e === undefined || 'left_out' in e) continue
    room -= 1
    letters -= sizeOf(e)
    if (room < 0 || letters < 0) break
  }
  const kept: Entry[] = []
  const put = (e: Entry) => {
    const last = kept.at(-1)
    if (!('left_out' in e)) kept.push(e)
    else if (last && 'left_out' in last) kept[kept.length - 1] = { left_out: last.left_out + e.left_out }
    else if (e.left_out > 0) kept.push(e)
  }
  put({ left_out: leftOut(entries.slice(0, at)) + entries.slice(0, at).filter((e) => !('left_out' in e)).length })
  entries.slice(at).forEach(put)
  return kept
}

export const leftOut = (entries: readonly Entry[]) => entries.reduce((n, e) => n + ('left_out' in e ? e.left_out : 0), 0)

/** What has happened since the last update. The page asks for the next one when it has drawn this one. */
export interface RunUpdate {
  /** The number of the run, so that nothing of an older run is taken for news. */
  run: number
  state: State | null
  traffic: { link: string; entries: Entry[] } | null
  lives: LifeEvent[]
  happened: Happening[]
  /** How many changes were left out. */
  happened_left_out: number
  texts: TextEvent[]
  /** How many printed texts were left out. */
  texts_left_out: number
  /** The engine is gone. A sentence that says why. */
  gone: string | null
}

export interface Started {
  run: number
  /** Where the recording is written. */
  out: string
  /**
   * The paths of the bodies with their sentence: the form Started of proto/control.schema.json as one text, because
   * copying many small lists to the page is slow. null: no body follows a written path.
   */
  moves: string | null
}

/**
 * How the page reaches an engine. The page knows nothing of processes or lines. Behind the shell stands whatever program
 * was found: the real mechmesh or the stand-in of our tests, which speak the same control interface.
 */
export interface RunSource {
  /** null: the person was asked whether the project's own code may run, and said no. */
  start(wish: RunWish): Promise<Started | null>
  pause(): Promise<State>
  resume(): Promise<State>
  /** Works through the next instant. Only while paused. */
  step(): Promise<State>
  stop(): Promise<State>
  speed(speed: Speed): Promise<State>
  /** The last records of a link. New ones then come with the updates, until another link is watched. */
  watch(link: string): Promise<Entry[]>
  unwatch(): Promise<null>
  /** Answers when there is news, at most ten times in a second. null: another question took the place of this one. */
  next(): Promise<RunUpdate | null>
  // The next three take the number of the run that the page shows, so that a late click never reaches another run.
  /** What can be done to each thing: the form actions-1 as one text. */
  actions(run: number): Promise<string>
  /** Does one of these actions. The answer is the moment at which it takes effect, or a sentence that says why not. */
  act(run: number, wish: ActWish): Promise<Acted>
  /** What came of the run: the form report-1 as one text. An error before the run has ended. */
  results(run: number): Promise<string>
  /** Ends the engine. The run is over, whatever state it is in. */
  end(): Promise<null>
  /** Has a file of the project changed since the run started? */
  changed(): Promise<boolean>
}

/** The same functions on their way through the wall between shell and page. */
export type RunBridge = { [K in keyof RunSource]: (...args: Parameters<RunSource[K]>) => Promise<Answer<Awaited<ReturnType<RunSource[K]>>>> }

export type { LifeEvent, Speed, State, TextEvent }
