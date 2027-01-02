import { create } from 'zustand'
import { leftOut, newest, type Entry, type Happening, type LifeEvent, type RunSource, type RunUpdate, type Speed, type State, type TextEvent } from '../../shared/run'
import type { Answer } from '../../shared/source'
import { withChanges, type Changes } from '../faults/changes'
import { useStore } from '../store'

/** How much of the traffic of a link the page keeps. The recording holds everything. */
const KEEP = { records: 200, letters: 1_000_000, texts: 200, lives: 200, happened: 200 }

async function ok<T>(answer: Promise<Answer<T>>): Promise<T> {
  const a = await answer
  if ('error' in a) throw new Error(a.error)
  return a.ok
}

/** The page's side of the wall. */
export const source: RunSource = {
  start: (wish) => ok(window.mechmesh.run.start(wish)),
  pause: () => ok(window.mechmesh.run.pause()),
  resume: () => ok(window.mechmesh.run.resume()),
  step: () => ok(window.mechmesh.run.step()),
  stop: () => ok(window.mechmesh.run.stop()),
  speed: (speed) => ok(window.mechmesh.run.speed(speed)),
  watch: (link) => ok(window.mechmesh.run.watch(link)),
  unwatch: () => ok(window.mechmesh.run.unwatch()),
  next: () => ok(window.mechmesh.run.next()),
  actions: (run) => ok(window.mechmesh.run.actions(run)),
  act: (run, wish) => ok(window.mechmesh.run.act(run, wish)),
  results: (run) => ok(window.mechmesh.run.results(run)),
  end: () => ok(window.mechmesh.run.end()),
  changed: () => ok(window.mechmesh.run.changed()),
}

interface Data {
  /** none: no engine is there. What the last run showed may still be seen. */
  engine: 'none' | 'starting' | 'there'
  run: number | null
  /** The folder of the recording. */
  out: string | null
  /** The paths of the bodies with their sentence, as one text. */
  moves: string | null
  state: State | null
  problem: string | null
  /** The project is another one than the run has. */
  changed: boolean
  lives: LifeEvent[]
  texts: TextEvent[]
  textsLeftOut: number
  /** What was changed in the run: the newest, and how many are not in the list. */
  happened: Happening[]
  happenedLeftOut: number
  /** The newest change of each thing. */
  changes: Changes
  /** The records of the watched link. */
  entries: Entry[]
  trafficProblem: string | null
}

interface RunState extends Data {
  link: string | null
  speed: Speed
  start: (length: { scenario: string } | { duration_ns: number }, paused: boolean) => Promise<void>
  ask: (what: 'pause' | 'resume' | 'step' | 'stop') => Promise<void>
  setSpeed: (speed: Speed) => Promise<void>
  watch: (link: string) => Promise<void>
  dismiss: () => void
}

const NOTHING: Data = { engine: 'none', run: null, out: null, moves: null, state: null, problem: null, changed: false, lives: [], texts: [], textsLeftOut: 0, happened: [], happenedLeftOut: 0, changes: new Map(), entries: [], trafficProblem: null }
const sentence = (e: unknown) => (e instanceof Error ? e.message : String(e))

export const useRun = create<RunState>()((set, get) => {
  let over = 0 // news of runs up to this number is old
  let listening = false
  let sending = false

  function take(u: RunUpdate) {
    const now = get()
    if (now.engine === 'none' || u.run <= over) return
    set({
      run: u.run,
      state: u.state ?? now.state,
      ...(u.traffic !== null && u.traffic.link === now.link ? { entries: newest([...now.entries, ...u.traffic.entries], KEEP.records, KEEP.letters) } : {}),
      ...(u.lives.length > 0 ? { lives: [...now.lives, ...u.lives].slice(0, KEEP.lives) } : {}),
      ...(u.texts.length > 0 || u.texts_left_out > 0
        ? { texts: [...now.texts, ...u.texts].slice(-KEEP.texts), textsLeftOut: now.textsLeftOut + u.texts_left_out + Math.max(0, now.texts.length + u.texts.length - KEEP.texts) }
        : {}),
      ...(u.happened.length > 0 || u.happened_left_out > 0
        ? { happened: [...now.happened, ...u.happened].slice(-KEEP.happened), happenedLeftOut: now.happenedLeftOut + u.happened_left_out + Math.max(0, now.happened.length + u.happened.length - KEEP.happened), changes: withChanges(now.changes, u.happened) }
        : {}),
      ...(u.gone !== null ? { engine: 'none', problem: u.gone } : {}),
    })
  }

  /** Asks for news one after the other, so a page that is slow is never buried. */
  async function listen() {
    if (listening) return
    listening = true
    try {
      for (let u; (u = await source.next()) !== null; ) take(u)
    } catch (e) {
      set({ problem: sentence(e) })
    } finally {
      listening = false
    }
  }

  return {
    ...NOTHING,
    link: null,
    speed: 1, // at full speed ten seconds are over at once, and nobody has seen anything

    async start(length, paused) {
      if (get().engine === 'starting') return
      over = Math.max(over, get().run ?? 0)
      set({ ...NOTHING, engine: 'starting' })
      void listen()
      const { folder } = useStore.getState()
      try {
        const started = await source.start({ ...length, speed: get().speed, paused })
        if (useStore.getState().folder !== folder) return // the project was closed meanwhile
        if (started === null) {
          set({ engine: 'none', problem: 'Nothing was started, because you did not allow the code of this project to run.' })
          return
        }
        // The engine may be gone already.
        set((s) => ({ ...started, engine: s.engine === 'starting' ? 'there' : s.engine }))
        const { link } = get()
        if (link !== null) await get().watch(link)
      } catch (e) {
        if (useStore.getState().folder === folder) set({ engine: 'none', problem: sentence(e) })
      }
    },

    async ask(what) {
      try {
        await source[what]() // the new state comes with the news
      } catch (e) {
        set({ problem: sentence(e) })
      }
    },

    async setSpeed(speed) {
      set({ speed })
      if (sending) return
      sending = true
      try {
        // Only the last wish counts, however fast the control is moved.
        for (let sent: Speed | null = null; get().engine === 'there' && sent !== get().speed; ) {
          sent = get().speed
          await source.speed(sent)
        }
      } catch (e) {
        set({ problem: sentence(e) })
      } finally {
        sending = false
      }
    },

    async watch(link) {
      set({ link, entries: [], trafficProblem: null })
      if (get().engine !== 'there') return
      try {
        const entries = await source.watch(link)
        if (get().link === link) set((s) => ({ entries: newest([...entries, ...s.entries], KEEP.records, KEEP.letters) }))
      } catch (e) {
        if (get().link === link) set({ trafficProblem: sentence(e) })
      }
    },

    dismiss() {
      set({ problem: null })
    },
  }
})

export const notShown = leftOut

async function lookForChanges() {
  const { engine, state } = useRun.getState()
  if (engine === 'none' && state === null) return
  try {
    useRun.setState({ changed: await source.changed() })
  } catch {
    // It is asked again the next time.
  }
}

// The run follows the project that is open and the link that is chosen on the map.
useStore.subscribe((now, before) => {
  if (now.folder !== before.folder) {
    useRun.setState({ ...NOTHING, link: null })
    if (before.folder !== null) void source.end().catch(() => undefined)
  } else if (now.checkedAt !== before.checkedAt) void lookForChanges()
  if (now.chosen !== before.chosen && now.chosen?.kind === 'link' && now.chosen.path !== useRun.getState().link) void useRun.getState().watch(now.chosen.path)
})
window.addEventListener('focus', () => void lookForChanges())
