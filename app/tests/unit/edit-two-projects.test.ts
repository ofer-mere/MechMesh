// An action is done on the project that the person saw, or not at all, and then it is said.
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeEach, describe, expect, it } from 'vitest'
import type { Operation } from '../../src/shared/editing'
import { useEditStore } from '../../src/window/edit-store'
import { useStore } from '../../src/window/store'
import { bridgeTo, calls, ground, shell } from './edit-setup'

const g = ground('edit-two-projects')
afterAll(g.remove)
const store = () => useEditStore.getState()
const main = () => useStore.getState()
const idle = async () => {
  await expect.poll(() => store().running || store().waiting > 0, { timeout: 25_000 }).toBe(false)
}
const yaml = (folder: string) => readFileSync(join(folder, 'project.yaml'), 'utf8')
const requests = (folder: string) => (existsSync(join(folder, 'stand-in-calls.jsonl')) ? calls(folder).filter((c) => c.argv.includes('--request')) : [])
const set = (typed: string): Operation => ({ set: { on: { kind: 'project', path: '' }, key: ['description'], typed } })
const OPENING = 'This was not done, because another project is being opened.'

async function two(name: string, how: Record<string, unknown> = {}) {
  const s = bridgeTo(shell())
  const [a, b] = [g.project(`${name}-a`, how), g.project(`${name}-b`)]
  await main().open(a)
  await expect.poll(() => store().library).not.toBeNull()
  return { s, a, b }
}
/** Holds one answer of the shell back, until the function that it gives is called. */
function held(s: ReturnType<typeof bridgeTo>, channel: string) {
  let release: () => void = () => undefined
  s.hold.set(channel, new Promise((done) => (release = done)))
  return () => {
    release()
  }
}

beforeEach(() => {
  if (main().folder !== null) main().close()
  store().dismissLost()
})

describe('two projects', () => {
  it('an action while the other project is on its way to the page is not done in either', async () => {
    const { s, a, b } = await two('gap')
    const release = held(s, 'open')
    const opening = main().open(b)
    await expect.poll(() => s.program.project()?.folder).toBe(b) // the shell has B already
    expect(main().folder).toBe(a) // the page still shows A
    store().apply([set('typed for A')])
    store().undo()
    await idle()
    release()
    await opening
    await expect.poll(() => store().editable).toBe(true)
    expect([...requests(a), ...requests(b)]).toEqual([])
    expect(store().lost).toEqual([`${OPENING} (2 times)`])
    store().apply([set('typed for B')])
    await idle()
    expect(requests(b)).toHaveLength(1)
  })

  it('the shell itself refuses every call with the number of another opening', async () => {
    const { s, a, b } = await two('numbers')
    const old = s.edits.state().project
    await s.open(a) // F5 keeps the number
    expect(s.edits.state().project).toBe(old)
    await s.open(b)
    for (const number of [old, undefined, null, String(old + 1), a]) {
      expect(await s.channels.get('edit')?.({ ops: [set('x')] }, number)).toMatchObject({ kind: 'stale', made: false })
      expect(await s.channels.get('undo')?.(number)).toMatchObject({ kind: 'stale' })
      expect(await s.channels.get('redo')?.(number)).toMatchObject({ kind: 'stale' })
      expect(await s.channels.get('edit-outside')?.(number)).toBeNull()
      for (const words of [['break-lock', number], ['library', number], ['fits', 'gps.uart', undefined, number]]) {
        await expect(s.channels.get(words[0] as string)?.(...words.slice(1)) as Promise<unknown>).rejects.toThrow('Another project is open now')
      }
    }
    expect(calls(b).map((c) => c.argv[0])).toEqual(['view'])
    await s.open(a) // the same folder again, after another one: a new number
    expect(await s.edits.apply({ ops: [set('x')] }, old)).toMatchObject({ kind: 'stale' })
  })

  it('an action that waited for its turn in the shell is not done after another project was opened', async () => {
    const { s, a, b } = await two('turn')
    let release: () => void = () => undefined
    const reading = s.edits.reading(a, () => new Promise<void>((done) => (release = done)))
    const waits = s.edits.apply({ ops: [set('x')] })
    await s.open(b)
    release()
    await reading
    expect(await waits).toMatchObject({ kind: 'stale', made: false })
    expect([...requests(a), ...requests(b)]).toEqual([])
  })

  it('what waits is thrown away when the other project is asked for, and it is said', async () => {
    const { s, a, b } = await two('waits', { edit: 'slow', delay: 3000 })
    for (const name of ['one', 'two', 'three']) store().apply([set(name)])
    await expect.poll(() => requests(a).length).toBe(1)
    const release = held(s, 'open')
    const opening = main().open(b)
    expect(store().lost).toEqual(['Another project was opened. 2 further actions were not done.'])
    await expect.poll(() => s.program.project()?.folder).toBe(b)
    await expect.poll(() => yaml(a)).toContain('# edit')
    release()
    await opening
    await idle()
    expect(requests(a)).toHaveLength(1)
    expect(requests(b)).toEqual([])
    // The one that ran is made, and the person hears that it cannot be undone.
    await expect.poll(() => store().lost.at(-1)).toContain('It is made now, and cannot be undone here.')
    expect(store().lost).toHaveLength(2)
  })

  it('when the other project cannot be opened, this one can still be changed', async () => {
    const { a } = await two('fails')
    await main().open(join(g.root, 'nothing-there'))
    expect(main()).toMatchObject({ folder: a, opening: null, problem: expect.stringContaining('no folder') as string })
    await main().checkAgain()
    store().apply([set('still A')])
    await idle()
    expect(requests(a)).toHaveLength(1)
    expect(store()).toMatchObject({ undoTitle: 'Do set', lost: [] })
  })

  it('an opening that is not done, because something is being read, leaves the project as it is', async () => {
    const { s, a, b } = await two('busy')
    const release = held(s, 'check')
    const again = main().checkAgain()
    await main().open(b) // does nothing: one thing at a time
    store().apply([set('still A')])
    release()
    await again
    await idle()
    expect(main().folder).toBe(a)
    expect(requests(a)).toHaveLength(1)
    expect(store().lost).toEqual([])
  })

  it('actions of the new project do not wait for a slow one of the old project', async () => {
    const { b } = await two('no-wait', { edit: 'slow', delay: 8000 })
    store().apply([set('slow')])
    await main().open(b)
    await expect.poll(() => store().library).not.toBeNull()
    store().apply([set('quick')])
    await idle()
    expect(requests(b)).toHaveLength(1)
    expect(store()).toMatchObject({ undoTitle: 'Do set', lost: [] }) // the slow one still runs
    await expect.poll(() => store().lost, { timeout: 20_000 }).toHaveLength(1)
    expect(store().undoTitle).toBe('Do set')
  })

  it('after the person closed the project the shell has none, and opening it again gives a new number', async () => {
    const { s, a } = await two('closed')
    const old = s.edits.state().project
    main().close()
    await expect.poll(() => s.edits.state().editable).toBe(false)
    expect(await s.edits.apply({ ops: [set('x')] }, old)).toMatchObject({ kind: 'stale' })
    expect(() => s.edits.all.source()).toThrow('Open a project first.')
    await main().open(a)
    await expect.poll(() => store().editable).toBe(true)
    expect(s.edits.state().project).not.toBe(old)
  })
})
