import { create } from 'zustand'
import { assembliesAround, type Opened } from '../map/drawing'
import { onTheMap, PROJECT, type Thing } from '../map/things'
import type { Findings } from '../shared/findings.gen'
import type { Example } from '../shared/source'
import type { SystemView } from '../shared/system-view.gen'
import { source } from './source'

let opening = false // one project at a time, so that a view never meets the findings of another project

interface State {
  examples: Example[] | null
  view: SystemView | null
  findings: Findings | null
  problem: string | null
  opened: Opened
  /** What the card on the right describes. */
  chosen: Thing | null
  /** The finding that led there, as its number in the list. */
  finding: number | null
  /** Counts up each time the map must bring the chosen thing into view. */
  reveal: number
  start: () => Promise<void>
  open: (folder: string) => Promise<void>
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

export const useStore = create<State>()((set, get) => ({
  examples: null,
  view: null,
  findings: null,
  problem: null,
  opened: NOTHING_OPEN,
  chosen: null,
  finding: null,
  reveal: 0,

  async start() {
    try {
      const folder = await source.startFolder()
      if (folder !== null) await get().open(folder)
      set({ examples: await source.examples() })
    } catch (e) {
      set({ problem: sentence(e), examples: [] })
    }
  },

  async open(folder) {
    if (opening) return
    opening = true
    try {
      const view = await source.open(folder)
      const findings = onTheMap(view, await source.check())
      set({ view, findings, problem: null, opened: NOTHING_OPEN, chosen: view.readable ? null : PROJECT, finding: null })
    } catch (e) {
      set({ problem: sentence(e), view: null, findings: null })
    } finally {
      opening = false
    }
  },

  close() {
    set({ view: null, findings: null, chosen: null, finding: null, problem: null })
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
}))

export const partOfPort = (path: string) => path.slice(0, path.lastIndexOf('.'))
