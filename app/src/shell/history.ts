import type { Patch } from '../shared/edit.gen'

export interface Step {
  title: string
  patch: Patch
  bytes: number
}

export type Direction = 'undo' | 'redo'

export const MOST = { steps: 200, bytes: 64 * 1024 * 1024 }

/** The patches of one open project: what was done, and what was undone. They never leave the shell. */
export class History {
  private done: Step[] = []
  private undone: Step[] = []

  constructor(private readonly most = MOST) {}

  /**
   * A new edit: what was undone before cannot come back. false: the patch is too large to keep. Then the earlier
   * patches are useless too, because each one fits only the files that the one after it leaves.
   */
  push(title: string, patch: Patch): boolean {
    this.undone = []
    const step = stepOf(title, patch)
    if (step.bytes > this.most.bytes) {
      this.done = []
      return false
    }
    this.done.push(step)
    this.trim()
    return true
  }

  peek(direction: Direction): Step | undefined {
    return (direction === 'undo' ? this.done : this.undone).at(-1)
  }

  /** The top step was taken back; `patch` takes that back again. */
  moved(direction: Direction, patch: Patch) {
    const [from, to] = direction === 'undo' ? [this.done, this.undone] : [this.undone, this.done]
    const step = from.pop()
    if (step === undefined) return
    const back = stepOf(step.title, patch)
    if (back.bytes > this.most.bytes) to.length = 0
    else to.push(back)
    this.trim()
  }

  clear() {
    this.done = []
    this.undone = []
  }

  titles() {
    return { undo: this.peek('undo')?.title ?? null, redo: this.peek('redo')?.title ?? null }
  }

  private trim() {
    const all = () => [...this.done, ...this.undone]
    // The step that is furthest from now goes first: the start of each stack.
    while (all().length > this.most.steps || all().reduce((sum, s) => sum + s.bytes, 0) > this.most.bytes) {
      if (this.done.length > 1 || this.undone.length === 0) this.done.shift()
      else this.undone.shift()
    }
  }
}

const stepOf = (title: string, patch: Patch): Step => ({ title, patch, bytes: Buffer.byteLength(JSON.stringify(patch)) })
