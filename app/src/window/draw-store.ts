// What a person is drawing now: a line on its way from a port, or the list "Connect to…".
// The question to the checker and its answer live in edit-store.ts; this file only acts on them.
import { create } from 'zustand'
import type { Point } from '../map/geometry'
import type { Thing } from '../map/things'
import { keyOf, verdictsOf, type Judged, type Plug } from '../map/verdicts'
import type { Fits } from '../shared/editing'
import { useEditStore } from './edit-store'

export interface Pull {
  /** The port that stays: where a new link begins, or the other end of a cable that is plugged elsewhere. */
  port: string
  plug: Plug | null
  /** On the screen, not on the map: the line is drawn over the window. */
  from: Point
  to: Point
  over: Thing | null
  /** The part under the mouse, also when the mouse is on none of its ports. */
  part: string | null
  /** The mouse was let go before the answer came. */
  dropped: boolean
}

interface DrawStore {
  pull: Pull | null
  /** The port or part that the list "Connect to…" is open for. With `plug`: the port that keeps the cable. */
  list: { path: string; plug: Plug | null } | null
  /** Why nothing was joined. */
  said: string | null
  /** Adds a part of this type beside the chosen one. null: there is no map. */
  add: ((type: string) => void) | null
  begin: (pull: Pick<Pull, 'port' | 'plug' | 'from' | 'to'>) => void
  move: (at: Pick<Pull, 'from' | 'to' | 'over' | 'part'>) => void
  drop: () => void
  cancel: () => void
  openList: (path: string, plug?: Plug) => void
  closeList: () => void
  /** Joins what the answer of the open question allows. false: it does not allow it. */
  join: (port: string, to: Thing, plug: Plug | null) => boolean
}

const plugNow = () => {
  const { pull, list } = useDrawStore.getState()
  return pull?.plug ?? list?.plug ?? null
}
const known = new WeakMap<Fits, Map<string, Judged>>()
/** The verdicts of the question that is open now. null: no question, or no answer yet. */
export function verdicts(answer: Fits | null | undefined): ReadonlyMap<string, Judged> | null {
  if (!answer) return null
  let all = known.get(answer)
  if (!all) known.set(answer, (all = verdictsOf(answer, plugNow())))
  return all
}
export const useVerdicts = () => verdicts(useEditStore((s) => s.drag?.answer))

export const useDrawStore = create<DrawStore>()((set, get) => {
  let pulls = 0

  function end() {
    pulls++
    set({ pull: null })
    useEditStore.getState().dragEnd()
  }

  function finish(pull: Pull) {
    if (pull.over) get().join(pull.port, pull.over, pull.plug)
    end()
  }

  return {
    pull: null,
    list: null,
    said: null,
    add: null,

    begin(start) {
      const mine = ++pulls
      set({ pull: { ...start, over: null, part: null, dropped: false }, said: null })
      void useEditStore.getState().dragStart(start.port, start.plug?.link).then(() => {
        const { pull } = get()
        if (mine !== pulls || !pull) return
        if (!useEditStore.getState().drag?.answer) end() // it failed, and the store has said why
        else if (pull.dropped) finish(pull)
      })
    },
    move(at) {
      const { pull } = get()
      if (pull && !pull.dropped) set({ pull: { ...pull, ...at } })
    },
    drop() {
      const { pull } = get()
      if (!pull) return
      const stays = pull.over?.kind === 'port' && (pull.over.path === pull.port || pull.over.path === pull.plug?.from)
      if (!pull.over || stays) end()
      else if (useEditStore.getState().drag?.answer) finish(pull)
      else set({ pull: { ...pull, dropped: true } })
    },
    cancel() {
      if (get().pull) end()
    },

    openList(path, plug) {
      get().cancel()
      set({ list: { path, plug: plug ?? null }, said: null })
    },
    closeList() {
      set({ list: null })
      useEditStore.getState().dragEnd()
    },

    join(port, to, plug) {
      const { drag, apply } = useEditStore.getState()
      const judged = verdicts(drag?.answer)?.get(keyOf(to))
      if (!judged) return false
      if (judged.verdict === 'no') {
        set({ said: judged.text ?? 'These two cannot be joined' })
        return false
      }
      const from = { kind: 'port', path: port } as const
      if (plug) apply([{ replug: { link: { kind: 'link', path: plug.link }, from: { kind: 'port', path: plug.from }, to: { kind: 'port', path: to.path } } }])
      else if (to.kind === 'link') apply([{ connect: { port: from, link: { kind: 'link', path: to.path } } }])
      else {
        const [type] = judged.types // the best one stands first
        apply([{ connect: { ports: [from, { kind: 'port', path: to.path }], ...(type === undefined ? {} : { type }) } }])
      }
      set({ said: null })
      return true
    },
  }
})

// A line that was let go waits for its verdict. Until then Escape or a press elsewhere gives it up, and no link is made.
{
  const press = () => { useDrawStore.getState().cancel() }
  const key = (k: KeyboardEvent) => {
    if (k.key !== 'Escape') return
    k.stopPropagation() // it closes no card
    press()
  }
  useDrawStore.subscribe(({ pull }, before) => {
    const waits = pull?.dropped === true
    if (waits === (before.pull?.dropped === true)) return
    if (waits) {
      window.addEventListener('keydown', key, true)
      window.addEventListener('pointerdown', press, true)
    } else {
      window.removeEventListener('keydown', key, true)
      window.removeEventListener('pointerdown', press, true)
    }
  })
}

/** What lies under the mouse: a port, a bus, an air or a service. */
function under({ x, y }: Point): Pick<Pull, 'over' | 'part'> {
  const at = document.elementFromPoint(x, y)
  const port = at?.closest('[data-port]')?.getAttribute('data-port')
  const link = at?.closest('[data-link]')?.getAttribute('data-link')
  const part = at?.closest('[data-part], [data-unfolded]')
  return {
    over: port ? { kind: 'port', path: port } : link ? { kind: 'link', path: link } : null,
    part: part?.getAttribute('data-part') ?? part?.getAttribute('data-unfolded') ?? null,
  }
}

const FAR = 4 // so many pixels make a drag out of a click

/** The end of a line is no click, also when the mouse is let go where it went down: it must not open a card. */
function noClick() {
  const swallow = (c: MouseEvent) => { c.stopPropagation() }
  const done = () => { setTimeout(() => { window.removeEventListener('click', swallow, true) }) } // the click comes right after
  window.addEventListener('click', swallow, true)
  window.addEventListener('pointerup', done, { once: true })
  window.addEventListener('pointercancel', done, { once: true })
}

/**
 * The mouse went down on a port or on the end of a cable. A line begins as soon as the mouse has moved a little; until
 * then it may be a click. `start` is the place that stays: the port, or the other end of the cable.
 */
export function pullFrom(e: React.PointerEvent, start: Element, port: string, plug: Plug | null = null) {
  if (e.button !== 0 || !useEditStore.getState().editable) return
  const first = { x: e.clientX, y: e.clientY }
  const store = useDrawStore.getState()
  const from = (to: Point): Point => {
    const r = start.getBoundingClientRect() // each time, because the map can be moved or made larger meanwhile
    if (plug) return { x: r.x + r.width / 2, y: r.y + r.height / 2 }
    return { x: to.x > r.x + r.width / 2 ? r.right : r.left, y: r.y + r.height / 2 }
  }
  let begun = false
  const move = (m: PointerEvent) => {
    const to = { x: m.clientX, y: m.clientY }
    if (!begun) {
      if (Math.hypot(to.x - first.x, to.y - first.y) < FAR) return
      begun = true
      noClick()
      store.begin({ port, plug, from: from(to), to })
    }
    store.move({ from: from(to), to, ...under(to) })
  }
  const stop = () => {
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', up)
    window.removeEventListener('pointercancel', cancel)
    window.removeEventListener('blur', cancel)
    window.removeEventListener('keydown', key, true)
  }
  const up = (u: PointerEvent) => {
    if (begun) move(u)
    stop()
    if (begun) store.drop()
  }
  const cancel = () => {
    stop()
    store.cancel()
  }
  const key = (k: KeyboardEvent) => {
    if (k.key !== 'Escape' || !begun) return
    k.stopPropagation()
    cancel()
  }
  window.addEventListener('pointermove', move)
  window.addEventListener('pointerup', up)
  window.addEventListener('pointercancel', cancel)
  window.addEventListener('blur', cancel)
  window.addEventListener('keydown', key, true)
}
