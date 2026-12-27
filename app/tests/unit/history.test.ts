import { describe, expect, it } from 'vitest'
import type { Patch } from '../../src/shared/edit.gen'
import { History, MOST, type Direction, type Step } from '../../src/shell/history'

const patch = (text: string): Patch => ({ form: 'patch-1', files: [{ file: 'project.yaml', before: null, after: null, splices: [{ at: 0, old: '', new: text }] }] })
const text = (p: Patch | undefined) => p?.files[0]?.splices[0]?.new

const top = (history: History, direction: Direction = 'undo') => history.peek(direction) as Step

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
          history.moved(direction, top(history, direction), patch(`back ${name}`))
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
      history.moved('undo', top(history), patch('x'))
    }
    expect(seen).toHaveLength(200)
    expect(seen.at(-1)).toBe('5')
  })

  it('keeps at most so many bytes, and nothing below a patch that is too large', () => {
    const size = Buffer.byteLength(JSON.stringify(patch('a'.repeat(100))))
    const history = new History({ steps: 200, bytes: 2 * size })
    for (const name of ['one', 'two', 'three']) expect(history.push(name, patch('a'.repeat(100)))).toBe(true)
    history.moved('undo', top(history), patch('x'))
    history.moved('undo', top(history), patch('x'))
    expect(history.peek('undo')).toBeUndefined() // 'one' is gone
    history.push('four', patch('x'))
    expect(history.push('huge', patch('a'.repeat(1000)))).toBe(false)
    history.clear()
    expect(history.titles()).toEqual({ undo: null, redo: null })
    expect(MOST).toEqual({ steps: 200, bytes: 64 * 1024 * 1024 })
  })

  it('when another step than the one that was sent is on top, nothing moves, and it says so', () => {
    const history = new History()
    history.push('one', patch('x'))
    const sent = top(history)
    history.push('two', patch('x'))
    expect(history.moved('undo', sent, patch('x'))).toBe(false)
    expect(history.titles()).toEqual({ undo: 'two', redo: null }) // Edits.forget clears it, and says so
  })

  it('with few bytes and patches of many sizes: never above the limits, and what stays are the nearest steps', () => {
    const large = (size: number) => patch('x'.repeat(size))
    const bytes = (p: Patch) => Buffer.byteLength(JSON.stringify(p))
    const limit = { steps: 6, bytes: bytes(large(400)) }
    const next = numbers(99)
    let shortened = 0
    for (let run = 0; run < 2000; run++) {
      const history = new History(limit)
      const inside = history as unknown as { done: Step[]; undone: Step[] }
      let done: string[] = []
      let undone: string[] = []
      for (let i = 0; i < 40; i++) {
        const what = next(3)
        const p = large([5, 50, 150, 300, 420][next(5)] as number) // 420 is above the limit
        const tooLarge = bytes(p) > limit.bytes
        if (what === 0) {
          expect(history.push(`${run}.${i}`, p)).toBe(!tooLarge)
          if (tooLarge) history.clear()
          undone = []
          done = tooLarge ? [] : [...done, `${run}.${i}`]
        } else {
          const direction = what === 1 ? 'undo' : 'redo'
          const [from, to] = what === 1 ? [done, undone] : [undone, done]
          const name = from.pop()
          expect(history.peek(direction)?.title).toBe(name)
          if (name === undefined) continue
          history.moved(direction, top(history, direction), p)
          if (tooLarge) to.length = 0
          else to.push(name)
        }
        const [d, u] = [inside.done.map((s) => s.title), inside.undone.map((s) => s.title)]
        expect(done.slice(done.length - d.length)).toEqual(d)
        expect(undone.slice(undone.length - u.length)).toEqual(u)
        if (u.length < undone.length) shortened++
        const all = [...inside.done, ...inside.undone]
        expect(all.length).toBeLessThanOrEqual(limit.steps)
        expect(all.reduce((sum, s) => sum + s.bytes, 0)).toBeLessThanOrEqual(limit.bytes)
        done = d
        undone = u
      }
    }
    expect(shortened).toBeGreaterThan(0)
  })
})
