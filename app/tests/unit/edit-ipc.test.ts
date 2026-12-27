import { appendFileSync, existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { afterAll, describe, expect, it, vi } from 'vitest'
import { History } from '../../src/shell/history'
import { lookOnly } from '../../src/shell/run-folders'
import { APP, calls, ground, shell } from './edit-setup'

const g = ground('edit-ipc-test')
afterAll(g.remove)

const op = { set: { on: { kind: 'part', path: 'gps' }, key: ['baud'], typed: '9600' } }
const yaml = (folder: string) => readFileSync(join(folder, 'project.yaml'), 'utf8')
const requests = (folder: string) => calls(folder).filter((c) => c.argv.includes('--request'))
const opened = async (name: string, how: Record<string, unknown> = {}, options: Parameters<typeof shell>[0] = {}) => {
  const folder = g.project(name, how)
  const s = shell(options)
  await s.open(folder)
  return { ...s, folder }
}

describe('editing in the shell', () => {
  it('does, undoes and redoes, and gives the file back byte for byte', async () => {
    const { edits, folder, program } = await opened('undo', { then: 'ground-robot' })
    const before = yaml(folder)
    const done = await edits.apply({ ops: [op] })
    expect(done).toMatchObject({ kind: 'done', forgotten: null, undo: 'Do set', redo: null, done: { title: 'Do set' } })
    expect(done).not.toHaveProperty('done.patch') // a patch is a right to write bytes: the page never gets it
    const after = yaml(folder)
    expect(after).not.toBe(before)
    expect(edits.state()).toMatchObject({ editable: true, undo: 'Do set', values: { things: [{ values: [{ text: '1' }] }] } })
    expect((await program.check()).findings.length).toBeGreaterThan(0)

    expect(await edits.undo()).toMatchObject({ kind: 'done', undo: null, redo: 'Do set' })
    expect(yaml(folder)).toBe(before)
    expect(await edits.redo()).toMatchObject({ kind: 'done', undo: 'Do set', redo: null })
    expect(yaml(folder)).toBe(after)
    await expect(edits.redo()).rejects.toThrow('There is nothing to redo.')
  })

  it('a new edit empties what was undone', async () => {
    const { edits } = await opened('new-edit')
    await edits.apply({ ops: [op] })
    await edits.undo()
    expect(await edits.apply({ ops: [op] })).toMatchObject({ redo: null })
  })

  it('adds the folder and made_for itself, and passes operations on as they are', async () => {
    const { edits, folder } = await opened('request')
    const unknown = { 'a-new-operation': { of: 1 } }
    await edits.apply({ ops: [unknown] })
    const [call] = requests(folder)
    expect(call?.argv).toEqual(['edit', '--core', resolve(APP, '../library'), folder, '--request', '-'])
    const sent = JSON.parse(call?.stdin ?? '') as Record<string, unknown>
    expect(sent).toMatchObject({ form: 'edit-1', ops: [unknown] })
    expect(Object.keys(sent['made_for'] as object)).toEqual(['project.yaml', 'project.layout.yaml'])
  })

  it.each([
    [{ ops: [op], take_back: {} }],
    [{ ops: [op], made_for: {} }],
    [{ ops: [op], folder: '/' }],
    [{ take_back: {} }],
    [{ ops: [] }],
    [null],
  ])('refuses the request %j of the page', async (request) => {
    const { channels, folder } = await opened('not-allowed')
    await expect(channels.get('edit')?.(request) as Promise<unknown>).rejects.toThrow('This request is not allowed')
    expect(calls(folder).filter((c) => c.argv[0] === 'edit')).toEqual([])
  })

  it('gets a typed value through byte for byte, and keeps it out of the words of the command', async () => {
    const typed = `"quotes" 'and' \nline\r\nbreaks $(whoami) %PATH% & | > ü € ${'x'.repeat(100_000)}`
    const { edits, folder } = await opened('typed')
    await edits.apply({ ops: [{ set: { on: { kind: 'project', path: '' }, key: ['name'], typed } }] })
    const [call] = requests(folder)
    expect((JSON.parse(call?.stdin ?? '') as { ops: [{ set: { typed: string } }] }).ops[0].set.typed).toBe(typed)
    expect(call?.argv.join(' ')).not.toMatch(/whoami|quotes|xxx/)
  })

  it('a prepared example and a program without files can only be looked at', async () => {
    const s = shell()
    await s.edits.all.openExample(join(APP, 'fixtures/team'))
    expect(s.edits.state()).toMatchObject({ editable: false, why: 'This is a prepared example. It can only be looked at.' })
    await expect(s.edits.apply({ ops: [op] })).rejects.toThrow('only be looked at')
    const library = await s.edits.library()
    expect(library.parts.length).toBeGreaterThan(0)
    const old = await opened('old-program', { mode: 'old' })
    expect(old.edits.state()).toMatchObject({ editable: false })
    await expect(old.edits.apply({ ops: [op] })).rejects.toThrow('cannot change projects')
  })

  it('shows a refusal, and keeps the history', async () => {
    const { edits, folder } = await opened('refused', { refuseAt: 2 })
    await edits.apply({ ops: [op] })
    const before = yaml(folder)
    expect(await edits.apply({ ops: [op] })).toMatchObject({ kind: 'refused', refusal: { code: 'cannot-set' }, reread: null, undo: 'Do set' })
    expect(yaml(folder)).toBe(before)
  })

  it('gives the uses of a thing that is in use', async () => {
    const { edits } = await opened('uses', { edit: 'has-uses' })
    expect(await edits.apply({ ops: [{ remove: { things: [] } }] })).toMatchObject({ kind: 'refused', refusal: { code: 'has-uses', uses: [{ goes: true }] } })
  })

  it('says once that the oldest step was dropped, at the moment at which it goes', async () => {
    const { edits } = await opened('limit', {}, { history: new History({ steps: 2, bytes: 1e6 }) })
    const said = []
    for (let i = 0; i < 4; i++) said.push(((await edits.apply({ ops: [op] })) as { forgotten: unknown }).forgotten)
    expect(said).toEqual([null, null, 'Undo keeps the last 2 changes. Older ones can no longer be undone.', null])
  })

  it('says it when a step is too large to keep', async () => {
    const { edits } = await opened('large-step', {}, { history: new History({ steps: 200, bytes: 100 }) })
    expect(await edits.apply({ ops: [op] })).toMatchObject({ undo: null, forgotten: 'This step is too large to keep, so it cannot be undone. Earlier steps can no longer be undone here.' })
  })

  it('has one place that clears the history, so that nothing clears it without a word', () => {
    const files = readdirSync(join(APP, 'src/shell')).filter((f) => f.endsWith('.ts'))
    const places = files.flatMap((f) => readFileSync(join(APP, 'src/shell', f), 'utf8').split('\n').filter((l) => /history\??\.clear\(|this\.clear\(|this\.done = \[\]|this\.done\.length = 0/.test(l)).map((l) => `${f}: ${l.trim()}`))
    expect(places).toEqual(['edit-ipc.ts: this.history.clear()', 'history.ts: this.done = []'])
  })

  it('the answer to a question is done only to the project that the question was about', async () => {
    const { edits, folder, open } = await opened('answer', { edit: 'has-uses' })
    const ask = async () => ((await edits.apply({ ops: [{ remove: { things: [] } }] })) as { question: number }).question
    const answers = await ask()
    const yes = { ops: [{ remove: { things: [], with_uses: true } }] }
    await expect(edits.apply({ ...yes, answers: answers + 1 })).rejects.toThrow('Ask again.')
    appendFileSync(join(folder, 'project.yaml'), '# from outside\n')
    await open(folder)
    expect(edits.state().question).toBeNull()
    const before = yaml(folder)
    await expect(edits.apply({ ...yes, answers })).rejects.toThrow('The project changed while this question was open. Ask again.')
    expect(yaml(folder)).toBe(before)
    const next = await ask()
    await open(folder) // the same files
    expect(edits.state().question).toBe(next)
    expect(await edits.apply({ ...yes, answers: next })).toMatchObject({ kind: 'done' })
  })

  it('reads the project again and forgets the history after changed-since', async () => {
    const { edits, folder } = await opened('since')
    await edits.apply({ ops: [op] })
    g.project('since', { edit: 'changed-since' })
    expect(await edits.apply({ ops: [op] })).toMatchObject({ kind: 'refused', refusal: { code: 'changed-since' }, reread: { view: { form: 'system-view-1' } }, undo: null })
    expect(calls(folder).at(-1)?.argv[0]).toBe('view')
  })

  it('removes a lock only after busy', async () => {
    const { edits, folder } = await opened('busy', { edit: 'busy' })
    await expect(edits.breakLock()).rejects.toThrow('only be removed after')
    writeFileSync(join(folder, 'project.yaml.mechmesh-new'), '')
    expect(await edits.apply({ ops: [op] })).toMatchObject({ refusal: { code: 'busy', lock: 'project.yaml.mechmesh-new' } })
    expect(await edits.breakLock()).toBe('The lock is removed')
    expect(existsSync(join(folder, 'project.yaml.mechmesh-new'))).toBe(false)
    await expect(edits.breakLock()).rejects.toThrow('only be removed after')
  })

  it.each([
    ['garbage', 'not JSON text'],
    ['wrong-form', 'does not have the form'],
  ])('says that nothing was made when the answer to an edit is %s and the files are as before', async (mode, words) => {
    const { edits } = await opened(mode, { edit: mode })
    expect(await edits.apply({ ops: [op] })).toMatchObject({ kind: 'unknown', changed: false, message: expect.stringMatching(`^The change was not made. .*${words}`) as string })
  })

  it('never ends a running edit after the time limit, and starts no other one', async () => {
    const { edits, folder, program } = await opened('slow', { edit: 'slow', delay: 1500 }, { milliseconds: 100 })
    expect(await edits.apply({ ops: [op] })).toMatchObject({ kind: 'working', message: expect.stringContaining('did not answer within') as string })
    program.stop() // ends a view, never an edit
    await expect(edits.apply({ ops: [op] })).rejects.toThrow('still working on the last change')
    expect(await edits.outside()).toBeNull()
    expect(existsSync(join(folder, 'stand-in-ended'))).toBe(false)
    await edits.settled(folder)
    expect(existsSync(join(folder, 'stand-in-ended'))).toBe(true)
  })

  // Its answer is taken when it comes: see edit-fate.test.ts.
  it('a program that never answers stays, and blocks only its own project', async () => {
    const { edits, folder, open } = await opened('never', { edit: 'never' }, { milliseconds: 5000 })
    const over = await edits.apply({ ops: [op] })
    const [call] = requests(folder)
    expect(over).toMatchObject({ kind: 'working', message: expect.stringContaining(`end the process ${call?.pid ?? 0} in the list`) as string })
    expect(() => process.kill(call?.pid ?? 0, 0)).not.toThrow()
    await open(g.project('beside-never'))
    expect(await edits.apply({ ops: [op] })).toMatchObject({ kind: 'done' })
    process.kill(call?.pid ?? 0) // our own program
    await edits.settled(folder)
  })

  it('reads and changes a project one after another', async () => {
    const { edits, folder } = await opened('turns', { edit: 'slow', delay: 1000 })
    const ended = () => existsSync(join(folder, 'stand-in-ended'))
    let release: () => void = () => undefined
    const reading = edits.reading(folder, () => new Promise<void>((done) => (release = done)))
    const change = edits.apply({ ops: [op] })
    await new Promise((done) => setTimeout(done, 1500))
    expect(ended()).toBe(false) // the edit waits for the reading
    release()
    await reading
    const after = edits.reading(folder, () => Promise.resolve(ended()))
    expect(await after).toBe(true) // and the next reading waits for the edit
    await change
  })

  it('refuses to read or unlock while a program is over its time, and does not wait for it', async () => {
    const { edits, folder } = await opened('late', { edit: 'slow', delay: 3000 }, { milliseconds: 200 })
    expect(await edits.apply({ ops: [op] })).toMatchObject({ kind: 'working' })
    await expect(edits.reading(folder, () => Promise.resolve(1))).rejects.toThrow('Try again when it has ended')
    await edits.settled(folder)
    expect(await edits.reading(folder, () => Promise.resolve(1))).toBe(1)
  })

  it('an answer for a project that is not open any more is stale', async () => {
    const { edits, open } = await opened('stale', { edit: 'slow', delay: 4000 })
    const answer = edits.apply({ ops: [op] })
    await open(g.project('other'))
    expect(await answer).toMatchObject({ kind: 'stale' })
    expect(edits.state()).toMatchObject({ undo: null })
  })

  it('notices a change from outside, and forgets the history', async () => {
    const { edits, folder } = await opened('outside')
    await edits.apply({ ops: [op] })
    expect(await edits.outside()).toBeNull() // our own change is none from outside
    writeFileSync(join(folder, 'project.yaml'), `${yaml(folder)}# by hand\n`)
    expect(await edits.outside()).toMatchObject({ message: expect.stringContaining('changed outside') as string, undo: null, redo: null })
    expect(await edits.outside()).toBeNull()
    writeFileSync(join(folder, 'project.layout.yaml'), 'format: 1\n') // a file that was not there
    expect(await edits.outside()).not.toBeNull()
  })

  it('forgets the history when another state of the project was read', async () => {
    const { edits, folder, open } = await opened('read-again')
    await edits.apply({ ops: [op] })
    await open(folder) // the same files: F5
    expect(edits.state().undo).toBe('Do set')
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    await open(folder)
    expect(edits.state().undo).toBeNull()
  })

  it('asks for the parts list and for the ends of a link', async () => {
    const { edits, folder } = await opened('asks')
    expect((await edits.library()).form).toBe('library-1')
    expect((await edits.fits('gps.uart', 'cable')).from).toEqual({ kind: 'port', path: 'gps.uart' })
    expect(calls(folder).at(-1)?.argv).toEqual(['fits', '--core', resolve(APP, '../library'), folder, 'gps.uart', '--without', 'cable'])
    await expect(edits.fits('--core')).rejects.toThrow('no name of a thing')
    await expect(edits.fits('gps.uart', '-x')).rejects.toThrow('no name of a thing')
    for (const [mode, words] of [['refused', 'the stand-in refuses this'], ['garbage', 'not JSON text'], ['wrong-form', 'does not have the form']] as const) {
      g.project('asks', { fits: mode, library: mode })
      await expect(edits.fits('gps.uart')).rejects.toThrow(words)
      await expect(edits.library()).rejects.toThrow(words)
    }
  })

  it('makes a new project in the folder that was chosen, and allows it', async () => {
    let chosen: string | null = null
    const s = shell({ choose: () => chosen })
    expect(await s.channels.get('new-project')?.()).toBeNull()
    chosen = join(g.root, 'made')
    expect(await s.channels.get('new-project')?.()).toEqual({ folder: chosen, notes: [] })
    expect(s.added).toEqual([chosen])
    expect(await s.channels.get('new-project')?.()).toMatchObject({ refused: expect.stringContaining('files in it') as string })
    expect(s.added).toEqual([chosen])
  })

  it('writes the content of a project or an answer nowhere', async () => {
    const MARK = 'zebra-mark-4711'
    const written: string[] = []
    const spies = [
      ...(['log', 'info', 'warn', 'error', 'debug', 'trace'] as const).map((name) => vi.spyOn(console, name).mockImplementation((...x) => void written.push(x.map(String).join(' ')))),
      ...[process.stdout, process.stderr].map((stream) =>
        vi.spyOn(stream, 'write').mockImplementation((x: unknown) => {
          written.push(String(x))
          return true
        }),
      ),
    ]
    try {
      for (const mode of ['ok', 'refused', 'has-uses', 'changed-since', 'busy', 'garbage', 'wrong-form', 'slow', 'wrote-garbage', 'wrote-crash', 'wrote-new-member', 'ok-exit1']) {
        const folder = g.project(`log-${mode}`, { edit: mode, mark: MARK, delay: 300 }, `# ${MARK}\nformat: 1\n`)
        const s = shell({ milliseconds: 100_000 })
        await s.open(folder)
        for (const act of [() => s.edits.apply({ ops: [{ set: { typed: MARK } }] }), () => s.edits.undo(), () => s.edits.outside(), () => s.edits.library()]) await act().catch(() => undefined)
      }
    } finally {
      for (const spy of spies) spy.mockRestore()
    }
    expect(written.filter((line) => line.includes(MARK))).toEqual([])
  })
})

// With the real program: MECHMESH_REAL_BIN, else .cache/bin/mechmesh.exe on Windows if it can edit.
const built = resolve(APP, '../.cache/bin/mechmesh.exe')
const named = process.env['MECHMESH_REAL_BIN'] ?? (process.platform === 'win32' ? built : undefined)
const REAL = named !== undefined && existsSync(named) && (await import('node:child_process')).spawnSync(named, ['edit', '--help']).status === 0 ? named : undefined

describe.skipIf(REAL === undefined)('editing with the real program', () => {
  it('add, undo, the same bytes; a change from outside is noticed', async () => {
    const folder = join(g.root, 'real')
    const s = shell({ bin: REAL, choose: () => folder })
    expect(await s.channels.get('new-project')?.()).toMatchObject({ folder })
    await s.open(folder)
    const before = yaml(folder)
    const added = await s.edits.apply({ ops: [{ 'add-part': { type: 'lib/gps-receiver', name: 'gps' } }] })
    expect(added).toMatchObject({ kind: 'done', undo: 'Add gps' })
    expect((await s.edits.library()).parts.length).toBeGreaterThan(5)
    expect((await s.edits.fits('gps.uart')).form).toBe('fits-1')
    expect(await s.edits.undo()).toMatchObject({ kind: 'done', redo: 'Add gps' })
    expect(yaml(folder)).toBe(before)
    expect(await s.edits.redo()).toMatchObject({ kind: 'done', undo: 'Add gps' })
    expect(await s.edits.apply({ ops: [{ place: { places: [{ on: { kind: 'part', path: 'gps' }, at: [10, 20] }] } }] })).toMatchObject({ done: { result: { layout: {} } } })
    expect(await s.edits.outside()).toBeNull()
    const outside = `${yaml(folder)}# by hand\n`
    writeFileSync(join(folder, 'project.yaml'), outside)
    expect(await s.edits.outside()).toMatchObject({ message: expect.stringContaining('changed outside') as string, undo: null, redo: null })
    expect(yaml(folder)).toBe(outside)
    expect(await s.edits.apply({ ops: [{ remove: { things: [{ kind: 'part', path: 'nothing' }] } }] })).toMatchObject({ kind: 'refused', refusal: { code: 'no-such-thing' } })
  })
})

describe('examples that come with MechMesh', () => {
  const where = { env: { MECHMESH_BIN: join(APP, 'tests/stand-in/mechmesh.mjs') }, beside: [] }
  const REPO = resolve(APP, '..')
  it.each([
    [join(REPO, 'examples/first-run'), true],
    [join(REPO, 'examples/broken/anything'), true],
    [join(APP, 'tests/stand-in/examples/first-run'), true],
    [join(REPO, 'examples/../examples/arm'), true],
    [join(APP, 'samples/remote-rover'), false],
    [join(REPO, 'examples-of-mine/first-run'), false],
    [g.root, false],
  ])('%s: look-only %s', (folder, only) => {
    expect(lookOnly(where, APP, folder) !== null).toBe(only)
    if (process.platform === 'win32') expect(lookOnly(where, APP, folder.toUpperCase()) !== null).toBe(only && !folder.includes('anything'))
  })

  it('a project that can only be looked at has its parts list, and takes no change', async () => {
    const folder = g.project('example')
    const s = shell()
    await s.edits.all.open(folder, 'Because it is an example.')
    expect(s.edits.state()).toMatchObject({ editable: false, why: 'Because it is an example.', values: null })
    await expect(s.edits.apply({ ops: [op] })).rejects.toThrow('Because it is an example.')
    await expect(s.edits.undo()).rejects.toThrow('Because it is an example.')
    expect((await s.edits.library()).form).toBe('library-1')
    writeFileSync(join(folder, 'project.yaml'), 'format: 1\n# by hand\n')
    expect(await s.edits.outside()).toMatchObject({ result: {}, undo: null })
    expect(s.edits.state().editable).toBe(false) // also after it was read again
  })
})
