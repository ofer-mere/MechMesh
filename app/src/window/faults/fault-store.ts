import { create } from 'zustand'
import { isOnMap } from '../../map/things'
import type { Action, Actions, ThingActions } from '../../shared/control.gen'
import { source, useRun } from '../run/run-store'
import { moment } from '../run/words'
import { partOfPort, useStore } from '../store'

export type On = ThingActions['on']

interface FaultState {
  /** What can be done to each thing, as the engine of this run says it. null: not known. */
  offered: Actions | null
  /** Why nothing is offered. */
  trouble: string | null
  /** The thing whose actions are shown. It is the chosen one of the map, if the map has it. */
  picked: On | null
  /** What came of the last actions: the name of the action to its sentence. */
  said: Readonly<Record<string, { text: string; ok: boolean }>>
  /** The action that waits for its answer. */
  doing: string | null
  pick: (on: On | null) => void
  act: (action: Action, to: string | undefined, lasts: string | undefined) => Promise<void>
}

const sentence = (e: unknown) => (e instanceof Error ? e.message : String(e))
/** One name for an action, whatever thing it belongs to. */
export const idOf = (action: Action) => JSON.stringify(action.event)
export const same = (a: On | null, b: On | null) => a?.kind === b?.kind && a?.path === b?.path

export const useFaults = create<FaultState>()((set) => ({
  offered: null,
  trouble: null,
  picked: null,
  said: {},
  doing: null,

  pick(on) {
    set({ picked: on, said: {} })
    const { view, choose } = useStore.getState()
    if (on && view && isOnMap(view, on)) choose(on)
  },

  async act(action, to, lasts) {
    const { run } = useRun.getState()
    if (run === null) return
    const id = idOf(action)
    const { doing } = useFaults.getState()
    if (doing !== null) {
      if (doing !== id) set((s) => ({ said: { ...s.said, [id]: { text: 'Not done. The change before this one has no answer yet. Try it again.', ok: false } } }))
      return
    }
    set({ doing: id, said: {} })
    const tell = (text: string, ok: boolean) => {
      // The answer of an older run says nothing about this one.
      if (useRun.getState().run === run) set((s) => ({ doing: null, said: { ...s.said, [id]: { text, ok } } }))
    }
    try {
      const { at_ns } = await source.act(run, { event: action.event, ...(to === undefined ? {} : { to }), ...(lasts === undefined ? {} : { for: lasts }) })
      tell(`Done. It takes effect at ${moment(at_ns)}.`, true)
    } catch (e) {
      tell(`Not done. ${sentence(e)}`, false)
    }
  },
}))

/** The groups to show for a thing: itself first. A part comes with its ports, and a port with its part. */
export function groupsFor(offered: Actions, on: On): ThingActions[] {
  const part = on.kind === 'part' ? on.path : on.kind === 'port' ? partOfPort(on.path) : null
  const near = offered.things.filter((t) => same(t.on, on) || (part !== null && ((t.on.kind === 'part' && t.on.path === part) || (on.kind === 'part' && t.on.kind === 'port' && partOfPort(t.on.path) === part))))
  return [...near.filter((t) => same(t.on, on)), ...near.filter((t) => !same(t.on, on))]
}

// ---- asking the engine

let asking = false

/** Once for each run: the list is made when a run is prepared, and stays the same until the next start. */
async function ask() {
  const { run, engine } = useRun.getState()
  if (run === null || engine !== 'there' || asking) return
  asking = true
  try {
    const offered = JSON.parse(await source.actions(run)) as Actions
    if (useRun.getState().run === run) useFaults.setState({ offered, trouble: null })
  } catch (e) {
    if (useRun.getState().run === run) useFaults.setState({ offered: null, trouble: sentence(e) })
  } finally {
    asking = false
    if (useRun.getState().run !== run) void ask() // another run has begun meanwhile
  }
}

useRun.subscribe((now, before) => {
  if (now.run !== before.run || now.engine === 'starting') useFaults.setState({ offered: null, trouble: null, said: {}, doing: null })
  if (now.engine === 'there' && before.engine !== 'there') void ask()
})
useStore.subscribe((now, before) => {
  if (now.chosen === before.chosen) return
  const { chosen } = now
  const picked = chosen && (chosen.kind === 'part' || chosen.kind === 'port' || chosen.kind === 'link') ? { kind: chosen.kind, path: chosen.path } : null
  if (!same(picked, useFaults.getState().picked)) useFaults.setState({ picked, said: {} })
})
