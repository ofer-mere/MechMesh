// In a real window: what is done on one project never lands in another one that is being opened.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test } from '@playwright/test'
import { APP, start } from './open'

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
