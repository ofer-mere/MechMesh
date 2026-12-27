// Reads the answer to "where may this link end?". It judges nothing itself.
import type { Fits } from '../shared/editing'
import type { Thing } from './things'

type End = Fits['ends'][number]
export type Verdict = End['verdict']
export interface Judged {
  verdict: Verdict
  types: readonly string[]
  text: string | null
}

export const VERDICTS: Record<Verdict, string> = { fits: 'Can be joined', mistake: 'Can be joined, but something must be repaired', no: 'Cannot be joined' }
/** The best first. */
export const ORDER: readonly Verdict[] = ['fits', 'mistake', 'no']

/** The end of a link that is being plugged elsewhere. */
export interface Plug {
  link: string
  type: string
  /** The port that it leaves. */
  from: string
}

export const keyOf = (t: Pick<Thing, 'kind' | 'path'>) => `${t.kind}:${t.path}`

/** The verdict for each thing. When a cable is plugged elsewhere it stays the same cable, so only ports that it can join count. */
export function verdictsOf(answer: Fits, plug: Plug | null): Map<string, Judged> {
  const name = answer.link_types.find((t) => t.type === plug?.type)?.name ?? plug?.type ?? ''
  return new Map(
    answer.ends.map((e): [string, Judged] => {
      if (plug && e.on.kind === 'link') return [keyOf(e.on), { verdict: 'no', types: [], text: 'The end of a cable goes to a port' }]
      if (plug && e.verdict !== 'no' && !e.types.includes(plug.type)) return [keyOf(e.on), { verdict: 'no', types: [], text: `Another type of link could join these two, but not this one (${name})` }]
      return [keyOf(e.on), e]
    }),
  )
}
