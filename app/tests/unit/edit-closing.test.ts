// Closing the window never drops a change without a word. The rule, with the real store and shell, and no window.
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest'
import type { EditBridge, Operation, PageCount } from '../../src/shared/editing'
import { Closing, type ClosingTools } from '../../src/shell/closing-rule'
import { useEditStore } from '../../src/window/edit-store'
import { useStore } from '../../src/window/store'
import { bridgeTo, ground, shell } from './edit-setup'

const g = ground('edit-closing')
afterAll(g.remove)
const set = (typed: string): Operation => ({ set: { on: { kind: 'project', path: '' }, key: ['name'], typed } })
const NOTHING: PageCount = { unfinished: 0, notMade: 0 }

/** A shell and a page that only count, and the closing of a window between them. */
function counting(page: () => Promise<PageCount>, times = { page: 200, hold: 60_000 }) {
  let look: () => void = () => undefined
  const now = { saving: 0, over: false }
  const answers: ((yes: boolean) => void)[] = []
  const tools = {
    edits: {
      saving: () => now.saving,
      overTime: () => now.over,
      watch: (listener) => {
        look = listener
        return () => {
          look = () => undefined
        }
      },
    },
    page: vi.fn(page),
    show: vi.fn(),
    ask: vi.fn((_saving: number, signal: AbortSignal) => {
      signal.addEventListener('abort', () => answers.at(-1)?.(false))
      return new Promise<boolean>((done) => answers.push(done))
    }),
    close: vi.fn(),
    times,
  } satisfies ClosingTools
  return {
    tools,
    closing: new Closing(tools),
    shellHas: (saving: number, over = false) => {
      Object.assign(now, { saving, over })
      look()
    },
    answer: (yes: boolean) => answers.at(-1)?.(yes),
  }
}

describe('the rule', () => {
  it('nothing waits: it closes, also when the page never spoke, because it is not loaded yet', async () => {
    for (const page of [() => Promise.resolve(NOTHING), () => new Promise<PageCount>(() => undefined)]) {
      const { closing, tools } = counting(page)
      closing.requested()
      expect(tools.close).not.toHaveBeenCalled()
      await expect.poll(() => tools.close.mock.calls.length).toBe(1)
      expect(closing.mayClose()).toBe(true)
      expect(tools.ask).not.toHaveBeenCalled()
    }
  })

  it('waits for the page and for the shell, says how many, and closes by itself', async () => {
    let page = { unfinished: 3, notMade: 0 }
    const { closing, tools, shellHas } = counting(() => Promise.resolve(page))
    closing.requested()
    await expect.poll(() => tools.show.mock.calls).toEqual([[3]])
    page = NOTHING
    shellHas(1)
    await expect.poll(() => tools.show.mock.calls).toEqual([[3], [1]])
    expect(tools.close).not.toHaveBeenCalled()
    shellHas(0)
    await expect.poll(() => tools.close.mock.calls.length).toBe(1)
    expect(tools.ask).not.toHaveBeenCalled()
  })

  it('a page that stands still is waited for: its last count holds, and it closes only when the page says 0', async () => {
    let free: (count: PageCount) => void = () => undefined
    const { closing, tools } = counting(() => new Promise((done) => (free = done)), { page: 50, hold: 60_000 })
    closing.tell({ unfinished: 1, notMade: 0 })
    closing.requested()
    await expect.poll(() => tools.show.mock.calls).toEqual([[1]])
    await new Promise((done) => setTimeout(done, 200))
    expect(tools.close).not.toHaveBeenCalled()
    free(NOTHING)
    await expect.poll(() => tools.close.mock.calls.length).toBe(1)
    expect(tools.ask).not.toHaveBeenCalled()
  })

  it('a page that stood at 0 and does not answer: a value may stand in an input, so the question comes', async () => {
    const { closing, tools, answer } = counting(() => new Promise<PageCount>(() => undefined), { page: 50, hold: 200 })
    closing.tell(NOTHING)
    closing.requested()
    await expect.poll(() => tools.ask.mock.calls.length).toBe(1)
    expect(tools.ask.mock.calls[0]?.[0]).toBe(0)
    expect(tools.close).not.toHaveBeenCalled()
    answer(true)
    await expect.poll(() => tools.close.mock.calls.length).toBe(1)
  })

  it('asks after a while; "Wait" goes on waiting, and a second wish to close asks at once', async () => {
    const { closing, tools, shellHas, answer } = counting(() => Promise.resolve(NOTHING), { page: 200, hold: 100 })
    shellHas(2)
    closing.requested()
    await expect.poll(() => tools.ask.mock.calls.length).toBe(1)
    expect(tools.ask.mock.calls[0]?.[0]).toBe(2)
    answer(false)
    await new Promise((done) => setTimeout(done, 300))
    expect(tools.close).not.toHaveBeenCalled()
    expect(tools.ask).toHaveBeenCalledTimes(1)
    closing.requested()
    expect(tools.ask).toHaveBeenCalledTimes(2)
    answer(true)
    await expect.poll(() => tools.close.mock.calls.length).toBe(1)
  })

  it('asks at once when a program is over its time limit, and takes the question away when all is saved', async () => {
    const { closing, tools, shellHas } = counting(() => Promise.resolve(NOTHING))
    shellHas(1, true)
    closing.requested()
    await expect.poll(() => tools.ask.mock.calls.length).toBe(1)
    shellHas(0)
    await expect.poll(() => tools.close.mock.calls.length).toBe(1)
    expect(tools.ask.mock.calls[0]?.[1].aborted).toBe(true)
  })

  it('stays open when a change was not made meanwhile, and can be closed after that', async () => {
    let page = { unfinished: 2, notMade: 5 } // the 5 are from before: the person has seen them
    const { closing, tools, shellHas } = counting(() => Promise.resolve(page))
    closing.requested()
    await expect.poll(() => tools.show.mock.calls).toEqual([[2]])
    page = { unfinished: 0, notMade: 6 }
    shellHas(0)
    await expect.poll(() => tools.page.mock.lastCall).toEqual([null])
    expect(tools.close).not.toHaveBeenCalled()
    expect(tools.show.mock.lastCall).toEqual([null])
    closing.requested()
    await expect.poll(() => tools.close.mock.calls.length).toBe(1)
  })
})

describe('with the store and the shell', () => {
  let listener: ((saving: number | null) => PageCount) | undefined
  afterEach(() => {
    vi.resetModules()
  })

  /** The store is loaded again here, because it starts to listen when it is loaded. */
  async function opened(name: string, how: Record<string, unknown>) {
    const s = bridgeTo(shell())
    const { edit } = (globalThis as unknown as { window: { mechmesh: { edit: EditBridge } } }).window.mechmesh
    let look: (count: PageCount) => void = () => undefined
    edit.report = (count) => {
      look(count)
      return Promise.resolve({ ok: undefined })
    }
    edit.onClosing = (l) => {
      listener = l
      return () => undefined
    }
    vi.resetModules()
    const { useEditStore: store } = (await import('../../src/window/edit-store')) as { useEditStore: typeof useEditStore }
    const { useStore: main } = (await import('../../src/window/store')) as { useStore: typeof useStore }
    const folder = g.project(name, how)
    await main.getState().open(folder)
    await expect.poll(() => store.getState().library).not.toBeNull()
    const close = vi.fn()
    const closing = new Closing({
      edits: s.edits.all,
      page: (saving) => Promise.resolve(listener?.(saving) ?? NOTHING),
      show: () => undefined,
      ask: () => Promise.resolve(false),
      close,
    })
    look = (count) => {
      closing.tell(count)
    }
    return { store, folder, closing, close }
  }
  const edits = (folder: string) => (readFileSync(join(folder, 'project.yaml'), 'utf8').match(/^# edit /gm) ?? []).length

  it('three values typed and the window closed: all three are in the file when it closes', async () => {
    const { store, folder, closing, close } = await opened('three', { edit: 'slow', delay: 300 })
    for (const name of ['one', 'two', 'three']) store.getState().apply([set(name)])
    let atClose = 0
    close.mockImplementation(() => (atClose = edits(folder)))
    closing.requested()
    await expect.poll(() => store.getState().closing).toBe(3)
    await expect.poll(() => close.mock.calls.length).toBe(1)
    expect(atClose).toBe(3)
  })

  it('the second is refused: the window stays open, and the person can read why', async () => {
    const { store, closing, close } = await opened('stays', { refuseAt: 2 })
    for (const name of ['one', 'two', 'three']) store.getState().apply([set(name)])
    closing.requested()
    await expect.poll(() => store.getState().lost).toEqual(['1 further action was not done, because of this: the stand-in refuses this', 'The window stayed open, because something that you asked for was not done.'])
    expect(store.getState()).toMatchObject({ closing: null, message: 'the stand-in refuses this' })
    expect(close).not.toHaveBeenCalled()
    closing.requested()
    await expect.poll(() => close.mock.calls.length).toBe(1)
  })
})
