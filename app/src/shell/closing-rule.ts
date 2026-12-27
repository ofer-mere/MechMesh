import type { PageCount } from '../shared/editing'
import type { Edits } from './edit-ipc'

export interface ClosingTools {
  edits: Pick<Edits, 'saving' | 'overTime' | 'watch'>
  /** Tells the page how many changes the window waits for (null: it does not close any more) and asks for its counts. */
  page: (saving: number | null) => Promise<PageCount>
  /** What the window says while it waits. */
  show: (saving: number | null) => void
  /** "Close anyway?" true: yes. `signal` takes the question away when nothing is left to ask. */
  ask: (saving: number, signal: AbortSignal) => Promise<boolean>
  close: () => void
  /** Milliseconds: how long the page may take to answer, and how long the window waits before it asks. */
  times?: { page: number; hold: number }
}

/**
 * Closing never drops a change without a word. The window waits for the changes that run or wait, here and in the
 * page, and then closes by itself. After 10 s, or when a program is over its time limit, the person is asked. When a
 * change was not made while the window waited, it stays open, so that the person can read that.
 */
export class Closing {
  private state: 'open' | 'held' | 'closed' = 'open'
  private notMadeBefore: number | null = null
  private saving = 0
  private looking = false
  private lookAgain = false
  private question: AbortController | null = null
  private asked = false
  private timer: NodeJS.Timeout | undefined
  private unwatch: () => void = () => undefined

  constructor(private readonly tools: ClosingTools) {}

  mayClose() {
    return this.state === 'closed'
  }

  /** The person wants to close the window. A second wish is answered with the question at once. */
  requested() {
    if (this.state === 'held') {
      void this.ask()
      return
    }
    this.state = 'held'
    this.notMadeBefore = null
    this.saving = 0
    this.asked = false
    this.unwatch = this.tools.edits.watch(() => {
      this.look()
    })
    this.timer = setTimeout(() => void this.ask(), this.tools.times?.hold ?? 10_000)
    this.look()
  }

  /** Something changed, here or in the page. */
  look() {
    if (this.state !== 'held') return
    this.lookAgain = true
    if (!this.looking) void this.lookNow()
  }

  private async lookNow() {
    this.looking = true
    while (this.lookAgain && this.state === 'held') {
      this.lookAgain = false
      const page = await this.fromPage()
      if (this.mayClose()) break
      this.notMadeBefore ??= page.notMade
      if (page.notMade > this.notMadeBefore) this.stay()
      else {
        const saving = Math.max(this.tools.edits.saving(), page.unfinished)
        if (saving === 0) this.finish()
        else {
          if (saving !== this.saving) this.tools.show(saving)
          this.saving = saving
          if (this.tools.edits.overTime() && !this.asked) void this.ask()
        }
      }
    }
    this.looking = false
  }

  /** A page that does not answer has nothing that could still be saved. */
  private async fromPage(): Promise<PageCount> {
    let timer: NodeJS.Timeout | undefined
    const silent = new Promise<PageCount>((done) => {
      timer = setTimeout(() => {
        done({ unfinished: 0, notMade: 0 })
      }, this.tools.times?.page ?? 1000)
    })
    const said = await Promise.race([this.tools.page(Math.max(this.saving, this.tools.edits.saving())), silent])
    clearTimeout(timer)
    return said
  }

  private async ask() {
    if (this.question || this.saving === 0) return
    this.asked = true
    const question = new AbortController()
    this.question = question
    const yes = await this.tools.ask(this.saving, question.signal).catch(() => false)
    if (this.question !== question) return // it was taken away meanwhile
    this.question = null
    if (yes && this.state === 'held') this.finish()
  }

  private stay() {
    this.end('open')
    this.tools.show(null)
    void this.tools.page(null)
  }

  private finish() {
    this.end('closed')
    this.tools.close()
  }

  private end(state: 'open' | 'closed') {
    this.state = state
    clearTimeout(this.timer)
    this.unwatch()
    const { question } = this
    this.question = null
    question?.abort()
  }
}
