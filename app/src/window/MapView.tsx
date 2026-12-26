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
  type Node,
  type NodeProps,
} from '@xyflow/react'
import { memo, useEffect, useMemo, useState } from 'react'
import { bodyId, draw, hiddenBy, linkId, linkHasNode, partId, type AssemblyFrame, type BodyFrame, type Box, type Drawing, type Line, type LinkBox, type PartBox } from '../map/drawing'
import type { Point } from '../map/geometry'
import type { Thing } from '../map/things'
import { kindOf, motionWords, nameOf, portHint, realismWords, SHAPE, worst, type Level } from '../map/words'
import type { Finding } from '../shared/findings.gen'
import type { Link, SystemView } from '../shared/system-view.gen'
import { Mark, Meter } from './Mark'
import { partOfPort, useStore } from './store'

type Marks = ReadonlyMap<string, { level: Level; count: number }>
interface Data<B extends Box> extends Record<string, unknown> {
  box: B
  marks: Marks
  chosen: string | null
}
type LineData = { line: Line; mark: { level: Level; count: number } | undefined; chosen: boolean } & Record<string, unknown>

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
  return (
    <div className={`part ${part.kind}${chosen === box.id ? ' chosen' : ''}`} data-part={part.path}>
      <Hidden />
      <div className="head">
        <div className="names">
          <strong title={part.path}>{nameOf(part)}</strong>
          <span title={part.type}>{kindOf(part)}</span>
        </div>
        {mark && <Mark {...mark} />}
      </div>
      <ul>
        {rows.map((p) => {
          const id = `port:${part.path}.${p.name}`
          const m = marks.get(id)
          return (
            <li
              key={p.name}
              className={chosen === id ? 'chosen' : ''}
              data-port={`${part.path}.${p.name}`}
              onClick={(e) => {
                e.stopPropagation()
                choose({ kind: 'port', path: `${part.path}.${p.name}` })
              }}
            >
              <span className="port">{p.name}</span>
              {m ? <Mark {...m} /> : null}
              <span className="hint" title={p.type}>{portHint(p)}</span>
            </li>
          )
        })}
      </ul>
      {canFold && (
        <button type="button" className="more nodrag" onClick={(e) => { e.stopPropagation(); togglePorts(part.path) }}>
          {folded.length > 0 ? `Show ${folded.length} unused ports` : 'Hide unused ports'}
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
              {words.model}
              {words.checked && <span className="checked">, {words.checked}</span>}
            </span>
          </span>
        )}
      </div>
    </div>
  )
})

const LinkNode = memo(function LinkNode({ data: { box, marks, chosen } }: NodeProps<Node<Data<LinkBox>>>) {
  const { link } = box
  const mark = marks.get(box.id)
  return (
    <div className={`hub ${link.shape} ${link.class === 'power' ? 'power' : ''}${chosen === box.id ? ' chosen' : ''}`} data-link={link.path} title={link.type}>
      <Hidden />
      <strong>{nameOf(link)}</strong>
      <span>{link.type_name ?? SHAPE[link.shape]}</span>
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
        <strong>{nameOf(box.part)}</strong>
        <span>{kindOf(box.part)}</span>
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
        <strong>{nameOf({ path: body.path, label: null })}</strong>
        <span>
          {motionWords(body)}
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

const LineEdge = memo(function LineEdge({ data }: EdgeProps<Edge<LineData>>) {
  if (!data) return null
  const { line, mark, chosen } = data
  const { link } = line
  const bad = !line.fits || mark?.level === 'error'
  const spot = labelSpot(line.points)
  const cable = !linkHasNode(link)
  return (
    <g data-line={line.id} data-of={link.path}>
      <BaseEdge path={rounded(line.points)} interactionWidth={14} className={`wire ${link.shape} ${link.class === 'power' ? 'power' : ''}${bad ? ' bad' : ''}${chosen ? ' chosen' : ''}`} />
      {(cable || line.side !== null || !line.fits) && (
        <EdgeLabelRenderer>
          <div
            className={`wire-label${cable && !mark && line.fits ? ' quiet' : ''}${chosen ? ' chosen' : ''}`}
            data-label={line.id}
            style={{ transform: `translate(-50%, -50%) translate(${spot.x}px, ${spot.y}px)` }}
            onClick={(e) => { e.stopPropagation(); useStore.getState().choose({ kind: 'link', path: link.path }) }}
          >
            {cable && mark && <Mark {...mark} />}
            {line.side ?? (cable ? nameOf(link) : '')}
            {!line.fits && <em>does not fit</em>}
          </div>
        </EdgeLabelRenderer>
      )}
    </g>
  )
})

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

function toFlow(drawing: Drawing, marks: Marks, chosen: Thing | null, chosenBox: string | null) {
  const now = chosen ? key(chosen) : null
  const nodes: Node<Data<Box>>[] = drawing.boxes.map((box, i) => ({
    id: box.id,
    type: box.kind,
    position: { x: box.x, y: box.y },
    width: box.w,
    height: box.h,
    zIndex: box.kind === 'part' || box.kind === 'link' ? 1000 : i - drawing.boxes.length,
    // Only what changes for this box, so that the others are not drawn again.
    data: { box, marks, chosen: chosenBox === box.id ? (chosen?.kind === 'port' && now?.startsWith(`port:${box.id.slice(5)}.`) ? now : box.id) : null },
    ariaLabel: box.kind === 'part' || box.kind === 'assembly' ? `Part ${nameOf(box.part)}` : box.kind === 'link' ? `${SHAPE[box.link.shape]} ${nameOf(box.link)}` : `Body ${box.body.path}`,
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
      data: { line, mark: marks.get(`link:${line.link.path}`), chosen: chosenLine },
      zIndex: chosenLine ? 900 : 500,
      ariaLabel: `${SHAPE[line.link.shape]} ${nameOf(line.link)}`,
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
const CARD = 356 // the card lies over the right side of the map

function Flow({ view, findings }: { view: SystemView; findings: readonly Finding[] }) {
  const { opened, chosen, reveal, choose } = useStore()
  const flow = useReactFlow()
  const [far, setFar] = useState(false)
  useOnViewportChange({ onChange: ({ zoom }) => { setFar(zoom < 0.56) } })
  const drawing = useMemo(() => draw(view, findings, opened), [view, findings, opened])
  const marks = useMemo(() => marksOf(findings, opened), [findings, opened])
  const { nodes, edges } = useMemo(() => toFlow(drawing, marks, chosen, chosen && boxId(chosen, opened, view)), [drawing, marks, chosen, opened, view])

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

  return (
    <ReactFlow
      className={far ? 'far' : ''}
      nodes={nodes}
      edges={edges}
      nodeTypes={nodeTypes}
      edgeTypes={edgeTypes}
      nodesDraggable={false}
      nodesConnectable={false}
      elementsSelectable
      selectionKeyCode={null}
      multiSelectionKeyCode={null}
      deleteKeyCode={null}
      onlyRenderVisibleElements={drawing.boxes.length > 80}
      minZoom={0.04}
      maxZoom={2}
      fitView
      fitViewOptions={WHOLE}
      onNodeClick={(_, n) => { choose(thingOf((n.data).box)) }}
      onEdgeClick={(_, e) => { if (e.data) choose({ kind: 'link', path: (e.data).line.link.path }) }}
      onPaneClick={() => { choose(null) }}
      onKeyDown={(e) => {
        // A box or cable that has the focus: Enter chooses it.
        if (e.key !== 'Enter') return
        const at = document.activeElement?.closest('.react-flow__node, .react-flow__edge')
        if (at !== document.activeElement) return
        const id = at?.getAttribute('data-id')
        const box = drawing.boxes.find((b) => b.id === id)
        const line = drawing.lines.find((l) => l.id === id)
        if (box) choose(thingOf(box))
        else if (line) choose({ kind: 'link', path: line.link.path })
      }}
    >
      <Background variant={BackgroundVariant.Dots} gap={24} size={1.4} />
      <Tools />
    </ReactFlow>
  )
}

function Tools() {
  const flow = useReactFlow()
  const [legend, setLegend] = useState(false)
  const time = () => ({ duration: calm() ? 0 : 200 })
  return (
    <div className="tools">
      {legend && <Legend />}
      <button type="button" aria-label="Zoom out" title="Zoom out" onClick={() => void flow.zoomOut(time())}>−</button>
      <button type="button" aria-label="Zoom in" title="Zoom in" onClick={() => void flow.zoomIn(time())}>+</button>
      <button type="button" onClick={() => void flow.fitView({ ...WHOLE, ...time() })}>Show everything</button>
      <button type="button" aria-expanded={legend} onClick={() => { setLegend(!legend) }}>How to read the map</button>
    </div>
  )
}

function Legend() {
  const line = (cls: string, words: string) => (
    <li>
      <svg viewBox="0 0 44 10" aria-hidden="true"><path className={`wire ${cls}`} d="M1 5h42" /></svg>
      {words}
    </li>
  )
  return (
    <div className="legend" role="region" aria-label="How to read the map">
      <ul>
        {line('cable', 'Cable, from port to port')}
        {line('bus', 'Bus: many ports on the same wires')}
        {line('cable power', 'Power')}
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

export function MapView(props: { view: SystemView; findings: readonly Finding[] }) {
  return (
    <ReactFlowProvider key={props.view.project.file}>
      <Flow {...props} />
    </ReactFlowProvider>
  )
}
