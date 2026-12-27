// Everything about changing a project on the page's side. It draws nothing.
//
// Actions are done one after another, in the order in which they were asked for. After a refusal all that wait are
// thrown away, because what a person did next may rest on the action that failed.
import { create } from 'zustand'
import type { EditState, Fits, Library, Operation, Outcome } from '../shared/editing'
import type { Answer } from '../shared/source'
import type { Refusal } from '../shared/edit.gen'
import { useStore } from './store'

export const MOST_WAITING = 100

/** What the person must be asked. `ops` is what was refused, so that it can be sent again. */
export type Question = { kind: 'has-uses'; refusal: Refusal; ops: Operation[] } | { kind: 'busy'; refusal: Refusal; ops: Operation[] }

export interface Drag {
  port: string
  /** null: the answer is not there yet, so the ports look neutral. */
  answer: Fits | null
}

interface EditStore {
  /** The words for the undo and redo menu. null: there is nothing to take back. */
  undoTitle: string | null
  redoTitle: string | null
  editable: boolean
  why: string | null
  values: EditState['values']
  library: Library | null
  /** Actions that wait, without the one that runs. */
  waiting: number
  running: boolean
  /** The last thing that went wrong, or that the person should know. */
  message: string | null
  notes: string[]
  question: Question | null
  drag: Drag | null
  apply: (ops: Operation[]) => void
  undo: () => void
  redo: () => void
  /** The window got the focus: were the files changed outside? Asked when nothing else is on its way. */
  focus: () => void
  breakLock: () => void
  newProject: () => Promise<void>
  dragStart: (port: string, without?: string) => Promise<void>
  dragEnd: () => void
  closeQuestion: () => void
  dismiss: () => void
  /** Reads the values, the titles and the parts list of the open project again. */
  refresh: () => Promise<void>
}

async function ok<T>(answer: Promise<Answer<T>>): Promise<T> {
  const a = await answer
  if ('error' in a) throw new Error(a.error)
  return a.ok
}
const sentence = (e: unknown) => (e instanceof Error ? e.message : String(e))
const notDone = (n: number) => (n === 0 ? '' : ` ${n} further ${n === 1 ? 'action was' : 'actions were'} not done.`)

type Job = () => Promise<void>

export const useEditStore = create<EditStore>()((set, get) => {
  const bridge = () => window.mechmesh.edit
  let queue: Job[] = []
  let focusWaits = false
  /** Counts the projects that were open: an answer for an earlier one is thrown away. */
  let project = 0
  let drags = 0
  let taking = false

  async function pump() {
    if (get().running) return
    for (let job = queue.shift(); job; job = queue.shift()) {
      set({ running: true, waiting: queue.length })
      const at = project
      try {
        await job()
      } catch (e) {
        if (at === project) stop(sentence(e))
      }
      if (queue.length === 0 && focusWaits) {
        focusWaits = false
        queue.push(checkOutside)
      }
    }
    set({ running: false, waiting: 0 })
  }

  function add(job: Job) {
    if (queue.length >= MOST_WAITING) {
      set({ message: `This was not done: ${MOST_WAITING} actions are waiting already.` })
      return
    }
    queue.push(job)
    set({ waiting: queue.length })
    void pump()
  }

  /** Something failed: nothing that waits is done. */
  function stop(words: string) {
    const dropped = queue.length
    queue = []
    set({ message: `${words}${notDone(dropped)}`, waiting: 0 })
  }

  /** Puts a new view on the screen, without reading the project again for it. */
  function take(result: Parameters<ReturnType<typeof useStore.getState>['take']>[0]) {
    taking = true
    useStore.getState().take(result)
    taking = false
    if ('values' in result) set({ values: result.values })
  }

  function change(send: () => Promise<Answer<Outcome>>, ops: Operation[]): Job {
    return async () => {
      const at = project
      const outcome = await ok(send())
      if (at !== project || outcome.kind === 'stale') return
      const titles = { undoTitle: outcome.undo, redoTitle: outcome.redo }
      if (outcome.kind === 'done') {
        take(outcome.done.result)
        const notes = [...outcome.done.notes]
        if (!outcome.kept) notes.push('This step is too large to keep, so it cannot be undone.')
        set({ ...titles, notes, message: null })
        return
      }
      const { refusal, reread } = outcome
      if (reread) take(reread)
      set(titles)
      stop(reread ? `The file was changed outside. Earlier steps can no longer be undone here, and this change was not made.` : refusal.text)
      if (refusal.code === 'has-uses' || refusal.code === 'busy') set({ question: { kind: refusal.code, refusal, ops } })
    }
  }

  const checkOutside: Job = async () => {
    const at = project
    const outside = await ok(bridge().outside())
    if (at !== project || outside === null) return
    take(outside.result)
    set({ undoTitle: outside.undo, redoTitle: outside.redo, message: outside.message })
  }

  // Another project, or the same one read again: what was known about it may be wrong now.
  useStore.subscribe((now, before) => {
    if (taking || (now.folder === before.folder && now.checkedAt === before.checkedAt)) return
    if (now.folder !== before.folder) {
      project++
      const dropped = queue.length
      queue = []
      focusWaits = false
      set({
        editable: false,
        why: null,
        values: null,
        library: null,
        undoTitle: null,
        redoTitle: null,
        waiting: 0,
        message: dropped ? `Another project was opened.${notDone(dropped)}` : null,
        notes: [],
        question: null,
        drag: null,
      })
    }
    if (now.folder !== null) void get().refresh()
  })

  return {
    editable: false,
    why: null,
    values: null,
    library: null,
    undoTitle: null,
    redoTitle: null,
    waiting: 0,
    running: false,
    message: null,
    notes: [],
    question: null,
    drag: null,

    apply(ops) {
      add(change(() => bridge().apply(ops), ops))
    },
    undo() {
      add(change(() => bridge().undo(), []))
    },
    redo() {
      add(change(() => bridge().redo(), []))
    },

    focus() {
      if (useStore.getState().folder === null) return
      if (get().running || queue.length > 0) focusWaits = true
      else add(checkOutside)
    },

    breakLock() {
      add(async () => {
        const words = await ok(bridge().breakLock())
        set({ message: words, question: null })
      })
    },

    async newProject() {
      try {
        const made = await ok(bridge().newProject())
        if (made === null) return
        if ('refused' in made) {
          set({ message: made.refused })
          return
        }
        await useStore.getState().open(made.folder)
        set({ notes: made.notes })
      } catch (e) {
        set({ message: sentence(e) })
      }
    },

    async dragStart(port, without) {
      const drag = ++drags
      set({ drag: { port, answer: null } })
      try {
        const answer = await ok(bridge().fits(port, without))
        if (drag === drags) set({ drag: { port, answer } })
      } catch (e) {
        if (drag === drags) set({ message: sentence(e) })
      }
    },
    dragEnd() {
      drags++
      set({ drag: null })
    },

    closeQuestion() {
      set({ question: null })
    },
    dismiss() {
      set({ message: null, notes: [] })
    },

    async refresh() {
      const at = project
      try {
        const state = await ok(bridge().state())
        if (at !== project) return
        const { editable, why, values, undo, redo } = state
        set({ editable, why, values, undoTitle: undo, redoTitle: redo })
        // The parts list belongs to the project: each one names its libraries differently.
        const library = await ok(bridge().library()).catch((e: unknown) => {
          if (at === project) set({ message: sentence(e) })
          return null
        })
        if (at === project) set({ library })
      } catch (e) {
        if (at === project) set({ message: sentence(e) })
      }
    },
  }
})

// The shell cannot know whether actions are waiting here, so the page asks it when the window gets the focus.
if (typeof window !== 'undefined' && 'addEventListener' in window) window.addEventListener('focus', () => {
  useEditStore.getState().focus()
})
