// Calls that come at the same time: undo and redo take the step that is on top when they have their turn.
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, describe, expect, it } from 'vitest'
import { ground, shell, STAND_IN } from './edit-setup'

const g = ground('edit-at-once')
afterAll(g.remove)
const REAL = process.env['MECHMESH_REAL_BIN'] ?? ''
const read = (folder: string, name: string) => (existsSync(join(folder, name)) ? readFileSync(join(folder, name), 'utf8') : null)
const files = (folder: string) => [read(folder, 'project.yaml'), read(folder, 'project.layout.yaml')]
const add = (type: string, name: string) => ({ ops: [{ 'add-part': { type, name } }] })
const GPS = add('lib/gps-receiver', 'gps')
const COMPUTER = add('lib/linux-computer', 'computer')
const PLACE = { ops: [{ place: { places: [{ on: { kind: 'part', path: 'gps' }, at: [10, 20] }] } }] }

describe.each([
  ['the stand-in', STAND_IN],
  ['the real program', REAL],
])('at the same time, with %s', (name, bin) => {
  let count = 0
  async function fresh() {
    const folder = join(g.root, `${name.replaceAll(' ', '-')}-${count++}`, 'team')
    const s = shell({ bin })
    await s.edits.create(folder)
    await s.open(folder)
    const first = files(folder)
    expect(await s.edits.apply(GPS)).toMatchObject({ kind: 'done' })
    return { ...s, folder, first, withGps: files(folder), title: s.edits.state().undo }
  }
  const byHand = (folder: string) => {
    writeFileSync(join(folder, 'project.layout.yaml'), `${read(folder, 'project.layout.yaml') ?? ''}# by hand\n`)
  }

  it.skipIf(!existsSync(bin))('a place and an undo: the place is undone, the title is the one of the step before', async () => {
    const { edits, folder, withGps, first, title } = await fresh()
    const [placed, undone] = await Promise.all([edits.apply(PLACE), edits.undo()])
    expect([placed.kind, undone.kind]).toEqual(['done', 'done'])
    expect(files(folder)).toEqual(withGps)
    expect(edits.state()).toMatchObject({ undo: title, redo: placed.undo })
    expect(await edits.undo()).toMatchObject({ kind: 'done', undo: null })
    expect(files(folder)).toEqual(first)
  })

  it.skipIf(!existsSync(bin))('a change from outside, the look for it and an undo: nothing is undone', async () => {
    const { edits, folder } = await fresh()
    await edits.apply(PLACE)
    await edits.apply(COMPUTER)
    byHand(folder)
    const before = files(folder)
    const [seen, undone] = await Promise.allSettled([edits.outside(), edits.undo()])
    expect(seen).toMatchObject({ value: { message: expect.stringContaining('changed outside') as string } })
    expect(undone).toMatchObject({ reason: { message: 'There is nothing to undo.' } })
    expect(files(folder)).toEqual(before)
  })

  it.skipIf(!existsSync(bin))('a change from outside, F5 and an undo: nothing is undone', async () => {
    const { edits, folder, open } = await fresh()
    await edits.apply(PLACE)
    await edits.apply(COMPUTER)
    byHand(folder)
    const before = files(folder)
    const [, undone] = await Promise.allSettled([open(folder), edits.undo()])
    expect(undone).toMatchObject({ reason: { message: 'There is nothing to undo.' } })
    expect(files(folder)).toEqual(before)
  })

  it.skipIf(!existsSync(bin))('two undos: both steps are undone, and both can come back', async () => {
    const { edits, folder, first } = await fresh()
    await edits.apply(COMPUTER)
    const last = files(folder)
    expect((await Promise.all([edits.undo(), edits.undo()])).map((o) => o.kind)).toEqual(['done', 'done'])
    expect(files(folder)).toEqual(first)
    expect((await Promise.all([edits.redo(), edits.redo()])).map((o) => o.kind)).toEqual(['done', 'done'])
    expect(files(folder)).toEqual(last)
  })

  it.skipIf(!existsSync(bin))('an edit and an undo: the edit is undone, and the step before it can still be undone', async () => {
    const { edits, folder, withGps, title } = await fresh()
    expect((await Promise.all([edits.apply(COMPUTER), edits.undo()])).map((o) => o.kind)).toEqual(['done', 'done'])
    expect(files(folder)).toEqual(withGps)
    expect(edits.state().undo).toBe(title)
  })
})
