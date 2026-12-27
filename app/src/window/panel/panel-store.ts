// What a person does with the chosen thing as a whole: rename it, delete it, or change all copies at once.
// The project itself is changed by edit-store.ts.
import { create } from 'zustand'
import type { Thing } from '../../map/things'
import type { MenuCommand } from '../../shared/source'
import type { SystemView } from '../../shared/system-view.gen'
import { useEditStore } from '../edit-store'
import { partOfPort, useStore } from '../store'
import { NAME, send } from './typed-store'
import { exact } from './values'

interface PanelStore {
  renaming: boolean
  /** The counted name whose copies are changed all at once, for example joint for joint1 to joint6. */
  allOf: string | null
}
export const usePanel = create<PanelStore>()(() => ({ renaming: false, allOf: null }))

useStore.subscribe((now, before) => {
  if (now.chosen?.path !== before.chosen?.path || now.chosen?.kind !== before.chosen?.kind) usePanel.setState({ renaming: false })
})

// A rename that was refused must not be followed later. The store takes the answer before the queue is empty.
useEditStore.subscribe((now, before) => {
  if (before.running && !now.running) useStore.setState({ follow: null })
})

/**
 * News that stays until the person has seen it: what was not made and why, and what the program wrote beside its answer.
 * The store gets these two with the repair of the editing shell; until then they are missing here.
 */
export interface News {
  lost?: readonly string[]
  details?: string | null
  dismissLost?: (entry?: number) => void
  /** How many changes the window still waits for before it closes. */
  closing?: number | null
}
export const useNews = () => useEditStore() as ReturnType<typeof useEditStore.getState> & News

/** Only a person takes news away, one by one. */
export function seen(entry: number) {
  const { lost = [], dismissLost } = useEditStore.getState() as News
  if (dismissLost) {
    dismissLost(entry)
    return
  }
  const left: News = { lost: lost.filter((_, i) => i !== entry) }
  useEditStore.setState(left as Partial<ReturnType<typeof useEditStore.getState>>)
}

/** What the title of the card names: a port belongs to its part, and one copy can stand for all of them. */
export function subject(view: SystemView, chosen: Thing, allOf: string | null): Thing {
  if (chosen.kind !== 'part' && chosen.kind !== 'port') return chosen
  const path = chosen.kind === 'port' ? partOfPort(chosen.path) : chosen.path
  const counted = view.parts.find((p) => p.path === path)?.copy_of?.path
  return { kind: 'part', path: counted !== undefined && counted === allOf ? counted : path }
}

function current(): { chosen: Thing; on: Thing } | null {
  const { view, chosen } = useStore.getState()
  if (!view || !chosen || !useEditStore.getState().editable) return null
  return { chosen, on: subject(view, chosen, usePanel.getState().allOf) }
}

/** The last word of a path: the name that the project gives. */
export const lastWord = (path: string) => path.slice(path.lastIndexOf('/') + 1)

export function rename(name: string) {
  const what = current()
  if (!what) return
  const { chosen, on } = what
  if (on.kind !== 'project') {
    // The thing stays chosen: when it is there under its new name, the store follows it.
    const path = on.path.slice(0, on.path.length - lastWord(on.path).length) + name
    useStore.setState({ follow: { kind: chosen.kind, path: path + chosen.path.slice(on.path.length) } })
  }
  send(exact(on), { [NAME]: name }, [{ rename: { on: exact(on), name } }])
}

export function remove() {
  const what = current()
  if (what && what.on.kind !== 'project') useEditStore.getState().apply([{ remove: { things: [exact(what.on)] } }])
}

export function startRenaming() {
  if (current()) usePanel.setState({ renaming: true })
}

/** The keys of a text input belong to that input: Ctrl+Z there takes back letters, not a change of the project. */
const typesInto = (target: EventTarget | null) =>
  target instanceof HTMLTextAreaElement || (target instanceof HTMLElement && target.isContentEditable) || (target instanceof HTMLInputElement && ['text', 'search', 'number'].includes(target.type))

/** Also while an edit is on its way: its title is not there yet, but the next step may already be to take it back. */
function undoOrRedo(which: 'undo' | 'redo') {
  const s = useEditStore.getState()
  if (s.question === null && ((which === 'undo' ? s.undoTitle : s.redoTitle) !== null || s.running)) s[which]()
}

/** Delete and F2 are about the thing on the map. With an input, a list or a button in hand the person means that one. */
const onControl = (target: EventTarget | null) => target instanceof HTMLInputElement || target instanceof HTMLSelectElement

export function onKey(e: KeyboardEvent) {
  if (e.defaultPrevented || typesInto(e.target) || useEditStore.getState().question !== null) return
  const letter = (e.ctrlKey || e.metaKey) && !e.altKey ? e.key.toLowerCase() : ''
  if (letter === 'z' && !e.shiftKey) undoOrRedo('undo')
  else if (letter === 'z' || letter === 'y') undoOrRedo('redo')
  else if (e.key === 'F2') {
    if (onControl(e.target)) return
    startRenaming()
  }
  else if (e.key === 'Delete' && !e.ctrlKey && !e.shiftKey && !e.altKey) {
    // With a port chosen it would not be clear what goes.
    if (onControl(e.target) || e.target instanceof HTMLButtonElement || useStore.getState().chosen?.kind === 'port') return
    remove()
  } else return
  e.preventDefault()
}

/** The entries of the menu that change a project. false: this one is not ours. */
export function onMenu(command: MenuCommand): boolean {
  if (command === 'new-project') void useEditStore.getState().newProject()
  else if (command === 'undo' || command === 'redo') undoOrRedo(command)
  else return false
  return true
}
