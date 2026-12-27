import {
  Background,
  BackgroundVariant,
  BaseEdge,
  EdgeLabelRenderer,
  Handle,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  useOnViewportChange,
  type Edge,
  type EdgeProps,
  type FitViewOptions,
  type ReactFlowProps,
  type Node,
  type NodeProps,
} from '@xyflow/react'
import { memo, useCallback, useEffect, useMemo, useState } from 'react'
import { bodyAt, nameFor, placeOperation, sizeOf, toStore, withPuts, type Put } from '../map/putting'
import { bodyId, carried, draw, hiddenBy, linkId, linkHasNode, partId, type AssemblyFrame, type BodyFrame, quietClasses, STEP, type Box, type Drawing, type Line, type LinkBox, type PartBox } from '../map/drawing'
import type { Point } from '../map/geometry'
import { freeSpot } from '../map/place'
import { isLarge, type Thing } from '../map/things'
import { ORDER, type Judged } from '../map/verdicts'
import { kindOf, motionWords, nameOf, portHint, realismWords, SHAPE, worst, type Level } from '../map/words'
import { visible } from '../map/visible'
import type { Finding } from '../shared/findings.gen'
import type { Operation } from '../shared/editing'
import type { Layout, Link, SystemView } from '../shared/system-view.gen'
import { ConnectList } from './ConnectList'
import './draw.css'
import { pullFrom, useDrawStore, useVerdicts } from './draw-store'
import { useEditStore } from './edit-store'
import { Mark, Meter } from './Mark'
import { PART_TYPE } from './PartsList'
import { Pulling, Sign } from './Pulling'
import { partOfPort, useStore } from './store'

type Marks = ReadonlyMap<string, { level: Level; count: number }>
interface Data<B extends Box> extends Record<string, unknown> {
  box: B
  marks: Marks
  chosen: string | null
  /** A link whose class says little about the network. */
  quiet: boolean
}
type LineData = { quiet: boolean; line: Line; mark: { level: Level; count: number } | undefined; chosen: boolean } & Record<string, unknown>

/** One name for a thing, to compare: a port counts for its row. */
const key = (t: Thing) => `${t.kind}:${t.path}`

/** React Flow wants a point where lines begin. Our lines have their own paths, so it is never seen. */
const Hidden = () => (
  <>
    <Handle type="source" position={Position.Top} isConnectable={false} />
    <Handle type="target" position={Position.Top} isConnectable={false} />
  </>
)

const PartNode = memo(function PartNode({ data: { box, marks, chosen } }: NodeProps<Node<Data<PartBox>>>) {
  const { toggleAssembly, togglePorts, choose } = useStore.getState()
  const { part, rows, folded, canFold } = box
  const mark = marks.get(box.id)
  const words = realismWords(part.way, part.realism)
  const editable = useEditStore((s) => s.editable)
  const verdicts = useVerdicts()
  const from = useEditStore((s) => (s.drag && partOfPort(s.drag.port) === part.path ? s.drag.port : null)) // only this box is drawn again
  const isOver = useDrawStore((s) => s.pull !== null && s.pull.part === part.path)
  return (
    <>
    <div className={`part ${part.kind}${chosen === box.id ? ' chosen' : ''}`} data-part={part.path}>
      <Hidden />
      <div className="head">
        <div className="names">
          <strong title={visible(part.path)}>{visible(nameOf(part))}</strong>
          <span title={visible(part.type)}>{visible(kindOf(part))}</span>
        </div>
        {mark && <Mark {...mark} />}
      </div>
      <ul>
        {rows.map((p) => {
          const id = `port:${part.path}.${p.name}`
          const m = marks.get(id)
          const judged = verdicts?.get(id)
          return (
            <li
              key={p.name}
              className={`${chosen === id ? 'chosen' : ''}${editable ? ' nodrag nopan can-pull' : ''}${judged ? ` verdict ${judged.verdict}` : ''}${from === `${part.path}.${p.name}` ? ' pulled' : ''}`}
              onPointerDown={(e) => { pullFrom(e, e.currentTarget, `${part.path}.${p.name}`) }}
              data-port={`${part.path}.${p.name}`}
              onClick={(e) => {
                e.stopPropagation()
                choose({ kind: 'port', path: `${part.path}.${p.name}` })
              }}
            >
              {judged && <Sign verdict={judged.verdict} />}
              <span className="port">{visible(p.name)}</span>
              {m ? <Mark {...m} /> : null}
              <span className="hint" title={visible(p.type)}>{visible(portHint(p))}</span>
            </li>
          )
        })}
      </ul>
      {canFold && (
        <button type="button" className="more nodrag" onClick={(e) => { e.stopPropagation(); togglePorts(part.path) }}>
          {folded.length === 0 ? 'Hide unused ports' : verdicts ? <Unused verdicts={foldedOnes(box, verdicts)} /> : `Show ${folded.length} unused ports`}
        </button>
      )}
      <div className="foot">
        {part.kind === 'assembly' ? (
          <button type="button" className="open nodrag" onClick={(e) => { e.stopPropagation(); toggleAssembly(part.path) }}>
            Show what is inside
          </button>
        ) : (
          <span className="realism" title="How much is modelled, and how that was checked">
            {part.realism && <Meter lowest={part.realism.lowest} highest={part.realism.highest} />}
            <span>
              {visible(words.model)}
              {words.checked && <span className="checked">, {visible(words.checked)}</span>}
            </span>
          </span>
        )}
      </div>
    </div>
    {isOver && folded.length > 0 && <Unfolded box={box} verdicts={verdicts} />}
    </>
  )
})

const foldedOnes = ({ part, folded }: PartBox, verdicts: ReadonlyMap<string, Judged>) =>
  folded.flatMap((p) => {
    const path = `${part.path}.${p.name}`
    const judged = verdicts.get(`port:${path}`)
    return judged ? [{ name: p.name, path, judged }] : []
  })

/** What the row of the folded ports says while a line is drawn. */
function Unused({ verdicts }: { verdicts: ReturnType<typeof foldedOnes> }) {
  const best = ORDER.find((v) => verdicts.some((x) => x.judged.verdict === v))
  const open = verdicts.filter((x) => x.judged.verdict !== 'no').length
  return (
    <span className={`verdict ${best ?? ''}`}>
      {best && <Sign verdict={best} />}
      {open} of {verdicts.length} unused ports can be joined
    </span>
  )
}

/** The folded ports of the part under the mouse, over the map, so that a line can end at them and no box changes its height. */
function Unfolded({ box, verdicts }: { box: PartBox; verdicts: ReadonlyMap<string, Judged> | null }) {
  const all = verdicts ? foldedOnes(box, verdicts) : null
  const open = (all ?? []).filter((x) => x.judged.verdict !== 'no').sort((a, b) => ORDER.indexOf(a.judged.verdict) - ORDER.indexOf(b.judged.verdict))
  return (
    <ul className="unfolded" data-unfolded={box.part.path}>
      {open.map(({ name, path, judged }) => (
        <li key={name} className={`verdict ${judged.verdict}`} data-port={path}>
          <Sign verdict={judged.verdict} />
          <span className="port">{visible(name)}</span>
        </li>
      ))}
      <li className="rest">{all === null ? 'Asking which ports fit…' : `${all.length - open.length} unused ports cannot be joined`}</li>
    </ul>
  )
}

const LinkNode = memo(function LinkNode({ data: { box, marks, chosen, quiet } }: NodeProps<Node<Data<LinkBox>>>) {
  const { link } = box
  const mark = marks.get(box.id)
  const judged = useVerdicts()?.get(box.id)
  return (
    <div className={`hub ${link.shape} ${quiet ? 'quiet-line' : ''}${chosen === box.id ? ' chosen' : ''}${judged ? ` verdict ${judged.verdict}` : ''}`} data-link={link.path} title={visible(link.type)}>
      <Hidden />
      {judged && <Sign verdict={judged.verdict} />}
      <strong>{visible(nameOf(link))}</strong>
      <span>{visible(link.type_name) ?? visible(SHAPE[link.shape])}</span>
      {mark && <Mark {...mark} />}
    </div>
  )
})

const AssemblyNode = memo(function AssemblyNode({ data: { box, marks, chosen } }: NodeProps<Node<Data<AssemblyFrame>>>) {
  const { toggleAssembly } = useStore.getState()
  const mark = marks.get(box.id)
  return (
    <div className={`frame assembly${chosen === box.id ? ' chosen' : ''}`} data-part={box.part.path}>
      <Hidden />
      <div className="tab">
        <strong>{visible(nameOf(box.part))}</strong>
        <span>{visible(kindOf(box.part))}</span>
        {mark && <Mark {...mark} />}
        <button type="button" className="open nodrag" onClick={(e) => { e.stopPropagation(); toggleAssembly(box.part.path) }}>
          Close
        </button>
      </div>
    </div>
  )
})

const BodyNode = memo(function BodyNode({ data: { box, marks, chosen } }: NodeProps<Node<Data<BodyFrame>>>) {
  const { body } = box
  const mark = marks.get(box.id)
  return (
    <div className={`frame body${box.open ? ' loose' : ''}${chosen === box.id ? ' chosen' : ''}`} data-body={body.path}>
      <div className="tab">
        <strong>{visible(nameOf({ path: body.path, label: null }))}</strong>
        <span>
          {visible(motionWords(body))}
        </span>
        {mark && <Mark {...mark} />}
      </div>
    </div>
  )
})

/** A path with rounded corners. */
function rounded(points: readonly Point[], radius = 9): string {
  let d = ''
  points.forEach((p, i) => {
    const [a, b] = [points[i - 1], points[i + 1]]
    if (!a || !b) {
      d += `${i ? 'L' : 'M'}${p.x} ${p.y}`
      return
    }
    const cut = (q: Point) => {
      const far = Math.hypot(q.x - p.x, q.y - p.y)
      const r = Math.min(radius, far / 2) / (far || 1)
      return `${p.x + (q.x - p.x) * r} ${p.y + (q.y - p.y) * r}`
    }
    d += `L${cut(a)}Q${p.x} ${p.y} ${cut(b)}`
  })
  return d
}

/** The middle of the longest level piece, where a name fits. */
function labelSpot(points: readonly Point[]): Point {
  let best: Point = points[0] ?? { x: 0, y: 0 }
  let most = -1
  points.forEach((p, i) => {
    const q = points[i + 1]
    if (!q) return
    const long = Math.abs(p.x - q.x) + (p.y === q.y ? 40 : 0) + Math.abs(p.y - q.y) * 0.5
    if (long > most) {
      most = long
      best = { x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 }
    }
  })
  return best
}

/** Where the grip near the first or the last point of a cable is. The box covers what is not outside it. */
function gripSpot(points: readonly Point[], end: 0 | 1): Point | null {
  const [at, next] = end === 0 ? [points[0], points[1]] : [points.at(-1), points.at(-2)]
  if (!at || !next) return null
  const far = Math.hypot(next.x - at.x, next.y - at.y) || 1
  const out = Math.min(8, far / 2) / far
  return { x: at.x + (next.x - at.x) * out, y: at.y + (next.y - at.y) * out }
}

/** The name of a short cable stands above it, because it would cover the grips. The width of the text is a guess. */
function clearOfGrips(spot: Point, text: string, points: readonly Point[]): Point {
  const half = text.length * 3.4 + 14
  const covers = ([0, 1] as const).some((end) => {
    const g = gripSpot(points, end)
    return g !== null && Math.abs(g.x - spot.x) < half && Math.abs(g.y - spot.y) < 16
  })
  return covers ? { x: spot.x, y: Math.min(...points.map((p) => p.y)) - 18 } : spot
}

const LineEdge = memo(function LineEdge({ data }: EdgeProps<Edge<LineData>>) {
  if (!data) return null
  const { line, mark, chosen, quiet } = data
  const { link } = line
  const bad = !line.fits || mark?.level === 'error'
  const cable = !linkHasNode(link)
  const middle = labelSpot(line.points)
  const spot = cable ? clearOfGrips(middle, nameOf(link), line.points) : middle
  return (
    <g data-line={line.id} data-of={link.path}>
      <BaseEdge path={rounded(line.points)} interactionWidth={14} className={`wire ${link.shape} ${quiet ? 'quiet-line' : ''}${bad ? ' bad' : ''}${chosen ? ' chosen' : ''}`} />
      {cable && link.inside === null && <CableEnds line={line} />}
      {(cable || line.side !== null || !line.fits) && (
        <EdgeLabelRenderer>
          <div
            className={`wire-label${cable && !mark && line.fits ? ' quiet' : ''}${chosen ? ' chosen' : ''}`}
            data-label={line.id}
            style={{ transform: `translate(-50%, -50%) translate(${spot.x}px, ${spot.y}px)` }}
            onClick={(e) => { e.stopPropagation(); useStore.getState().choose({ kind: 'link', path: link.path }) }}
          >
            {cable && mark && <Mark {...mark} />}
            {visible(line.side) ?? (cable ? visible(nameOf(link)) : '')}
            {!line.fits && <em>does not fit</em>}
          </div>
        </EdgeLabelRenderer>
      )}
    </g>
  )
})

/** A grip near each end of a cable, to plug that end elsewhere. The other end stays. */
function CableEnds({ line }: { line: Line }) {
  const editable = useEditStore((s) => s.editable)
  const { link, points } = line
  const ports = link.ends.map((e) => `${e.part}.${e.port}`)
  if (!editable || points.length < 2) return null
  return ([0, 1] as const).map((n) => {
    const at = gripSpot(points, n)
    const [leaves, stays] = [ports[n], ports[1 - n]]
    if (!at || leaves === undefined || stays === undefined) return null
    return (
      <circle
        key={n}
        className="grip nopan"
        data-end={leaves}
        cx={at.x}
        cy={at.y}
        r={6}
        onPointerDown={(e) => {
          e.stopPropagation()
          const other = e.currentTarget.parentElement?.querySelectorAll('.grip')[1 - n]
          if (other) pullFrom(e, other, stays, { link: link.path, type: link.type, from: leaves })
        }}
      >
        <title>Drag to plug this end into another port</title>
      </circle>
    )
  })
}

const nodeTypes = { part: PartNode, link: LinkNode, assembly: AssemblyNode, body: BodyNode }
const edgeTypes = { line: LineEdge }

/** The box that stands for a thing now: itself, or the closed assembly around it. */
function boxId(thing: Thing, opened: Parameters<typeof hiddenBy>[1], view: SystemView): string | null {
  if (thing.kind === 'project') return null
  const path = thing.kind === 'port' ? partOfPort(thing.path) : thing.path
  const outer = hiddenBy(path, opened)
  if (outer !== null) return partId(outer)
  if (thing.kind === 'link') return view.links.some((l) => l.path === path && linkHasNode(l)) ? linkId(path) : null
  return thing.kind === 'body' ? bodyId(path) : partId(path)
}

/** The worst level on each thing. What is hidden in a closed assembly counts for that assembly. */
function marksOf(findings: readonly Finding[], opened: Parameters<typeof hiddenBy>[1]): Marks {
  const levels = new Map<string, Level[]>()
  for (const f of findings) {
    if (f.on.kind === 'project') continue
    const path = f.on.kind === 'port' ? partOfPort(f.on.path) : f.on.path
    const outer = hiddenBy(path, opened)
    const id = outer === null ? key(f.on) : partId(outer)
    levels.set(id, [...(levels.get(id) ?? []), f.level])
  }
  return new Map([...levels].flatMap(([id, l]) => {
    const level = worst(l)
    return level ? [[id, { level, count: l.length }] as const] : []
  }))
}

function toFlow(drawing: Drawing, marks: Marks, chosen: Thing | null, chosenBox: string | null, quiet: ReadonlySet<string>, editable: boolean) {
  const isQuiet = (link: Link) => link.class !== null && quiet.has(link.class)
  const now = chosen ? key(chosen) : null
  const nodes: Node<Data<Box>>[] = drawing.boxes.map((box, i) => ({
    id: box.id,
    type: box.kind,
    position: { x: box.x, y: box.y },
    width: box.w,
    height: box.h,
    // An area follows the boxes on it, and what is inside an assembly is arranged by the app.
    draggable: editable && ((box.kind === 'part' && box.part.inside === null) || (box.kind === 'link' && box.link.inside === null)),
    zIndex: box.kind === 'part' || box.kind === 'link' ? 1000 : i - drawing.boxes.length,
    // Only what changes for this box, so that the others are not drawn again.
    data: { box, marks, quiet: box.kind === 'link' && isQuiet(box.link), chosen: chosenBox === box.id ? (chosen?.kind === 'port' && now?.startsWith(`port:${box.id.slice(5)}.`) ? now : box.id) : null },
    ariaLabel: box.kind === 'part' || box.kind === 'assembly' ? `Part ${visible(nameOf(box.part))}` : box.kind === 'link' ? `${visible(SHAPE[box.link.shape])} ${visible(nameOf(box.link))}` : `Body ${visible(box.body.path)}`,
  }))
  const own = (link: Link) => now === `link:${link.path}`
  const touches = (line: Line) => own(line.link) || (chosen?.kind === 'port' && line.ends.some((n) => { const e = line.link.ends[n]; return e !== undefined && `${e.part}.${e.port}` === chosen.path }))
  const edges: Edge<LineData>[] = drawing.lines.map((line) => {
    const chosenLine = touches(line)
    const e = line.ends.map((n) => line.link.ends[n]?.part ?? '')
    const box = (p: string | undefined) => drawing.boxes.find((b) => b.kind === 'part' && p !== undefined && (b.part.path === p || p.startsWith(`${b.part.path}/`)))?.id ?? ''
    return {
      id: line.id,
      type: 'line',
      source: box(e[0]),
      target: line.ends.length === 2 ? box(e[1]) : linkId(line.link.path),
      data: { line, mark: marks.get(`link:${line.link.path}`), chosen: chosenLine, quiet: isQuiet(line.link) },
      zIndex: chosenLine ? 900 : 500,
      ariaLabel: `${visible(SHAPE[line.link.shape])} ${visible(nameOf(line.link))}`,
      focusable: line.ends.length === 2, // a bus, an air and a service are reached at their node
    }
  })
  return { nodes, edges }
}

function thingOf(box: Box): Thing {
  if (box.kind === 'link') return { kind: 'link', path: box.link.path }
  if (box.kind === 'body') return { kind: 'body', path: box.body.path }
  return { kind: 'part', path: box.part.path }
}

const calm = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches
const WHOLE: FitViewOptions = { padding: { top: '28px', left: '28px', right: '28px', bottom: '66px' }, maxZoom: 1 } // the buttons stand at the bottom
const GRID: [number, number] = [STEP, STEP]
const CARD = 356 // the card lies over the right side of the map

function Flow({ view, findings }: { view: SystemView; findings: readonly Finding[] }) {
  const { opened, chosen, reveal, choose } = useStore()
  const flow = useReactFlow()
  const [far, setFar] = useState(false)
  const [hadBoxes] = useState(view.parts.length > 0) // else the first part of a new project would jump to the middle
  useOnViewportChange({ onChange: ({ zoom }) => { setFar(zoom < 0.56) } })
  const editable = useEditStore((s) => s.editable)
  const apply = useEditStore((s) => s.apply)
  const classes = useEditStore((s) => s.library?.classes)
  const partTypes = useEditStore((s) => s.library?.parts)
  const quiet = useMemo(() => quietClasses(classes ?? []), [classes])

  // A box stays where it was put, at once. When nothing is on its way any more, only what the program answered counts:
  // so a box goes back if its place was refused.
  const idle = useEditStore((s) => !s.running && s.waiting === 0)
  const [puts, setPuts] = useState<readonly Put[]>([])
  const places = JSON.stringify(withPuts(view.layout, idle ? [] : puts)) // equal places, equal text: no new drawing
  const { parts, links, bodies } = view
  const drawing = useMemo(() => draw({ parts, links, bodies, layout: JSON.parse(places) as Layout }, findings, opened, quiet), [parts, links, bodies, places, findings, opened, quiet])
  const marks = useMemo(() => marksOf(findings, opened), [findings, opened])
  const still = useMemo(() => toFlow(drawing, marks, chosen, chosen && boxId(chosen, opened, view), quiet, editable), [drawing, marks, chosen, opened, view, quiet, editable])
  // While a box is on its way, only it and its own lines are drawn again.
  const [held, setHeld] = useState<{ id: string; at: Point } | null>(null)
  const { nodes, edges } = useMemo(() => {
    if (!held) return still
    const lines = carried(drawing, held.id, held.at)
    return {
      nodes: still.nodes.map((n) => (n.id === held.id ? { ...n, position: held.at, zIndex: 2000 } : n)),
      edges: still.edges.map((e) => {
        const points = lines.get(e.id)
        return points && e.data ? { ...e, data: { ...e.data, line: { ...e.data.line, points } } } : e
      }),
    }
  }, [still, held, drawing])

  /** Puts a box somewhere: at once on the screen, and as one request to the program, together with `first`. */
  const put = useCallback((box: Put, first: Operation[] = []) => {
    const waiting = idle ? [] : puts
    const layout = withPuts(view.layout, waiting)
    const all = toStore(drawing, layout, box)
    setPuts([...waiting, ...all])
    apply([...first, placeOperation(all)] as Operation[])
  }, [idle, puts, view.layout, drawing, apply])

  /** A new part. `at`: its middle, where it was dropped; null: beside the chosen part, or in the middle of the map. */
  const addPart = useCallback((type: string, at: Point | null) => {
    const found = partTypes?.find((t) => t.type === type)
    if (!found || !useEditStore.getState().editable) return
    const size = sizeOf(found)
    const waiting = idle ? [] : puts
    const path = nameFor(type, view, waiting.map((p) => p.path))
    let [middle, body] = [at, at && bodyAt(drawing, at)]
    if (!middle) {
      const { chosen: thing, opened: now } = useStore.getState()
      const id = thing && boxId(thing, now, view)
      const beside = drawing.boxes.find((b) => b.id === id)
      if (beside && beside.kind !== 'body') {
        middle = { x: beside.x + beside.w + 40 + size.w / 2, y: beside.y + size.h / 2 }
        if (beside.kind !== 'link' && beside.part.inside === null) body = beside.part.body
      } else {
        const pane = document.querySelector('.react-flow')?.getBoundingClientRect()
        middle = pane ? flow.screenToFlowPosition({ x: pane.x + pane.width / 2, y: pane.y + pane.height / 2 }) : { x: 0, y: 0 }
      }
      const taken = [...drawing.boxes.filter((b) => b.kind !== 'body'), ...waiting.map((p) => ({ ...p, w: size.w, h: size.h }))]
      const free = freeSpot(size, middle, taken)
      middle = { x: free.x + size.w / 2, y: free.y + size.h / 2 }
    }
    put({ kind: 'part', path, x: middle.x - size.w / 2, y: middle.y - size.h / 2 }, [{ 'add-part': { type, name: path, ...(body === null ? {} : { body }) } }])
  }, [partTypes, idle, puts, view, drawing, flow, put])
  useEffect(() => {
    useDrawStore.setState({ add: (type) => { addPart(type, null) } })
    return () => { useDrawStore.setState({ add: null }) }
  }, [addPart])

  useEffect(() => {
    if (reveal === 0) return
    const { chosen: thing, opened: now } = useStore.getState()
    if (!thing) return
    const id = boxId(thing, now, view)
    const box = drawing.boxes.find((b) => b.id === id)
    const points = drawing.lines.filter((l) => thing.kind === 'link' && l.link.path === thing.path).flatMap((l) => l.points)
    const rects = [...(box ? [box] : []), ...points.map((p) => ({ ...p, w: 0, h: 0 }))]
    if (rects.length === 0) return
    const x = Math.min(...rects.map((r) => r.x))
    const y = Math.min(...rects.map((r) => r.y))
    const [w, h] = [Math.max(...rects.map((r) => r.x + r.w)) - x, Math.max(...rects.map((r) => r.y + r.h)) - y]
    const pane = document.querySelector('.react-flow')?.getBoundingClientRect()
    if (!pane) return
    const room = { w: pane.width - CARD - 60, h: pane.height - 80 }
    const zoom = Math.min(1.1, Math.max(0.3, Math.min(room.w / w, room.h / h, Math.max(0.85, flow.getZoom()))))
    void flow.setViewport({ x: 30 + room.w / 2 - (x + w / 2) * zoom, y: pane.height / 2 - (y + h / 2) * zoom, zoom }, { duration: calm() ? 0 : 350 })
    // Only when a finding is shown, not when something is opened by hand.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reveal])

  // React Flow draws every box and line again when it gets a new function, so while a box is dragged these stay the same.
  const handlers = useMemo(() => ({
    onNodesChange: (changes) => {
      for (const c of changes) if (c.type === 'position' && c.dragging && c.position) setHeld({ id: c.id, at: c.position })
    },
    onNodeDragStop: (_, n) => {
      const { box } = n.data
      setHeld(null)
      if ((box.kind !== 'part' && box.kind !== 'link') || (n.position.x === box.x && n.position.y === box.y)) return
      put({ kind: box.kind, path: box.kind === 'part' ? box.part.path : box.link.path, ...n.position })
    },
    onNodeClick: (_, n) => { choose(thingOf(n.data.box)) },
    onEdgeClick: (_, e) => { if (e.data) choose({ kind: 'link', path: e.data.line.link.path }) },
    onPaneClick: () => { choose(null) },
  } satisfies Partial<ReactFlowProps<Node<Data<Box>>, Edge<LineData>>>), [put, choose])

  return (
    <ReactFlow
      {...handlers}
      className={far ? 'far' : ''}
      nodes={nodes}
      edges={edges}
      nodeTypes={nodeTypes}
      edgeTypes={edgeTypes}
      nodesDraggable={false}
      snapToGrid
      snapGrid={GRID}
      nodeDragThreshold={4}
      disableKeyboardA11y
      onDragOver={(e) => { if (editable && e.dataTransfer.types.includes(PART_TYPE)) e.preventDefault() }}
      onDrop={(e) => {
        const type = e.dataTransfer.getData(PART_TYPE)
        if (type) addPart(type, flow.screenToFlowPosition({ x: e.clientX, y: e.clientY }))
      }}
      nodesConnectable={false}
      elementsSelectable
      selectionKeyCode={null}
      multiSelectionKeyCode={null}
      deleteKeyCode={null}
      onlyRenderVisibleElements={drawing.boxes.length > 80}
      minZoom={0.04}
      maxZoom={2}
      fitView={hadBoxes}
      fitViewOptions={WHOLE}
      onKeyDown={(e) => {
        // A box or cable that has the focus: Enter chooses it, C opens the list "Connect to…".
        const connects = e.key === 'c' && !e.ctrlKey && !e.metaKey && !e.altKey && editable
        if (e.key !== 'Enter' && !connects) return
        const at = document.activeElement?.closest('.react-flow__node, .react-flow__edge')
        if (at !== document.activeElement) return
        const id = at?.getAttribute('data-id')
        const box = drawing.boxes.find((b) => b.id === id)
        const line = drawing.lines.find((l) => l.id === id)
        if (connects) {
          if (box?.kind === 'part') useDrawStore.getState().openList(box.part.path)
        } else if (box) choose(thingOf(box))
        else if (line) choose({ kind: 'link', path: line.link.path })
      }}
    >
      <Background variant={BackgroundVariant.Dots} gap={24} size={1.4} />
      <Tools placed={view.layout.parts.length + view.layout.links.length > 0} />
    </ReactFlow>
  )
}

function Tools({ placed }: { placed: boolean }) {
  const editable = useEditStore((s) => s.editable)
  const apply = useEditStore((s) => s.apply)
  const chosen = useStore((s) => s.chosen)
  const said = useDrawStore((s) => s.said)
  const canConnect = chosen?.kind === 'port' || chosen?.kind === 'part'
  const flow = useReactFlow()
  const [legend, setLegend] = useState(false)
  const time = () => ({ duration: calm() ? 0 : 200 })
  return (
    <div className="tools">
      {legend && <Legend />}
      <p className="said" role="status">
        {said !== null && (
          <>
            <Sign verdict="no" /> <span><strong>Not joined.</strong> {visible(said)}</span>
            <button type="button" className="button" onClick={() => { useDrawStore.setState({ said: null }) }}>Close</button>
          </>
        )}
      </p>
      <button type="button" aria-label="Zoom out" title="Zoom out" onClick={() => void flow.zoomOut(time())}>−</button>
      <button type="button" aria-label="Zoom in" title="Zoom in" onClick={() => void flow.zoomIn(time())}>+</button>
      <button type="button" onClick={() => void flow.fitView({ ...WHOLE, ...time() })}>Show everything</button>
      {editable && (
        <>
          <button type="button" disabled={!canConnect} title={canConnect ? 'Join a port of the chosen part, from a list (C)' : 'Choose a part or a port first'} onClick={() => { if (canConnect) useDrawStore.getState().openList(chosen.path) }}>Connect to…</button>
          <button type="button" disabled={!placed} title={placed ? 'Forget where the boxes were put, and arrange them again' : 'The app has arranged all boxes'} onClick={() => { apply([{ place: { forget: true } }]) }}>Arrange again</button>
        </>
      )}
      <button type="button" aria-expanded={legend} onClick={() => { setLegend(!legend) }}>How to read the map</button>
    </div>
  )
}

function Legend() {
  const classes = useEditStore((s) => s.library?.classes)
  const line = (cls: string, words: string) => (
    <li key={words}>
      <svg viewBox="0 0 44 10" aria-hidden="true"><path className={`wire ${cls}`} d="M1 5h42" /></svg>
      {visible(words)}
    </li>
  )
  return (
    <div className="legend" role="region" aria-label="How to read the map">
      <ul>
        {line('cable', 'Cable, from port to port')}
        {line('bus', 'Bus: many ports on the same wires')}
        {(classes ?? []).filter((c) => c.line === 'quiet').map((c) => line('cable quiet-line', c.name))}
        {line('air', 'Shared air: radios that can hear each other')}
        {line('service', 'Service: somebody else’s network')}
      </ul>
      <ul>
        <li><i className="sample" />Part, with its ports</li>
        <li><i className="sample assembly" />Group of parts that can be opened</li>
        <li><i className="sample unknown" />Part that nobody has described yet</li>
        <li><i className="sample body" />Body: something that moves or stands in the world</li>
      </ul>
      <p>The steps at the foot of a part show how much of it is modelled: <Meter lowest="none" highest="none" /> nothing, <Meter lowest="placeholder" highest="placeholder" /> placeholder, <Meter lowest="traffic" highest="traffic" /> traffic, <Meter lowest="behaviour" highest="behaviour" /> behaviour.</p>
    </div>
  )
}

/**
 * The library says which links are quiet, and that decides where boxes stand. So the first drawing waits for it, or
 * the boxes would jump a moment after the project was opened. It waits no longer when the library cannot be read.
 */
function useLibraryAsked(): boolean {
  const known = useEditStore((s) => s.library !== null || s.message !== null)
  const [ready, setReady] = useState(known)
  if (known && !ready) setReady(true)
  useEffect(() => {
    const late = setTimeout(() => { setReady(true) }, 2000)
    return () => { clearTimeout(late) }
  }, [])
  return ready
}

/** The first drawing of a large project takes seconds, and the window stands still then. So it says so first. */
function useSaidBefore(large: boolean): boolean {
  const [said, setSaid] = useState(!large)
  useEffect(() => {
    if (said) return
    const next = setTimeout(() => { setSaid(true) }, 50) // so that the words are on the screen before the work begins
    return () => { clearTimeout(next) }
  }, [said])
  return said
}

export function MapView(props: { view: SystemView; findings: readonly Finding[] }) {
  const asked = useLibraryAsked()
  const said = useSaidBefore(isLarge(props.view))
  const ready = asked && said
  const list = useDrawStore((s) => s.list)
  if (!ready) return isLarge(props.view) ? <p className="drawing-large" role="status">Drawing {props.view.parts.length} parts. This takes some seconds…</p> : null
  return (
    <ReactFlowProvider>
      <Flow {...props} />
      <Pulling />
      {list !== null && <ConnectList key={list.path} view={props.view} {...list} />}
    </ReactFlowProvider>
  )
}
