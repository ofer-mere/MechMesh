import { describe, expect, it } from 'vitest'
import type { Patch } from '../../src/shared/edit.gen'
import { History, MOST } from '../../src/shell/history'

const patch = (text: string): Patch => ({ form: 'patch-1', files: [{ file: 'project.yaml', before: null, after: null, splices: [{ at: 0, old: '', new: text }] }] })
const text = (p: Patch | undefined) => p?.files[0]?.splices[0]?.new

/** A source of numbers that is the same every time. */
function numbers(seed: number) {
  return (below: number) => {
    seed = (seed * 48271) % 2147483647
    return seed % below
  }
}

describe('the history', () => {
  it('does what a simple model does, in 1,000 random orders', () => {
    const next = numbers(7)
    for (let run = 0; run < 1000; run++) {
      const history = new History({ steps: 5, bytes: MOST.bytes })
      let done: string[] = []
      let undone: string[] = []
      for (let i = 0; i < 30; i++) {
        const what = next(3)
        if (what === 0) {
          const name = `${run}.${i}`
          history.push(name, patch(name))
          done = [...done, name].slice(-5)
          undone = []
        } else {
          const direction = what === 1 ? 'undo' : 'redo'
          const [from, to] = what === 1 ? [done, undone] : [undone, done]
          const name = from.pop()
          expect(history.peek(direction)?.title).toBe(name)
          if (name === undefined) continue
          expect(text(history.peek(direction)?.patch)).toContain(name)
          history.moved(direction, patch(`back ${name}`))
          to.push(name)
        }
        expect(history.titles()).toEqual({ undo: done.at(-1) ?? null, redo: undone.at(-1) ?? null })
      }
    }
  })

  it('keeps at most 200 steps, and drops the oldest', () => {
    const history = new History()
    for (let i = 0; i < 205; i++) history.push(String(i), patch('x'))
    const seen: string[] = []
    for (let step = history.peek('undo'); step; step = history.peek('undo')) {
      seen.push(step.title)
      history.moved('undo', patch('x'))
    }
    expect(seen).toHaveLength(200)
    expect(seen.at(-1)).toBe('5')
  })

  it('keeps at most so many bytes, and nothing below a patch that is too large', () => {
    const size = Buffer.byteLength(JSON.stringify(patch('a'.repeat(100))))
    const history = new History({ steps: 200, bytes: 2 * size })
    for (const name of ['one', 'two', 'three']) expect(history.push(name, patch('a'.repeat(100)))).toBe(true)
    history.moved('undo', patch('x'))
    history.moved('undo', patch('x'))
    expect(history.peek('undo')).toBeUndefined() // 'one' is gone
    history.push('four', patch('x'))
    expect(history.push('huge', patch('a'.repeat(1000)))).toBe(false)
    expect(history.titles()).toEqual({ undo: null, redo: null })
    expect(MOST).toEqual({ steps: 200, bytes: 64 * 1024 * 1024 })
  })
})
