// What a person typed and what is not in the file: on its way to the program, or refused by it.
//
// Nothing that was typed is thrown away without the person. A refused text stays at its input, also when the card was
// closed in between, until it could be written or the person gives it up.
import { create } from 'zustand'
import type { Operation } from '../../shared/editing'
import type { Thing } from '../../shared/values.gen'
import { useEditStore } from '../edit-store'
import { useStore } from '../store'
import { isOwn } from './values'

/** The place of the name of a thing, among the places of its values. Those are written as JSON lists. */
export const NAME = 'name'

export interface Typed {
  on: Thing
  /** The id of a row of the panel, or NAME. */
  row: string
  text: string
  /** The request that it was sent with. */
  ops: Operation[]
  /** Why it was not written. null: there is no answer yet. */
  why: string | null
  /** The news that stood there when it was sent. */
  news: readonly string[]
}

export const useTyped = create<{ typed: readonly Typed[] }>()(() => ({ typed: [] }))

export const at = (on: Thing, row?: string) => (t: Typed) => t.on.kind === on.kind && t.on.path === on.path && (row === undefined || t.row === row)
const put = (typed: readonly Typed[]) => { useTyped.setState({ typed }) }
const newsOf = () => useEditStore.getState().lost

/** Sends a request and remembers what was typed for it. */
export function send(on: Thing, texts: Readonly<Record<string, string>>, ops: Operation[]) {
  const news = newsOf()
  const now = Object.entries(texts).map(([row, text]): Typed => ({ on, row, text, ops, why: null, news }))
  put([...useTyped.getState().typed.filter((t) => !now.some((n) => at(n.on, n.row)(t))), ...now])
  go(ops)
}

/** The same request once more, as the answer to a question. */
export function sendAgain(ops: Operation[], answers?: number) {
  const news = newsOf()
  put(useTyped.getState().typed.map((t) => (t.ops === ops ? { ...t, why: null, news } : t)))
  go(ops, answers)
}

function go(ops: Operation[], answers?: number) {
  useEditStore.getState().apply(ops, answers)
  const { running, waiting } = useEditStore.getState()
  if (!running && waiting === 0) settle() // it was not even taken
}

/** The person gives a text up. */
export function giveUp(on: Thing, rows: readonly string[]) {
  put(useTyped.getState().typed.filter((t) => !rows.some((row) => at(on, row)(t))))
}

/** What the project has at this place. undefined: the thing is not there any more. */
function written({ on, row }: Typed): string | undefined {
  const thing = useEditStore.getState().values?.things.find((t) => t.on.kind === on.kind && t.on.path === on.path)
  if (!thing) return undefined
  if (row === NAME) return on.kind === 'project' ? useStore.getState().view?.project.name ?? '' : on.path.slice(on.path.lastIndexOf('/') + 1)
  const value = thing.values.find((v) => JSON.stringify(v.key) === row)
  return value && isOwn(value) ? (value.text ?? '') : ''
}
/** The program may write a list with brackets and spaces that the person did not type. In any other text spaces count. */
const LIST = /^\s*\[(.*)\]\s*$/
const bare = (text: string) => text.replace(LIST, '$1').replace(/\s+/g, '')
const isWritten = (t: Typed) => {
  const now = written(t)
  return now === undefined || (LIST.test(now) ? bare(now) === bare(t.text) : now.trim() === t.text.trim())
}

/** All that was sent has its answer. What is not in the file now, although something failed, was not written. */
function settle() {
  const { typed } = useTyped.getState()
  if (typed.length === 0) return
  const { message, question } = useEditStore.getState()
  const news = newsOf()
  put(
    typed.flatMap((t) => {
      if (isWritten(t)) return []
      if (t.why !== null) return [t]
      const why = question?.refusal.text ?? message ?? (news !== t.news ? news.at(-1) : undefined)
      return why === undefined ? [] : [{ ...t, why }]
    }),
  )
}

useEditStore.subscribe((now, before) => {
  if (before.running && !now.running) settle()
  else if (now.values !== before.values) {
    const { typed } = useTyped.getState()
    const left = typed.filter((t) => t.why === null || !isWritten(t))
    if (left.length < typed.length) put(left)
  }
})
// Another project has nothing to do with it, also when its things have the same names.
useStore.subscribe((now, before) => {
  if (now.folder !== before.folder && useTyped.getState().typed.length > 0) put([])
})
