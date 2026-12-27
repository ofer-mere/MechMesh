import type { Patch } from '../shared/edit.gen'

export interface Step {
  title: string
  patch: Patch
  bytes: number
}

export type Direction = 'undo' | 'redo'

export const MOST = { steps: 200, bytes: 64 * 1024 * 1024 }

/** The patches of one open project: what was done, and what was undone. They never leave the shell. Nobody but
 * `Edits.forget` clears them, because the person must hear of it. */
export class History {
  private done: Step[] = []
  private undone: Step[] = []
  private dropped: keyof typeof MOST | null = null

  constructor(readonly most = MOST) {}

  /**
   * A new edit: what was undone before cannot come back. false: the patch is too large to keep. Then the caller must
   * clear the history, because each earlier patch fits only the files that the one after it leaves.
   */
  push(title: string, patch: Patch): boolean {
    this.undone = []
    const step = stepOf(title, patch)
    if (step.bytes > this.most.bytes) return false
    this.done.push(step)
    this.trim()
    return true
  }

  peek(direction: Direction): Step | undefined {
    return (direction === 'undo' ? this.done : this.undone).at(-1)
  }

  /**
   * `step` was taken back; `patch` takes that back again. false: it is not the top step, so the history does not fit
   * the files any more, and the caller must clear it.
   */
  moved(direction: Direction, step: Step, patch: Patch): boolean {
    const [from, to] = direction === 'undo' ? [this.done, this.undone] : [this.undone, this.done]
    if (from.at(-1) !== step) return false
    from.pop()
    const back = stepOf(step.title, patch)
    if (back.bytes > this.most.bytes) {
      to.length = 0
      this.dropped = 'bytes'
    } else to.push(back)
    this.trim()
    return true
  }

  clear() {
    this.done = []
    this.undone = []
  }

  /** Which limit made steps go since the last call. null: none went. */
  takeDropped() {
    const { dropped } = this
    this.dropped = null
    return dropped
  }

  titles() {
    return { undo: this.peek('undo')?.title ?? null, redo: this.peek('redo')?.title ?? null }
  }

  private trim() {
    const all = () => [...this.done, ...this.undone]
    // The step that is furthest from now goes first: the start of each stack.
    while (all().length > this.most.steps || all().reduce((sum, s) => sum + s.bytes, 0) > this.most.bytes) {
      this.dropped = all().length > this.most.steps ? 'steps' : 'bytes'
      if (this.done.length > 1 || this.undone.length === 0) this.done.shift()
      else this.undone.shift()
    }
  }
}

const stepOf = (title: string, patch: Patch): Step => ({ title, patch, bytes: Buffer.byteLength(JSON.stringify(patch)) })
