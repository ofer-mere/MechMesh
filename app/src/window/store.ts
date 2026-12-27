import { create } from 'zustand'
import { assembliesAround, type Opened } from '../map/drawing'
import { isOnMap, onTheMap, PROJECT, type Thing } from '../map/things'
import type { PlacedResult, Result } from '../shared/edit.gen'
import type { Findings } from '../shared/findings.gen'
import type { StartPage } from '../shared/source'
import type { SystemView } from '../shared/system-view.gen'
import { source } from './source'

interface State {
  first: StartPage | null
  /** The folder of the open project. */
  folder: string | null
  /** The folder that is being opened now, also when it is the open one again. */
  opening: string | null
  /** Something is being read: one project at a time, so that a view never meets the findings of another project. */
  busy: boolean
  /** When the open project was last read. */
  checkedAt: Date | null
  view: SystemView | null
  findings: Findings | null
  problem: string | null
  opened: Opened
  /** What the card on the right describes. */
  chosen: Thing | null
  /** The finding that led there, as its number in the list. */
  finding: number | null
  /** The name under which the chosen thing comes back after a rename. */
  follow: Thing | null
  /** Counts up each time the map must bring the chosen thing into view. */
  reveal: number
  start: () => Promise<void>
  open: (folder: string) => Promise<void>
  checkAgain: () => Promise<void>
  /** What an edit left: view and findings together, or only where the boxes are. */
  take: (result: Result | PlacedResult) => void
  chooseFolder: () => Promise<void>
  drop: (file: File) => Promise<void>
  dismiss: () => void
  close: () => void
  choose: (thing: Thing | null) => void
  show: (finding: number) => void
  toggleAssembly: (path: string) => void
  togglePorts: (path: string) => void
}

const NOTHING_OPEN: Opened = { assemblies: new Set(), ports: new Set() }
const sentence = (e: unknown) => (e instanceof Error ? e.message : String(e))
const toggled = (set: ReadonlySet<string>, x: string) => {
  const out = new Set(set)
  if (!out.delete(x)) out.add(x)
  return out
}

export const useStore = create<State>()((set, get) => {
  async function readStartPage() {
    set({ first: await source.startPage() })
  }

  /** Runs one thing at a time and shows what went wrong. What is on the screen stays until there is something new. */
  async function once(work: () => Promise<void>) {
    if (get().busy) return
    set({ busy: true, problem: null })
    try {
      await work()
    } catch (e) {
      set({ problem: sentence(e) })
    } finally {
      set({ busy: false, opening: null })
    }
  }

  async function read(folder: string) {
    set({ opening: folder })
    const view = await source.open(folder)
    const findings = onTheMap(view, await source.check())
    const again = get().folder === folder
    const { chosen, opened } = get()
    // The same project again: what was chosen stays chosen, if it is still there.
    const kept = again && chosen && isOnMap(view, chosen) ? chosen : null
    set({
      folder,
      view,
      findings,
      checkedAt: new Date(),
      opened: again ? opened : NOTHING_OPEN,
      chosen: view.readable ? kept : PROJECT,
      finding: null,
    })
    await readStartPage() // the list of remembered folders has changed
  }

  return {
    first: null,
    folder: null,
    opening: null,
    busy: false,
    checkedAt: null,
    view: null,
    findings: null,
    problem: null,
    opened: NOTHING_OPEN,
    chosen: null,
    finding: null,
    follow: null,
    reveal: 0,

    async start() {
      await once(async () => {
        await readStartPage()
        const folder = await source.startFolder()
        if (folder !== null) await read(folder)
      })
    },

    async open(folder) {
      await once(() => read(folder))
    },

    async checkAgain() {
      const { folder } = get()
      if (folder === null) await once(readStartPage)
      else
        await once(async () => {
          try {
            await read(folder)
          } catch (e) {
            throw new Error(`${sentence(e)} What you see is from the last check.`)
          }
        })
    },

    take(result) {
      const { view: before, chosen, follow } = get()
      if (!('view' in result)) {
        if (before) set({ view: { ...before, layout: result.layout } })
        return
      }
      const { view } = result
      set({
        view,
        findings: onTheMap(view, result.findings),
        checkedAt: new Date(),
        chosen: !view.readable ? PROJECT : chosen && isOnMap(view, chosen) ? chosen : chosen && follow && isOnMap(view, follow) ? follow : null,
        follow: null,
        finding: null,
      })
    },

    async chooseFolder() {
      if (get().busy) return
      let folder: string | null
      try {
        folder = await source.chooseFolder() // while the dialog is open, nothing is being checked yet
      } catch (e) {
        set({ problem: sentence(e) })
        return
      }
      if (folder !== null) await get().open(folder)
    },

    async drop(file) {
      await once(async () => {
        await read(await source.droppedFolder(file))
      })
    },

    dismiss() {
      set({ problem: null })
    },

    close() {
      set({ view: null, findings: null, folder: null, chosen: null, finding: null, problem: null })
    },

    choose(thing) {
      set({ chosen: thing, finding: null })
    },

    show(number) {
      const { findings, opened, reveal } = get()
      const on = findings?.findings[number]?.on
      if (!on) return
      const around = on.kind === 'project' ? [] : assembliesAround(on.path)
      set({
        chosen: on,
        finding: number,
        reveal: reveal + 1,
        opened: around.every((a) => opened.assemblies.has(a)) ? opened : { ...opened, assemblies: new Set([...opened.assemblies, ...around]) },
      })
    },

    toggleAssembly(path) {
      const { opened, chosen } = get()
      const assemblies = toggled(opened.assemblies, path)
      // What was chosen inside is gone from the map now, so the assembly itself is chosen.
      const gone = !assemblies.has(path) && chosen?.path.startsWith(`${path}/`)
      set({ opened: { ...opened, assemblies }, ...(gone ? { chosen: { kind: 'part', path }, finding: null } : {}) })
    },

    togglePorts(path) {
      const { opened } = get()
      set({ opened: { ...opened, ports: toggled(opened.ports, path) } })
    },
  }
})

export const partOfPort = (path: string) => path.slice(0, path.lastIndexOf('.'))
