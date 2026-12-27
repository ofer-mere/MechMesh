// Everything about changing a project on the page's side. It draws nothing.
//
// Actions are done one after another, in the order in which they were asked for. After a refusal all that wait are
// thrown away, because what a person did next may rest on the action that failed. What was thrown away is said in
// `lost`, and only the person takes a message out of there.
import { create } from 'zustand'
import type { EditBridge, EditState, Fits, Library, Operation, Outcome, PageCount, Unread } from '../shared/editing'
import { unpack, type Packed } from '../shared/source'
import type { Refusal } from '../shared/edit.gen'
import { useStore } from './store'

export const MOST_WAITING = 100
export const MOST_LOST = 20

/**
 * What the person must be asked. `ops` is what was refused, so that it can be sent again with `asked`, the number of
 * the question: then it is done only to the project that the question was about.
 */
export interface Question {
  kind: 'has-uses' | 'busy'
  refusal: Refusal
  ops: Operation[]
  asked: number
}
const ASK_AGAIN = 'The project changed while this question was open. Ask again.'

export interface Drag {
  port: string
  /** null: the answer is not there yet, so the ports look neutral. */
  answer: Fits | null
}

interface EditStore {
  /** The words for the undo and redo menu. null: there is nothing to take back. */
  undoTitle: string | null
  redoTitle: string | null
  /** The window waits with closing until so many changes are saved, and then closes by itself. null: it does not. */
  closing: number | null
  editable: boolean
  why: string | null
  values: EditState['values']
  library: Library | null
  /** Actions that wait, without the one that runs. */
  waiting: number
  running: boolean
  /** What went wrong with the last action. The next one that is done clears it. */
  message: string | null
  /** What the program wrote to its error output at the last failure. These are not our words. */
  details: string | null
  /** What was not made, or can no longer be undone, and why. Nothing but the person takes a message out of here. */
  lost: readonly string[]
  notes: string[]
  question: Question | null
  drag: Drag | null
  /** `answers`: the number of the question that this answers. */
  apply: (ops: Operation[], answers?: number) => void
  undo: () => void
  redo: () => void
  /** The window got the focus: were the files changed outside? Asked when nothing else is on its way. */
  focus: () => void
  breakLock: () => void
  newProject: () => Promise<void>
  dragStart: (port: string, without?: string) => Promise<void>
  dragEnd: () => void
  closeQuestion: () => void
  /** Clears `message`, `notes` and `details`, but nothing of `lost`. */
  dismiss: () => void
  /** The person has read one message of `lost`, or all of them. */
  dismissLost: (entry?: number) => void
  /** Reads the values, the titles and the parts list of the open project again. */
  refresh: () => Promise<void>
}

async function ok<T>(answer: Promise<Packed<T>>): Promise<T> {
  const a = unpack(await answer)
  if ('error' in a) throw Object.assign(new Error(a.error), { details: a.details ?? null })
  return a.ok
}
const sentence = (e: unknown) => (e instanceof Error ? e.message : String(e))
const detailsOf = (e: unknown) => (e as { details?: string | null } | null)?.details ?? null
const notDone = (n: number) => (n === 0 ? '' : ` ${n} further ${n === 1 ? 'action was' : 'actions were'} not done.`)

/** The list with one message more. The same words again are counted, and the oldest messages become a number. */
export function withLost(lost: readonly string[], text: string): string[] {
  const last = lost.at(-1)
  const again = last?.startsWith(text) ? /^ \((\d+) times\)$|^$/.exec(last.slice(text.length)) : null
  if (again) return [...lost.slice(0, -1), `${text} (${Number(again[1] ?? 1) + 1} times)`]
  const all = [...lost, text]
  if (all.length <= MOST_LOST) return all
  const earlier = (s = '') => Number(/^And (\d+) earlier messages that are not listed any more\.$/.exec(s)?.[1] ?? 1)
  return [`And ${earlier(all[0]) + earlier(all[1])} earlier messages that are not listed any more.`, ...all.slice(2)]
}

interface Job {
  /** false: the app asks this by itself, so nobody misses it. */
  person: boolean
  work: () => Promise<void>
}

export const useEditStore = create<EditStore>()((set, get) => {
  const bridge = () => window.mechmesh.edit
  /** For what an older bridge, or the one of a test, may not have. */
  const maybe = () => window.mechmesh.edit as Partial<EditBridge>
  let queue: Job[] = []
  let focusWaits = false
  /** Counts the projects that were on the screen: an answer for an earlier one is thrown away. */
  let project = 0
  /** The shell's number for the project on the screen. null: not known yet. Every action is sent with it. */
  let number: number | null = null
  let drags = 0
  let refreshes = 0
  let taking = false
  /** What the shell must know before it closes the window. */
  const count: PageCount = { unfinished: 0, notMade: 0 }
  let atWork = 0
  /** Ends the waiting for an action of a project that is not on the screen any more. */
  let leave: () => void = () => undefined
  let left = new Promise<void>((done) => (leave = done))

  /** Another project was asked for, and is not on the screen yet. Nothing may be sent then: it could end up there. */
  const leaving = () => {
    const { opening, folder } = useStore.getState()
    return opening !== null && opening !== folder
  }

  function tell(notMade = 0) {
    const unfinished = queue.filter((job) => job.person).length + atWork
    if (unfinished === count.unfinished && notMade === 0) return
    count.unfinished = unfinished
    count.notMade += notMade
    void maybe().report?.({ ...count })
  }

  async function pump() {
    if (get().running) return
    for (let job = queue.shift(); job; job = queue.shift()) {
      set({ running: true, waiting: queue.length })
      await Promise.race([run(job), left])
      if (queue.length === 0 && focusWaits) {
        focusWaits = false
        queue.push(checkOutside)
      }
    }
    set({ running: false, waiting: 0 })
  }

  async function run({ person, work }: Job) {
    const at = project
    if (person) atWork++
    try {
      await work()
    } catch (e) {
      if (at === project) stop(sentence(e), detailsOf(e))
      else if (person) lose(`A change of the project that was open before failed: ${sentence(e)}`, detailsOf(e))
    } finally {
      if (person) atWork--
      tell()
    }
  }

  function add(work: () => Promise<void>) {
    if (leaving()) lose('This was not done, because another project is being opened.')
    else if (number === null) lose('This was not done, because no project is open, or it is still being read.')
    else if (queue.length >= MOST_WAITING) lose(`This was not done, because ${MOST_WAITING} actions are waiting already.`)
    else push({ person: true, work })
  }

  function push(job: Job) {
    queue.push(job)
    set({ waiting: queue.length })
    void pump()
    tell()
  }

  /** Throws away what waits, and says how many of them a person will miss. */
  function empty(): number {
    const dropped = queue.filter((job) => job.person).length
    queue = []
    focusWaits = false
    set({ waiting: 0 })
    return dropped
  }

  /** `notMade` false: it is news, but nothing that the person asked for is missing. */
  function lose(text: string, details: string | null = null, notMade = true) {
    tell(notMade ? 1 : 0)
    set({ lost: withLost(get().lost, text), ...(details ? { details } : {}) })
  }

  /** What the question listed may not be true any more, so it is not asked any more. */
  function askAgain() {
    if (get().question === null) return
    set({ question: null })
    lose(ASK_AGAIN)
  }

  /** The last action failed: nothing that waits is done. */
  function stop(words: string, details: string | null = null) {
    const dropped = empty()
    tell(1)
    set({ message: words, details })
    if (dropped > 0) lose(`${dropped} further ${dropped === 1 ? 'action was' : 'actions were'} not done, because of this: ${words}`)
  }

  /** Puts a new view on the screen, without reading the project again for it. */
  function take(result: Parameters<ReturnType<typeof useStore.getState>['take']>[0]) {
    taking = true
    useStore.getState().take(result)
    taking = false
    if ('values' in result) set({ values: result.values })
  }

  function change(send: (number: number | null) => Promise<Packed<Outcome>>, ops: Operation[]) {
    const meant = number // the project that the person sees now, whatever is open when this has its turn
    return async () => {
      const at = project
      let outcome = await ok(send(meant))
      if (outcome.kind === 'working') {
        // The program is over its time limit. What waits here goes on waiting, and its answer is taken when it comes.
        if (at === project) set({ message: outcome.message, details: null })
        outcome = await ok(bridge().late(meant))
      }
      if (outcome.kind === 'working') return // the shell never gives this twice
      if (outcome.kind === 'stale' || at !== project) {
        const made = outcome.kind === 'stale' ? outcome.made : outcome.kind === 'unknown' ? null : outcome.kind === 'done'
        const what =
          made === true
            ? 'The last change of the project that was open before was still being made. It is made now, and cannot be undone here.'
            : made === false
              ? 'A change of the project that was open before was not made.'
              : 'It is not known whether the last change of the project that was open before was made. It cannot be undone here.'
        const dropped = at === project ? empty() : 0
        lose(`${what}${notDone(dropped)}`, null, made !== true || dropped > 0)
        return
      }
      const titles = { undoTitle: outcome.undo, redoTitle: outcome.redo }
      if (outcome.kind === 'nothing') {
        set(titles)
        if (outcome.forgotten !== null) lose(outcome.forgotten, null, false)
        return
      }
      if (outcome.kind === 'done') {
        take(outcome.done.result)
        set({ ...titles, notes: outcome.done.notes, message: null, details: null })
        if (outcome.forgotten !== null) lose(outcome.forgotten, null, false)
        return
      }
      const { reread, unread } = outcome
      if (reread) take(reread)
      set(titles)
      if (outcome.kind === 'unknown') {
        if (outcome.changed) {
          set({ message: null })
          lose(`${outcome.message}${notDone(empty())}`, outcome.details)
        } else stop(outcome.message, outcome.details)
        if (unread) cannotRead(unread)
        return
      }
      const { refusal } = outcome
      if (reread || unread) {
        set({ message: null, details: null })
        lose(`The file was changed outside. Earlier steps can no longer be undone here, and this change was not made.${notDone(empty())}`)
        if (unread) cannotRead(unread)
      } else stop(refusal.text)
      if (refusal.code === 'has-uses' || refusal.code === 'busy') set({ question: { kind: refusal.code, refusal, ops, asked: outcome.question ?? 0 } })
    }
  }

  /** From now on the project can only be looked at, until the shell could read it again. */
  function cannotRead({ message, details }: Unread) {
    set({ editable: false, why: message, undoTitle: null, redoTitle: null })
    lose(message, details)
  }

  const checkOutside: Job = {
    person: false,
    work: async () => {
      const at = project
      const outside = await ok(bridge().outside(number))
      if (at !== project || outside === null) return
      askAgain()
      if (outside.result === null) {
        cannotRead(outside)
        return
      }
      take(outside.result)
      set({ undoTitle: outside.undo, redoTitle: outside.redo })
      lose(outside.message, null, false)
      if (!get().editable || get().library === null) void get().refresh() // it could not be read before, and now it can
    },
  }

  if (typeof window !== 'undefined') {
    maybe().onClosing?.((saving) => {
      // What stands in an input and was not left yet is sent too: at the first question, and before the window would close.
      if (saving !== null && (get().closing === null || count.unfinished === 0) && typeof document !== 'undefined' && document.activeElement instanceof HTMLElement) document.activeElement.blur()
      if (saving === null) {
        set({ closing: null })
        lose('The window stayed open, because something that you asked for was not done.', null, false)
      } else set({ closing: Math.max(saving, count.unfinished) || null })
      return { ...count }
    })
    // From now on the shell waits for the answer of this page before it closes the window.
    void maybe().report?.({ ...count })
  }

  // Another project, or the same one read again: what was known about it may be wrong now.
  useStore.subscribe((now, before) => {
    if (now.opening !== before.opening && before.folder !== null && leaving()) {
      const dropped = empty()
      if (dropped > 0) lose(`Another project was opened.${notDone(dropped)}`)
    }
    if (taking || (now.folder === before.folder && now.checkedAt === before.checkedAt)) return
    if (now.folder !== before.folder) {
      project++
      number = null
      drags++
      const dropped = empty()
      if (dropped > 0) lose(`The project was closed.${notDone(dropped)}`)
      leave()
      left = new Promise((done) => (leave = done))
      set({ editable: false, why: null, values: null, library: null, undoTitle: null, redoTitle: null, message: null, details: null, notes: [], question: null, drag: null })
      if (now.folder === null) void maybe().closed?.()
    }
    if (now.folder !== null) void get().refresh()
  })

  return {
    closing: null,
    editable: false,
    why: null,
    values: null,
    library: null,
    undoTitle: null,
    redoTitle: null,
    waiting: 0,
    running: false,
    message: null,
    details: null,
    lost: [],
    notes: [],
    question: null,
    drag: null,

    apply(ops, answers) {
      add(change((n) => bridge().apply(ops, n, answers), ops))
    },
    undo() {
      add(change((n) => bridge().undo(n), []))
    },
    redo() {
      add(change((n) => bridge().redo(n), []))
    },

    focus() {
      if (number === null || leaving()) return
      if (get().running || queue.length > 0) focusWaits = true
      else push(checkOutside)
    },

    breakLock() {
      const [at, meant] = [project, number]
      add(async () => {
        const words = await ok(bridge().breakLock(meant))
        if (at === project) set({ message: words, details: null, question: null })
      })
    },

    async newProject() {
      try {
        const made = await ok(bridge().newProject())
        if (made === null) return
        if ('refused' in made) {
          set({ message: made.refused, details: null })
          return
        }
        // Another project may be on its way to the screen: this one is opened after it.
        await new Promise<void>((free) => {
          const look = () => {
            if (useStore.getState().busy) return
            off()
            free()
          }
          const off = useStore.subscribe(look)
          look()
        })
        await useStore.getState().open(made.folder)
        if (useStore.getState().folder === made.folder) set({ notes: made.notes })
        else lose(`The new project was made in the folder “${made.folder}”, but it is not open. Open it from there.`)
      } catch (e) {
        set({ message: sentence(e), details: detailsOf(e) })
      }
    },

    async dragStart(port, without) {
      const drag = ++drags
      set({ drag: { port, answer: null } })
      try {
        const answer = await ok(bridge().fits(port, without, number))
        if (drag === drags) set({ drag: { port, answer } })
      } catch (e) {
        if (drag === drags) set({ message: sentence(e), details: detailsOf(e) })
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
      set({ message: null, details: null, notes: [] })
    },
    dismissLost(entry) {
      set({ lost: entry === undefined ? [] : get().lost.filter((_, i) => i !== entry) })
    },

    async refresh() {
      const [at, me] = [project, ++refreshes]
      const old = () => at !== project || me !== refreshes
      const failed = (e: unknown) => {
        if (!old()) set({ message: sentence(e), details: detailsOf(e) })
      }
      try {
        const state = await ok(bridge().state())
        if (at === project && state.forgotten !== null) lose(state.forgotten, null, false) // the shell says it only once
        if (old() || leaving()) return // while another project is opened, this may be the state of that one
        const { editable, why, values, undo, redo } = state
        number = state.project
        set({ editable, why, values, undoTitle: undo, redoTitle: redo })
        const { question } = get()
        if (question !== null && question.asked !== state.question) askAgain()
        // Without a project that can be read there is no parts list, and the map says already why.
        if (useStore.getState().view?.readable === false) return
        // The parts list belongs to the project: each one names its libraries differently.
        const library = await ok(bridge().library(number)).catch((e: unknown) => {
          failed(e)
          return null
        })
        if (!old()) set({ library })
      } catch (e) {
        failed(e)
      }
    },
  }
})

// The shell cannot know whether actions are waiting here, so the page asks it when the window gets the focus.
if (typeof window !== 'undefined' && 'addEventListener' in window) window.addEventListener('focus', () => {
  useEditStore.getState().focus()
})
