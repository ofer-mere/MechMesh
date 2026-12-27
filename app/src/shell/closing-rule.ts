import type { PageCount } from '../shared/editing'
import type { Edits } from './edit-ipc'

export interface ClosingTools {
  edits: Pick<Edits, 'saving' | 'overTime' | 'watch'>
  /** Tells the page how many changes the window waits for (null: it does not close any more) and asks for its counts. */
  page: (saving: number | null) => Promise<PageCount>
  /** What the window says while it waits. 0: the page does not answer, so nobody knows whether something waits there. */
  show: (saving: number | null) => void
  /** "Close anyway?" true: yes. `signal` takes the question away when nothing is left to ask. 0 as above. */
  ask: (saving: number, signal: AbortSignal) => Promise<boolean>
  close: () => void
  /** Milliseconds: after how long a page that does not answer counts as silent, and how long the window waits before it asks. */
  times?: { page: number; hold: number }
}

/**
 * Closing never drops a change without a word. The window waits for the changes that run or wait, here and in the
 * page, and then closes by itself. After 10 s, or when a program is over its time limit, the person is asked. When a
 * change was not made while the window waited, it stays open, so that the person can read that.
 *
 * A page that does not answer is not a page with nothing to save: it stands still while it draws a large project. So
 * its answer is waited for, and until then the last count that it told holds.
 */
export class Closing {
  private state: 'open' | 'held' | 'closed' = 'open'
  private notMadeBefore: number | null = null
  /** What the page told last, by itself or when it was asked. null: it never spoke, so it cannot hold a change. */
  private told: PageCount | null = null
  private silent = false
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
    this.silent = false
    this.asked = false
    this.unwatch = this.tools.edits.watch(() => {
      this.look()
    })
    this.timer = setTimeout(() => void this.ask(), this.tools.times?.hold ?? 10_000)
    this.look()
  }

  /** The page tells its counts by itself. */
  tell(count: PageCount) {
    this.told = count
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
          this.waitFor(saving)
          if (this.tools.edits.overTime() && !this.asked) void this.ask()
        }
      }
    }
    this.looking = false
  }

  private waitFor(saving: number) {
    if (saving !== this.saving || (saving === 0 && this.silent)) this.tools.show(saving)
    this.saving = saving
  }

  /** The counts of the page, however long it takes to answer. Only a page that never spoke is not waited for. */
  private async fromPage(): Promise<PageCount> {
    let timer: NodeJS.Timeout | undefined
    const never = new Promise<PageCount>((done) => {
      timer = setTimeout(() => {
        if (this.told === null) done({ unfinished: 0, notMade: 0 })
        else if (this.state === 'held') {
          this.silent = true
          this.waitFor(Math.max(this.tools.edits.saving(), this.told.unfinished))
        }
      }, this.tools.times?.page ?? 1000)
    })
    const answer = this.tools.page(Math.max(this.saving, this.tools.edits.saving())).then((said) => (this.told = said))
    const said = await Promise.race([answer, never])
    clearTimeout(timer)
    this.silent = false
    return said
  }

  private async ask() {
    if (this.question || (this.saving === 0 && !this.silent)) return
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
