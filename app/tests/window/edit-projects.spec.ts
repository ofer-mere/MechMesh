// In a real window: what is done on one project never lands in another one that is being opened.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test } from '@playwright/test'
import { APP, STAND_IN, start } from './open'

const requests = (folder: string) => {
  const file = resolve(folder, 'stand-in-calls.jsonl')
  if (!existsSync(file)) return []
  return readFileSync(file, 'utf8').split('\n').filter((l) => l.includes('"--request"'))
}

test('an edit every 2 ms while another project opens: none of them lands there', async () => {
  const root = resolve(APP, '../.cache/tmp/edit-projects')
  rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  const [a, b] = [resolve(root, 'project-a'), resolve(root, 'project-b')]
  for (const folder of [a, b]) {
    mkdirSync(folder, { recursive: true })
    writeFileSync(resolve(folder, 'project.yaml'), 'format: 1\n')
    writeFileSync(resolve(folder, 'stand-in.json'), JSON.stringify({ fixture: 'team' }))
  }
  const data = resolve(root, 'app-data')
  mkdirSync(data, { recursive: true })
  writeFileSync(resolve(data, 'recent-folders.json'), JSON.stringify([b]))
  const { app, page } = await start(a, { MECHMESH_USER_DATA: data })
  // Five openings, to and fro. Each edit carries the number and the name of the project that the page shows.
  const runs = await page.evaluate<{ sent: number; stale: number }[]>(`(async () => {
    const m = window.mechmesh
    const recent = (await m.startPage()).ok.recent.map((r) => r.folder)
    const folders = [recent.find((f) => f.endsWith('project-a')), recent.find((f) => f.endsWith('project-b'))]
    const out = []
    for (let run = 0; run < 5; run++) {
      const from = run % 2
      const number = (await m.edit.state()).ok.project
      let there = false
      const opening = m.open(folders[1 - from]).then(() => { there = true })
      const answers = []
      while (!there) {
        answers.push(m.edit.apply([{ set: { typed: 'meant for ' + from } }], number))
        await new Promise((d) => setTimeout(d, 2))
      }
      await opening
      const kinds = (await Promise.all(answers)).map((x) => (x.ok ? x.ok.kind : x.error))
      out.push({ sent: kinds.length, stale: kinds.filter((k) => k === 'stale').length })
    }
    return out
  })()`)
  console.log(JSON.stringify(runs), `done in a: ${requests(a).length}, in b: ${requests(b).length}`)
  expect(runs.every((r) => r.sent > 0)).toBe(true)
  expect(requests(b).filter((l) => l.includes('meant for 0'))).toEqual([])
  expect(requests(a).filter((l) => l.includes('meant for 1'))).toEqual([])
  expect(runs.some((r) => r.stale > 0)).toBe(true) // else the moment was never reached
  await app.close()
})

test('an example that comes with the app can be opened, and nothing can change it', async () => {
  // A program with its examples beside it, as in an installed app. It is a copy, so that a fault here changes no file of ours.
  const root = resolve(APP, '../.cache/tmp/edit-example')
  rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  const program = resolve(root, 'app/tests/stand-in/mechmesh.mjs')
  mkdirSync(resolve(program, '../examples'), { recursive: true })
  for (const name of ['app/fixtures', 'proto']) cpSync(resolve(APP, '..', name), resolve(root, name), { recursive: true })
  cpSync(STAND_IN, program)
  const example = resolve(program, '../examples/first-run')
  cpSync(resolve(APP, 'tests/stand-in/examples/first-run'), example, { recursive: true })
  writeFileSync(resolve(example, 'project.yaml.mechmesh-new'), 'a lock')
  writeFileSync(resolve(example, 'stand-in.json'), JSON.stringify({ fixture: 'team' }))
  const content = () => Object.fromEntries(readdirSync(example, { recursive: true, withFileTypes: true }).filter((e) => e.isFile() && !e.name.startsWith('stand-in-')).map((e) => [e.name, readFileSync(resolve(e.parentPath, e.name), 'utf8')]))
  const before = content()
  const { app, page } = await start(undefined, { MECHMESH_BIN: program, MECHMESH_USER_DATA: resolve(root, 'app-data') })
  const said = await page.evaluate<{ state: { editable: boolean; why: string; values: unknown }; answers: { error?: string }[]; library: { ok?: object } }>(`(async () => {
    const m = window.mechmesh
    const [example] = (await m.startPage()).ok.runnable
    const opened = await m.open(example.folder)
    if (opened.error) throw new Error(opened.error)
    const state = (await m.edit.state()).ok
    const on = { kind: 'part', path: 'gps' }
    const ops = [
      { 'add-part': { type: 'lib/gps-receiver', name: 'x' } }, { 'add-body': { name: 'x' } }, { connect: { ports: [on, on] } }, { replug: { link: on, from: on, to: on } },
      { disconnect: { link: on, port: on } }, { set: { on, key: ['baud'], typed: '1' } }, { unset: { on, key: ['baud'] } }, { rename: { on, name: 'x' } },
      { remove: { things: [on], with_uses: true } }, { place: { places: [{ on, at: [1, 2] }] } },
    ]
    const answers = []
    for (const op of ops) answers.push(await m.edit.apply([op], state.project))
    for (const what of ['undo', 'redo', 'breakLock']) answers.push(await m.edit[what](state.project))
    return { state, answers, library: await m.edit.library(state.project) }
  })()`)
  expect(said.state).toMatchObject({ editable: false, why: expect.stringContaining('It can be run but not changed.'), values: null })
  expect(said.answers).toHaveLength(13)
  for (const answer of said.answers) expect(answer.error).toContain('make a new project, or open a copy')
  expect(said.library.ok).toBeDefined()
  expect(content()).toEqual(before)
  await app.close()
})
