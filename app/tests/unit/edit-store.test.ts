// The store of the page, with the shell's channels and the stand-in behind it, and no window.
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeEach, describe, expect, it } from 'vitest'
import { onTheMap } from '../../src/map/things'
import type { Operation } from '../../src/shared/editing'
import { MOST_WAITING, useEditStore } from '../../src/window/edit-store'
import { useStore } from '../../src/window/store'
import { fixtures } from '../fixtures'
import { bridgeTo, calls, ground, shell } from './edit-setup'

const g = ground('edit-store-test')
afterAll(g.remove)

let { seen, hold } = { seen: [] as string[], hold: new Map<string, Promise<void>>() }
let chosen: string | null = null
function page(options: Parameters<typeof shell>[0] = {}) {
  const s = bridgeTo(shell({ choose: () => chosen, ...options }))
  ;({ seen, hold } = s)
  return s
}

const store = () => useEditStore.getState()
const main = () => useStore.getState()
const idle = async () => {
  await expect.poll(() => store().running || store().waiting > 0, { timeout: 25_000 }).toBe(false)
}
async function opened(name: string, how: Record<string, unknown> = {}, options: Parameters<typeof shell>[0] = {}) {
  const s = page(options)
  const folder = g.project(name, how)
  await main().open(folder)
  await expect.poll(() => store().library).not.toBeNull()
  seen.length = 0
  return { ...s, folder }
}
const fixture = (name: string) => fixtures.find((f) => f.name === name) as (typeof fixtures)[number]
const set = (typed: string): Operation => ({ set: { on: { kind: 'project', path: '' }, key: ['name'], typed } })
const sent = (folder: string) =>
  calls(folder)
    .filter((c) => c.argv.includes('--request'))
    .map((c) => JSON.parse(c.stdin) as { ops?: Operation[]; take_back?: unknown })

beforeEach(() => {
  main().close()
  store().dismissLost()
  chosen = null
})

describe('the store for editing', () => {
  it('walks through a new project, as in the design of milestone 2', async () => {
    page()
    chosen = join(g.root, 'walk', 'team') // the stand-in answers a folder without stand-in.json by its name
    await store().newProject()
    expect(main().folder).toBe(chosen)
    await expect.poll(() => store().editable).toBe(true)
    writeFileSync(join(chosen, 'stand-in.json'), JSON.stringify({ fixture: 'team', then: 'ground-robot' }))
    await main().checkAgain()
    const part = (path: string) => ({ kind: 'part' as const, path })
    const port = (path: string) => ({ kind: 'port' as const, path })
    const walk: Operation[][] = [
      [{ 'add-part': { type: 'lib/computer', name: 'computer' } }, { place: { places: [{ on: part('computer'), at: [0, 0] }] } }],
      [{ 'add-part': { type: 'lib/gps-receiver', name: 'gps' } }],
      [{ 'add-part': { type: 'lib/battery', name: 'battery' } }],
      [{ 'add-body': { name: 'robot' } }],
      [{ set: { on: part('gps'), key: ['body'], typed: 'robot' } }],
      [
        { set: { on: { kind: 'project', path: '' }, key: ['world', 'origin', 'latitude'], typed: '52deg' } },
        { set: { on: { kind: 'project', path: '' }, key: ['world', 'origin', 'longitude'], typed: '5deg' } },
      ],
      [{ connect: { ports: [port('gps.uart'), port('computer.uart0')] } }],
      [{ connect: { ports: [port('battery.out'), port('computer.power')] } }],
      [{ set: { on: port('gps.uart'), key: ['baud'], typed: '115200' } }],
      [{ replug: { link: { kind: 'link', path: 'gps_computer' }, from: port('computer.uart0'), to: port('computer.uart1') } }],
      [{ rename: { on: part('gps'), name: 'gps2' } }],
      [{ remove: { things: [part('gps2')], with_uses: true } }],
    ]
    for (const ops of walk) store().apply(ops)
    await idle()
    expect(sent(chosen).map((r) => r.ops)).toEqual(walk)
    expect(store()).toMatchObject({ undoTitle: 'Do remove', redoTitle: null, message: null })
    store().undo()
    store().undo()
    store().redo()
    await idle()
    expect(sent(chosen).slice(walk.length).map((r) => r.ops === undefined)).toEqual([true, true, true])
    expect(store()).toMatchObject({ undoTitle: 'Do rename', redoTitle: 'Do remove' })
    expect(readFileSync(join(chosen, 'project.yaml'), 'utf8').match(/^# edit /gm)).toHaveLength(walk.length - 1)
  })

  it('replaces view, findings and values together, and reads nothing again', async () => {
    const { folder } = await opened('together', { then: 'ground-robot' })
    const { view, findings } = fixture('ground-robot')
    store().apply([set('x')])
    await idle()
    expect(main().view).toEqual(view)
    expect(main().findings).toEqual(onTheMap(view, findings))
    expect(store().values?.things[0]?.values[0]?.text).toBe('1')
    expect(seen.filter((s) => s === 'open>' || s === 'library>' || s === 'edit-state>')).toEqual([])
    expect(calls(folder).filter((c) => c.argv[0] === 'view')).toHaveLength(1)
  })

  it('after a place only the layout changes', async () => {
    await opened('placed', { then: 'ground-robot' })
    const before = main()
    store().apply([{ place: { places: [{ on: { kind: 'part', path: 'a' }, at: [1, 2] }] } }])
    await idle()
    expect(main().findings).toBe(before.findings)
    expect(main().view?.parts).toBe(before.view?.parts)
    expect(main().view).not.toBe(before.view)
  })

  it('ten edits sent at once arrive, all of them, in order', async () => {
    const { folder } = await opened('ten', { edit: 'slow', delay: 50 })
    const ten = Array.from({ length: 10 }, (_, i) => [set(`n${i}`)])
    for (const ops of ten) store().apply(ops)
    expect(store().waiting).toBe(9)
    await idle()
    expect(sent(folder).map((r) => r.ops)).toEqual(ten)
  })

  it('after a refusal nothing that waits is done, and it says how many', async () => {
    const { folder } = await opened('fourth', { refuseAt: 4 })
    for (let i = 0; i < 10; i++) store().apply([set(`n${i}`)])
    await idle()
    expect(sent(folder)).toHaveLength(4)
    expect(store().message).toBe('the stand-in refuses this')
    expect(store().lost).toEqual(['6 further actions were not done, because of this: the stand-in refuses this'])
    expect(readFileSync(join(folder, 'project.yaml'), 'utf8').match(/^# edit /gm)).toHaveLength(3)
  })

  it('says so when the queue is full', async () => {
    const { folder } = await opened('full', { edit: 'slow', delay: 3000 })
    for (let i = 0; i <= MOST_WAITING + 1; i++) store().apply([set(`n${i}`)])
    expect(store().waiting).toBe(MOST_WAITING)
    expect(store().lost).toEqual(['This was not done, because 100 actions are waiting already.'])
    await expect.poll(() => sent(folder).length, { timeout: 10_000 }).toBe(1)
    main().close() // what waits belongs to this project
    await idle()
    expect(sent(folder)).toHaveLength(1)
    expect(store().lost.at(-1)).toBe('The project was closed. 100 further actions were not done.')
    await expect.poll(() => store().lost.at(-1), { timeout: 10_000 }).toContain('cannot be undone here')
  })

  it('asks about the uses, and about a lock', async () => {
    const { folder } = await opened('questions', { edit: 'has-uses' })
    const remove: Operation[] = [{ remove: { things: [{ kind: 'part', path: 'gps' }] } }]
    store().apply(remove)
    await idle()
    expect(store().question).toMatchObject({ kind: 'has-uses', ops: remove, refusal: { uses: [{ goes: true }] } })
    g.project('questions', { edit: 'busy' })
    store().apply([set('x')])
    await idle()
    expect(store().question).toMatchObject({ kind: 'busy' })
    store().breakLock()
    await idle()
    expect(store()).toMatchObject({ question: null, message: 'The lock is removed' })
    expect(calls(folder).at(-1)?.argv).toContain('--break-lock')
  })

  it('"Check again" says that the history is gone when the files were changed, and says nothing when they were not', async () => {
    const { folder } = await opened('again')
    store().apply([set('a')])
    await idle()
    await main().checkAgain()
    await idle()
    await expect.poll(() => store().undoTitle).toBe('Do set')
    expect(store().lost).toEqual([])
    appendFileSync(join(folder, 'project.yaml'), '# from outside\n')
    await main().checkAgain()
    await expect.poll(() => store().undoTitle).toBeNull()
    expect(store().lost).toEqual(['The file was changed outside. Earlier steps can no longer be undone here.'])
  })

  it('more undos than there are steps do nothing, and what was pressed after them is done', async () => {
    const { folder } = await opened('too-often')
    store().apply([set('a')])
    for (let i = 0; i < 5; i++) store().undo()
    for (let i = 0; i < 3; i++) store().redo()
    store().apply([set('b')])
    await idle()
    expect(store()).toMatchObject({ message: null, lost: [], undoTitle: 'Do set', redoTitle: null })
    expect(readFileSync(join(folder, 'project.yaml'), 'utf8').match(/^# edit /gm)).toHaveLength(2)
  })

  it('a question is gone when the project was read again and is not the same, and stays when it is', async () => {
    const { folder } = await opened('asked', { edit: 'has-uses' })
    const remove: Operation[] = [{ remove: { things: [{ kind: 'part', path: 'gps' }] } }]
    const ask = async () => {
      store().apply(remove)
      await idle()
      expect(store().question).not.toBeNull()
    }
    const outside = () => { appendFileSync(join(folder, 'project.yaml'), '# from outside\n') }
    const AGAIN = 'The project changed while this question was open. Ask again.'
    await ask()
    await main().checkAgain()
    await idle()
    expect(store().question).not.toBeNull() // nothing changed
    outside()
    await main().checkAgain()
    await expect.poll(() => store().question).toBeNull()
    expect(store().lost).toContain(AGAIN)
    store().dismissLost()
    await ask()
    outside()
    store().focus()
    await idle()
    expect(store().question).toBeNull()
    expect(store().lost).toContain(AGAIN)
  })

  it('the focus while an edit runs does not take our own change for one from outside', async () => {
    const { folder } = await opened('focus', { edit: 'slow', delay: 300 })
    store().apply([set('a')])
    store().apply([set('b')])
    store().focus()
    await idle()
    expect(seen.filter((s) => /edit>|<edit$|outside>/.test(s))).toEqual(['edit>', '<edit', 'edit>', '<edit', 'edit-outside>'])
    expect(store().undoTitle).toBe('Do set')
    expect(sent(folder)).toHaveLength(2)
  })

  it('a change from outside is noticed when the queue has run empty', async () => {
    const { folder } = await opened('focus-outside', { edit: 'slow', delay: 300 })
    store().apply([set('a')])
    store().focus()
    await expect.poll(() => sent(folder).length).toBe(1)
    await expect.poll(() => readFileSync(join(folder, 'project.yaml'), 'utf8')).toContain('# edit')
    await idle()
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    store().focus()
    await idle()
    expect(store()).toMatchObject({ undoTitle: null, redoTitle: null, lost: ['The file was changed outside. Earlier steps can no longer be undone here.'] })
    expect(store().values?.things[0]?.values[0]?.text).toBe('0')
  })

  it('an answer to a drag that is over is thrown away', async () => {
    await opened('drag')
    let release: () => void = () => undefined
    hold.set('fits', new Promise((done) => (release = done)))
    const first = store().dragStart('old.uart')
    const second = store().dragStart('new.uart')
    await second
    release()
    await first
    expect(store().drag).toMatchObject({ port: 'new.uart', answer: { from: { path: 'new.uart' } } })
    hold.set('fits', new Promise((done) => (release = done)))
    const third = store().dragStart('third.uart')
    store().dragEnd()
    release()
    await third
    expect(store().drag).toBeNull()
  })

  it('throws away what belongs to another project', async () => {
    const { folder } = await opened('first', { edit: 'slow', delay: 500 })
    store().apply([set('a')])
    store().apply([set('b')])
    await main().open(g.project('second'))
    expect(store().lost[0]).toBe('Another project was opened. 1 further action was not done.')
    await idle()
    expect(sent(folder)).toHaveLength(1)
    expect(store()).toMatchObject({ undoTitle: null, editable: true })
    expect(main().view).toEqual(fixture('team').view)
  })
})
