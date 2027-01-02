import { hiddenBy, linkHasNode, linkId, partId, type Opened } from '../../map/drawing'
import type { LifeEvent, State } from '../../shared/run'
import type { SystemView } from '../../shared/system-view.gen'
import { LIFE } from '../run/words'
import { partOfPort } from '../store'
import type { Changes } from './changes'

/** A sign on the map that something is not as in the project. Each has its own picture and says it in words. */
export interface FaultMark {
  /** box: a part, a bus or a closed group. line: a cable. port: a row of a box. */
  at: 'box' | 'line' | 'port'
  /** The id of the box, or the path of the link or port. */
  id: string
  words: string
  /** It does nothing now, or it is gone. Else it was only changed. */
  isDown: boolean
}

const when = (ns: number) => `${Number((ns / 1e9).toFixed(3))} s`

/**
 * What stands on the map. `up` and `powered` are told by the engine and hold now. Everything else is a fact with its moment: "changed at 5 s"
 * stays true also if later news was left out.
 */
export function marksOf(view: SystemView, opened: Opened, state: Partial<Pick<State, 'links' | 'parts'>>, lives: readonly LifeEvent[], changes: Changes): FaultMark[] {
  const marks: FaultMark[] = []
  const inside = new Map<string, { down: number; changed: number }>()
  /** In a closed group nothing of it is seen, so the group counts. */
  const put = (path: string, mark: FaultMark) => {
    const outer = hiddenBy(path, opened)
    if (outer === null) {
      marks.push(mark)
      return
    }
    const n = inside.get(outer) ?? { down: 0, changed: 0 }
    n[mark.isDown ? 'down' : 'changed'] += 1
    inside.set(outer, n)
  }
  const nodes = new Set(view.links.filter(linkHasNode).map((l) => l.path))
  const of = (kind: string) => {
    const newest = new Map<string, number>()
    for (const c of changes.values()) if (c.on.kind === kind && !c.isBack && c.what.startsWith('value ')) newest.set(c.on.path, Math.max(newest.get(c.on.path) ?? 0, c.at_ns))
    return newest
  }

  const changedLinks = of('link')
  for (const { path } of view.links) {
    const isDown = state.links?.[path]?.up === false
    const at = changedLinks.get(path)
    if (!isDown && at === undefined) continue
    const words = isDown ? '✕ does not work now' : `✎ changed at ${when(at ?? 0)}`
    put(path, nodes.has(path) ? { at: 'box', id: linkId(path), words, isDown } : { at: 'line', id: path, words, isDown })
  }

  const changedParts = of('part')
  const gone = new Map<string, LifeEvent>()
  for (const l of lives) gone.set(l.part, l)
  for (const { path } of view.parts) {
    const life = gone.get(path)
    const again = changes.get(`part:${path} supply`)
    const isGone = life !== undefined && !(again?.isBack === true && again.at_ns >= life.time_ns)
    const hasNoPower = state.parts?.[path]?.powered === false
    const at = changedParts.get(path)
    if (!hasNoPower && !isGone && at === undefined) continue
    const words = hasNoPower ? '⏻ no power' : isGone ? `✕ ${life.what === 'crashed' || life.what === 'no-answer' ? LIFE[life.what] : 'ended'} at ${when(life.time_ns)}` : `✎ changed at ${when(at ?? 0)}`
    put(path, { at: 'box', id: partId(path), words, isDown: hasNoPower || isGone })
  }

  const changedPorts = of('port')
  const plugs = [...changes.values()].filter((c) => c.what === 'plug' && !c.isBack)
  for (const { on, at_ns } of plugs) put(partOfPort(on.path), { at: 'port', id: on.path, words: `⏏ pulled out at ${when(at_ns)}`, isDown: true })
  for (const [path, at] of changedPorts) if (!plugs.some((p) => p.on.path === path)) put(partOfPort(path), { at: 'port', id: path, words: `✎ changed at ${when(at)}`, isDown: false })

  for (const [path, { down, changed }] of inside) {
    const words = [...(down > 0 ? [`✕ ${down} inside ${down === 1 ? 'does' : 'do'} not work`] : []), ...(changed > 0 ? [`✎ ${changed} changed inside`] : [])].join(', ')
    marks.push({ at: 'box', id: partId(path), words, isDown: down > 0 })
  }
  return marks
}

/**
 * The signs as rules for what the map has drawn already, so the map itself is not drawn again and knows nothing of faults.
 * The words are all from here: no text of a project gets into a rule but as an escaped name.
 */
export function rulesOf(marks: readonly FaultMark[]): string {
  return marks
    .map(({ at, id, words, isDown }) => {
      const look = `content: "${words}"; --sign: var(${isDown ? '--error' : '--warning'});`
      const name = CSS.escape(id)
      if (at === 'port') return `[data-port="${name}"]::after { ${look} }`
      const line = `[data-of="${at === 'line' ? name : CSS.escape(id.slice(id.indexOf(':') + 1))}"] .wire.wire { animation: none; stroke: var(--error); stroke-dasharray: 2 9; }`
      if (at === 'line') return `[data-label="${CSS.escape(linkId(id))}"] { visibility: visible !important; }\n[data-label="${CSS.escape(linkId(id))}"]::before { ${look} }${isDown ? `\n${line}` : ''}`
      const isLink = id.startsWith('link:')
      return `.react-flow__node[data-id="${name}"]::after { ${look} }${isDown ? `\n${isLink ? line : `.react-flow__node[data-id="${name}"] > .part { border: 2px dashed var(--error); opacity: 0.72; }`}` : ''}`
    })
    .join('\n')
}
