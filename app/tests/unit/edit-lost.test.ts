// What was not made stays said until the person takes it away.
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeEach, describe, expect, it } from 'vitest'
import type { Operation } from '../../src/shared/editing'
import { MOST_LOST, MOST_WAITING, useEditStore, withLost } from '../../src/window/edit-store'
import { useStore } from '../../src/window/store'
import { bridgeTo, calls, ground, shell } from './edit-setup'

const g = ground('edit-lost')
afterAll(g.remove)
const store = () => useEditStore.getState()
const main = () => useStore.getState()
const idle = async () => {
  await expect.poll(() => store().running || store().waiting > 0, { timeout: 25_000 }).toBe(false)
}
const set = (typed: string): Operation => ({ set: { on: { kind: 'project', path: '' }, key: ['name'], typed } })
const CHANGED = 'The file was changed outside. Earlier steps can no longer be undone here.'
async function opened(name: string, how: Record<string, unknown> = {}, editable = true) {
  const s = bridgeTo(shell())
  const folder = g.project(name, how)
  await main().open(folder)
  await expect.poll(() => [store().editable, store().why !== null]).toEqual([editable, !editable])
  return { ...s, folder }
}
beforeEach(() => {
  if (main().folder !== null) main().close()
  store().dismissLost()
  store().dismiss()
})

describe('what was not made', () => {
  it('"100 actions are waiting already" stays after the action that runs has ended', async () => {
    const { folder } = await opened('full', { edit: 'slow', delay: 300 })
    for (let i = 0; i < MOST_WAITING + 3; i++) store().apply([set(`n${i}`)])
    const full = [`This was not done, because 100 actions are waiting already. (2 times)`]
    expect(store().lost).toEqual(full)
    await expect.poll(() => calls(folder).filter((c) => c.argv.includes('--request')).length, { timeout: 10_000 }).toBeGreaterThan(2)
    expect(store().lost).toEqual(full)
    main().close()
    await expect.poll(() => store().lost.at(-1)).toContain('cannot be undone here') // the one that ran
  })

  it('"2 further actions were not done" stays when the next action is done, and names the reason', async () => {
    await opened('refused', { refuseAt: 2 })
    for (const name of ['a', 'b', 'c', 'd']) store().apply([set(name)])
    await idle()
    const lost = ['2 further actions were not done, because of this: the stand-in refuses this']
    expect(store()).toMatchObject({ message: 'the stand-in refuses this', lost })
    store().apply([set('e')])
    await idle()
    expect(store()).toMatchObject({ message: null, undoTitle: 'Do set', lost })
    store().dismiss() // only about the last action
    expect(store().lost).toEqual(lost)
    store().dismissLost(0)
    expect(store().lost).toEqual([])
  })

  it('back at the window and Ctrl+Z at once: both sentences are there', async () => {
    const { folder } = await opened('focus-undo')
    store().apply([set('a')])
    await idle()
    writeFileSync(join(folder, 'project.yaml'), `${readFileSync(join(folder, 'project.yaml'), 'utf8')}# by hand\n`)
    store().focus()
    store().undo()
    await idle()
    expect(store()).toMatchObject({ message: null, lost: [CHANGED] })
  })

  it('a change that was refused because the file was changed outside is said there too', async () => {
    const { folder } = await opened('since')
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    store().apply([set('a')])
    store().apply([set('b')])
    await idle()
    store().apply([set('c')])
    await idle()
    expect(store()).toMatchObject({ message: null, undoTitle: 'Do set', lost: ['The file was changed outside. Earlier steps can no longer be undone here, and this change was not made. 1 further action was not done.'] })
  })

  it('holds at most 20 messages, counts the same words, and turns the oldest into a number', () => {
    let lost: string[] = []
    for (let i = 1; i <= 25; i++) lost = withLost(lost, `message ${i}`)
    expect(lost).toHaveLength(MOST_LOST)
    expect(lost.slice(0, 2)).toEqual(['And 6 earlier messages that are not listed any more.', 'message 7'])
    lost = withLost(withLost(lost, 'message 25'), 'message 25')
    expect(lost.at(-1)).toBe('message 25 (3 times)')
    expect(withLost(lost, 'message 2')).toHaveLength(MOST_LOST) // the start of another message is not the same one
    expect(withLost(['message 25'], 'message 2')).toEqual(['message 25', 'message 2'])
  })
})

describe('reading the open project again', () => {
  it('asks for no parts list when the project cannot be read, and for one when it can be read again', async () => {
    const { folder } = await opened('unreadable', { fixture: 'broken-01-duplicate-key', library: 'refused' }, false)
    expect(main().view?.readable).toBe(false)
    await expect.poll(() => store().running).toBe(false)
    expect(calls(folder).map((c) => c.argv[0])).not.toContain('library')
    expect(store()).toMatchObject({ message: null, library: null })
    g.project('unreadable', { fixture: 'team' })
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# repaired by hand\n')
    store().focus()
    await expect.poll(() => store().library, { timeout: 10_000 }).not.toBeNull()
    expect(main().view?.readable).toBe(true)
  })

  it('an answer to an older question for the parts list says nothing', async () => {
    const { hold, seen } = await opened('twice')
    await expect.poll(() => store().library).not.toBeNull()
    let release: () => void = () => undefined
    hold.set('library', new Promise((done) => (release = done)))
    seen.length = 0
    const first = store().refresh()
    await expect.poll(() => seen).toContain('library>')
    await store().refresh()
    const { library } = store()
    release()
    await first
    expect(library).not.toBeNull()
    expect(store().library).toBe(library)
  })
})
