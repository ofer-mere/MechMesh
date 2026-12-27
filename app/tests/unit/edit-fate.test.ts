// What becomes of a change when the program does not say it, says it late, or never ends.
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeEach, describe, expect, it } from 'vitest'
import type { Operation } from '../../src/shared/editing'
import { useEditStore } from '../../src/window/edit-store'
import { useStore } from '../../src/window/store'
import { bridgeTo, calls, ground, shell } from './edit-setup'

const g = ground('edit-fate')
const pids: number[] = []
const end = (pid: number) => {
  try {
    process.kill(pid) // only programs that this test started
  } catch {
    // gone already
  }
}
afterAll(() => {
  pids.forEach(end)
  g.remove()
})
const store = () => useEditStore.getState()
const main = () => useStore.getState()
const idle = async () => {
  await expect.poll(() => store().running || store().waiting > 0, { timeout: 25_000 }).toBe(false)
}
const yaml = (folder: string) => readFileSync(join(folder, 'project.yaml'), 'utf8')
const set = (typed: string): Operation => ({ set: { on: { kind: 'project', path: '' }, key: ['name'], typed } })
const OPS = { ops: [set('x')] }
const requests = (folder: string) => calls(folder).filter((c) => c.argv.includes('--request'))
const LOST = 'The change may have been made, but the program’s answer could not be read. It cannot be undone here, and neither can earlier steps.'
const CHANGED = 'The file was changed outside. Earlier steps can no longer be undone here.'

/** A shell with an open project in which one edit was done. */
async function opened(name: string, how: Record<string, unknown>, limits: Parameters<typeof shell>[0] = {}) {
  const folder = g.project(name)
  const s = shell(limits)
  await s.open(folder)
  expect(await s.edits.apply(OPS)).toMatchObject({ kind: 'done', undo: 'Do set' })
  const one = yaml(folder)
  g.project(name, how)
  return { ...s, folder, one }
}

describe('the program wrote, but its answer cannot be used', () => {
  it.each([
    ['wrote-garbage', 'not JSON text'],
    ['wrote-crash', 'could not do its work'],
    ['wrote-huge', 'is larger than'],
    ['wrote-new-member', 'does not have the form'],
  ])('%s: the project is read again, and nobody else is blamed', async (mode, words) => {
    const { edits, folder, one } = await opened(mode, { edit: mode, mark: 'zebra' }, { bytes: 1_000_000 })
    const lost = await edits.apply(OPS)
    expect(yaml(folder)).not.toBe(one)
    expect(lost).toMatchObject({ kind: 'unknown', changed: true, undo: null, reread: { values: { things: [{ values: [{ text: '2' }] }] } }, message: expect.stringContaining(words) as string })
    expect(lost).toMatchObject({ message: expect.stringContaining(LOST) as string })
    expect(JSON.stringify(lost)).toContain(mode === 'wrote-crash' ? '"details":"thread' : '"unread":null')
    expect((lost as { message: string }).message).not.toContain('zebra')
    expect(await edits.outside()).toBeNull()
    g.project(mode)
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'done', undo: 'Do set' })
  })

  it('"ok" with the exit code of a refusal is not taken as done; the files are as before, so the history stays', async () => {
    const { edits, folder, one } = await opened('ok-exit1', { edit: 'ok-exit1' })
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'unknown', changed: false, undo: 'Do set', message: expect.stringContaining('The change was not made.') as string })
    expect(yaml(folder)).toBe(one)
    g.project('ok-exit1')
    expect(await edits.undo()).toMatchObject({ kind: 'done', undo: null })
  })

  it('an undo whose answer is lost clears the history too', async () => {
    const { edits } = await opened('undo-lost', { edit: 'wrote-garbage' })
    expect(await edits.undo()).toMatchObject({ kind: 'unknown', changed: true, undo: null, redo: null })
  })
})

describe('over the time limit', () => {
  it('the answer is taken when it comes: the step can be undone', async () => {
    const { edits, folder, one } = await opened('late', { edit: 'slow', delay: 8000 }, { milliseconds: 5000 })
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'working', undo: 'Do set' })
    expect(yaml(folder)).toBe(one)
    expect(await edits.outside()).toBeNull()
    expect(await edits.late()).toMatchObject({ kind: 'done', done: { result: { values: { things: [{ values: [{ text: '2' }] }] } } } })
    g.project('late')
    expect(await edits.undo()).toMatchObject({ kind: 'done', undo: 'Do set', redo: 'Do set' })
    expect(yaml(folder)).toBe(one)
  })

  it('and when another project is open by then, the person hears that it was made', async () => {
    const { edits, open } = await opened('late-away', { edit: 'slow', delay: 8000 }, { milliseconds: 5000 })
    const number = edits.state().project
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'working' })
    await open(g.project('late-other'))
    expect(await edits.late(number)).toMatchObject({ kind: 'stale', made: true })
  })

  it('a program that never ends: its number is named, one folder is held by all its programs, and ending it gives the project back', async () => {
    const { edits, folder, open } = await opened('hang', { edit: 'never' }, { milliseconds: 5000 })
    const over = await edits.apply(OPS)
    const pid = requests(folder).at(-1)?.pid ?? 0
    pids.push(pid)
    expect(over).toMatchObject({ kind: 'working', message: expect.stringContaining(`end the process ${pid}`) as string })
    const still = `still working on the last change of this project. Try again when it has ended. If it never ends, end the process ${pid} `
    await expect(open(folder)).rejects.toThrow(still)
    // "New project" in the same folder does not free it, and starts nothing beside the first program.
    const before = calls(folder).length
    await expect(edits.create(folder)).rejects.toThrow(still)
    await expect(edits.apply(OPS)).rejects.toThrow(still)
    expect(calls(folder)).toHaveLength(before)
    g.project('hang')
    end(pid)
    expect(await edits.late()).toMatchObject({ kind: 'unknown', changed: false, undo: 'Do set' })
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'done' })
  })
})

describe('what the page alone must not be trusted with', () => {
  it('one refusal because of a lock is no right to remove a later lock', async () => {
    const { edits, folder, open } = await opened('lock', { edit: 'busy' })
    const lock = join(folder, 'project.yaml.mechmesh-new')
    expect(await edits.apply(OPS)).toMatchObject({ refusal: { code: 'busy' } })
    g.project('lock')
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'done' })
    writeFileSync(lock, 'the project of another MechMesh that writes now')
    await expect(edits.breakLock()).rejects.toThrow('only be removed after')
    g.project('lock', { edit: 'busy' })
    await edits.apply(OPS)
    await open(g.project('lock-other'))
    await open(folder)
    await expect(edits.breakLock()).rejects.toThrow('only be removed after')
    expect(existsSync(lock)).toBe(true)
  })

  it.each(['fits', 'library'] as const)('thirty calls of %s at once: one program is left', async (what) => {
    const { edits, folder } = await opened(`many-${what}`, { [what]: 'slow', delay: 4000 })
    const all = Array.from({ length: 30 }, (_, i) => (what === 'fits' ? edits.fits(`gps${i}.uart`) : edits.library()))
    const ended = await Promise.allSettled(all)
    expect(ended.filter((r) => r.status === 'fulfilled')).toHaveLength(1)
    expect(ended[0]).toMatchObject({ reason: { message: 'A newer question took the place of this one.' } })
    expect(ended.at(-1)?.status).toBe('fulfilled')
    const started = calls(folder).filter((c) => c.argv[0] === what)
    for (const c of started) expect(() => process.kill(c.pid, 0)).toThrow() // none is left behind
  })

  it('opening B does not end the reading that an edit of A needs; a newer opening ends the older one', async () => {
    const { program } = await opened('read-a', {})
    const [a, b, c] = ['read-a', 'read-b', 'read-c'].map((name) => g.project(name)) as [string, string, string]
    const again = program.read(a, 'again')
    const older = program.read(b)
    const ended = Promise.allSettled([again, older, program.read(c)])
    expect((await ended).map((r) => (r.status === 'rejected' ? String(r.reason) : r.status))).toEqual(['fulfilled', 'Error: The check was stopped.', 'fulfilled'])
  })

  it('at most 100 calls wait for one folder', async () => {
    const { edits, folder } = await opened('turns', {})
    let release: () => void = () => undefined
    const first = edits.reading(folder, () => new Promise<void>((done) => (release = done)))
    const all = Array.from({ length: 130 }, () => edits.reading(folder, () => Promise.resolve(1)))
    const ended = Promise.allSettled(all)
    await expect(all[100]).rejects.toThrow('100 other things are waiting already')
    release()
    await first
    expect((await ended).filter((r) => r.status === 'fulfilled')).toHaveLength(100)
    expect(await edits.reading(folder, () => Promise.resolve(2))).toBe(2)
  })

  it('a project that could not be read again takes no change, whatever the page asks', async () => {
    const { edits, folder, open } = await opened('unread', {})
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    g.project('unread', { mode: 'fail' })
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'refused', refusal: { code: 'changed-since' }, reread: null, unread: { message: expect.stringContaining('can only be looked at') as string } })
    const sent = requests(folder).length
    expect(edits.state()).toMatchObject({ editable: false, undo: null })
    await expect(edits.apply(OPS)).rejects.toThrow('can only be looked at')
    expect(requests(folder)).toHaveLength(sent)
    g.project('unread')
    await open(folder)
    expect(await edits.apply(OPS)).toMatchObject({ kind: 'done' })
  })

  it('half a character, a circle: refused before a program starts, in our own words', async () => {
    const { edits, folder } = await opened('half', {})
    const before = calls(folder).length
    const circle: Record<string, unknown> = {}
    circle['self'] = circle
    await expect(edits.apply({ ops: [set('a\ud800b')] })).rejects.toThrow('broken in half')
    await expect(edits.apply({ ops: [circle] })).rejects.toThrow('This request is not allowed')
    await expect(edits.apply({ ops: [{ set: 1n }] })).rejects.toThrow('This request is not allowed')
    expect(calls(folder)).toHaveLength(before)
    expect(await edits.apply({ ops: [set('whole \u{1f600} \\ud800')] })).toMatchObject({ kind: 'done' })
  })
})

describe('the store', () => {
  let s: ReturnType<typeof bridgeTo>
  const inStore = async (name: string, how: Record<string, unknown> = {}, limits: Parameters<typeof shell>[0] = {}) => {
    s = bridgeTo(shell(limits))
    const folder = g.project(name, how)
    await main().open(folder)
    await expect.poll(() => store().library).not.toBeNull()
    return folder
  }
  beforeEach(() => {
    if (main().folder !== null) main().close()
    store().dismissLost()
  })

  it('a lost answer and a focus behind it: said once, and not as a change from outside', async () => {
    await inStore('store-lost', { edit: 'wrote-crash', mark: 'zebra' })
    store().apply([set('a')])
    store().apply([set('b')])
    store().focus()
    await idle()
    expect(store()).toMatchObject({ message: null, undoTitle: null, details: expect.stringContaining('zebra') as string })
    expect(store().lost).toEqual([`${LOST} The mechmesh program could not do its work. 1 further action was not done.`])
    expect(store().values?.things[0]?.values[0]?.text).toBe('1')
  })

  it('the answer is garbage and nothing was written: the reason, and what else was not done', async () => {
    const folder = await inStore('store-garbage', { edit: 'garbage' })
    for (const name of ['a', 'b', 'c']) store().apply([set(name)])
    await idle()
    expect(requests(folder)).toHaveLength(1)
    expect(store().message).toMatch(/^The change was not made\. /)
    expect(store().lost).toEqual([expect.stringMatching(/^2 further actions were not done, because of this: The change was not made\. /) as string])
  })

  it('many questions one after another while a line is drawn: the last is answered, and no old one shows an error', async () => {
    await inStore('store-drags', { fits: 'slow', delay: 700 })
    const drags = Array.from({ length: 6 }, (_, i) => store().dragStart(`gps${i}.uart`))
    await Promise.all(drags)
    expect(store()).toMatchObject({ message: null, details: null, lost: [], drag: { port: 'gps5.uart', answer: expect.anything() as unknown } })
  })

  it('over the time limit nothing that waits is lost', async () => {
    const folder = await inStore('store-late', { edit: 'slow', delay: 8000 }, { milliseconds: 5000 })
    store().apply([set('a')])
    store().apply([set('b')])
    await expect.poll(() => store().message, { timeout: 20_000 }).toContain('It is left to finish')
    expect(store()).toMatchObject({ running: true, waiting: 1 })
    g.project('store-late')
    await idle()
    expect(requests(folder)).toHaveLength(2)
    expect(store()).toMatchObject({ message: null, lost: [], undoTitle: 'Do set' })
    expect(yaml(folder).match(/^# edit /gm)).toHaveLength(2)
  })

  it('a project that cannot be read again can only be looked at, until it can', async () => {
    const folder = await inStore('store-unread')
    store().apply([set('a')])
    await idle()
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    g.project('store-unread', { mode: 'fail' })
    store().apply([set('b')])
    await idle()
    expect(store()).toMatchObject({ editable: false, message: null, undoTitle: null, why: expect.stringContaining('can only be looked at') as string })
    expect(store().lost).toEqual(['The file was changed outside. Earlier steps can no longer be undone here, and this change was not made.', store().why])
    expect(store().details).toContain('the core library was not found')
    store().focus()
    await idle()
    expect(store().lost).toHaveLength(2) // not said again at every focus
    g.project('store-unread')
    await main().checkAgain()
    await expect.poll(() => store().editable).toBe(true)
    store().apply([set('c')])
    await idle()
    expect(store()).toMatchObject({ undoTitle: 'Do set', message: null })
  })

  it('and coming back to the window gives it back too', async () => {
    const folder = await inStore('store-unread-focus')
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    g.project('store-unread-focus', { mode: 'fail' })
    store().focus()
    await idle()
    expect(store()).toMatchObject({ editable: false, lost: [expect.stringContaining('can only be looked at') as string] })
    g.project('store-unread-focus')
    store().focus()
    await expect.poll(() => store().editable).toBe(true)
    expect(store().lost).toEqual([expect.any(String), CHANGED])
  })

  it('a new project that is made while another one is read is opened after it', async () => {
    const made = join(g.root, 'made', 'team')
    s = bridgeTo(shell({ choose: () => made }))
    await main().open(g.project('new-a'))
    let release: () => void = () => undefined
    s.hold.set('open', new Promise((done) => (release = done)))
    const opening = main().open(g.project('new-b'))
    const making = store().newProject()
    await expect.poll(() => existsSync(join(made, 'project.yaml'))).toBe(true)
    release()
    await Promise.all([opening, making])
    expect(main().folder).toBe(made)
    // and when it cannot be opened, the person hears where it is
    rmSync(join(made, 'project.yaml'))
    s.hold.set('new-project', new Promise((done) => (release = done)))
    const again = store().newProject()
    await expect.poll(() => existsSync(join(made, 'project.yaml'))).toBe(true)
    rmSync(join(made, 'project.yaml'))
    main().close()
    release()
    await again
    expect(store().lost.at(-1)).toContain(`The new project was made in the folder “${made}”, but it is not open.`)
  })
})
