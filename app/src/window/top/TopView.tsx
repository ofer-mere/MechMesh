import { memo, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { isOnMap } from '../../map/things'
import { visible } from '../../map/visible'
import type { Place } from '../../shared/control.gen'
import type { SystemView } from '../../shared/system-view.gen'
import { useRun } from '../run/run-store'
import { useStore } from '../store'
import { boundsOf, canDraw, fit, gridLines, grown, lengthWords, roundLength, toScreen, zoomed, type Bounds, type Camera, type Room } from './plane'
import { useMoves } from './ViewSwitch'

/** With more bodies than this, names would cover each other. Then only the chosen one has its name; all stand in the list. */
const NAMES = 60

const metres = (n: number) => visible(Math.abs(n) < 1e9 ? n.toFixed(2) : n.toExponential(3))

/** One path, drawn once. `origin`: places are written from there, so that large numbers stay exact. */
const Path = memo(function Path({ places, origin }: { places: readonly Place[]; origin: { x: number; y: number } }) {
  return <polyline className="path" vectorEffect="non-scaling-stroke" points={places.filter(canDraw).map(([x, y]) => `${x - origin.x},${y - origin.y}`).join(' ')} />
})

const BodyRow = memo(function BodyRow({ name, x, y, up, yaw, chosen, choose }: { name: string; x: number; y: number; up: number; yaw: number; chosen: boolean; choose: (name: string) => void }) {
  return (
    <tr data-body-row={name} className={chosen ? 'chosen' : ''}>
      <th scope="row"><button type="button" className="go" onClick={() => { choose(name) }}>{visible(name)}</button></th>
      <td>{metres(x)}</td><td>{metres(y)}</td><td>{metres(up)}</td><td>{yaw.toFixed(0)}°</td>
    </tr>
  )
})

/** The bodies seen from above, and their written paths. Every place comes from the engine; here it is only drawn. */
export function TopView({ view }: { view: SystemView }) {
  const bodies = useRun((s) => s.state?.bodies)
  const run = useRun((s) => s.run)
  const moves = useMoves()
  const chosen = useStore((s) => (s.chosen?.kind === 'body' ? s.chosen.path : null))
  const pane = useRef<HTMLDivElement>(null)
  const [room, setRoom] = useState<Room | null>(null)
  /** Where the person looks. null: everything, fitted to the window. */
  const [mine, setMine] = useState<Camera | null>(null)
  useLayoutEffect(() => {
    const { current } = pane
    if (!current) return
    const look = new ResizeObserver(() => { setRoom({ w: current.clientWidth, h: current.clientHeight }) })
    look.observe(current)
    return () => { look.disconnect() }
  }, [])

  const ofPaths = useMemo(() => (moves ? boundsOf(Object.values(moves.paths).flat()) : null), [moves])
  const origin = useMemo(() => (ofPaths ? { x: (ofPaths.west + ofPaths.east) / 2, y: (ofPaths.south + ofPaths.north) / 2 } : { x: 0, y: 0 }), [ofPaths])
  const all = Object.entries(bodies ?? {})
  // What was in the picture stays in it, for as long as the same run is shown.
  const [seen, setSeen] = useState<{ run: number | null; bounds: Bounds | null }>({ run, bounds: ofPaths })
  // The paths can come after the first places.
  const bounds = grown(grown(seen.run === run ? seen.bounds : null, ofPaths), boundsOf(all.map(([, p]) => p)))
  if (bounds !== seen.bounds || seen.run !== run) setSeen({ run, bounds })

  const camera = room && (mine ?? fit(bounds, room))
  const choose = useMemo(() => (name: string) => {
    const thing = { kind: 'body', path: name } as const
    if (isOnMap(view, thing)) useStore.getState().choose(thing)
  }, [view])
  const change = (to: (c: Camera) => Camera) => { if (camera) setMine(to(camera)) }
  const move = (x: number, y: number) => { change((c) => ({ ...c, x: c.x + x / c.scale, y: c.y + y / c.scale })) }
  const keys: Record<string, () => void> = {
    ArrowLeft: () => { move(-60, 0) },
    ArrowRight: () => { move(60, 0) },
    ArrowUp: () => { move(0, 60) },
    ArrowDown: () => { move(0, -60) },
    '+': () => { change((c) => zoomed(c, 1.25)) },
    '=': () => { change((c) => zoomed(c, 1.25)) },
    '-': () => { change((c) => zoomed(c, 0.8)) },
    '0': () => { setMine(null) },
  }
  const tooFar = all.filter(([, p]) => !canDraw(p)).length
  const step = camera && roundLength(camera.scale, 140)

  return (
    <div className="view-page top-view" aria-label="Top view" role="region">
      <div className="bodies">
        <h2>Bodies</h2>
        {all.length === 0 ? (
          <p className="hint">{bodies ? 'This project has no bodies.' : 'The engine tells no places: the project has no bodies, or the run has not begun.'}</p>
        ) : (
          <table>
            <thead><tr><th scope="col">Name</th><th scope="col" title="Metres to the east">East</th><th scope="col" title="Metres to the north">North</th><th scope="col" title="Metres up">Up</th><th scope="col" title="Where its front points: 0° is east, 90° is north">Turned</th></tr></thead>
            <tbody>{all.map(([name, [x, y, up, yaw]]) => <BodyRow key={name} name={name} x={x} y={y} up={up} yaw={yaw} chosen={chosen === name} choose={choose} />)}</tbody>
          </table>
        )}
        {all.length > 0 && <p className="hint">In metres. Turned: 0° is east, 90° is north.</p>}
        {tooFar > 0 && <p className="missing"><strong>{tooFar} {tooFar === 1 ? 'body is' : 'bodies are'} too far away to be drawn.</strong></p>}
        {all.length > NAMES && <p className="hint">With so many bodies the picture shows a name only for the chosen one.</p>}
      </div>
      <div
        ref={pane}
        className="plane"
        tabIndex={0}
        role="group"
        aria-label="Picture from above. Arrow keys move it, plus and minus change its size, 0 shows everything"
        onKeyDown={(e) => {
          const act = e.ctrlKey || e.metaKey || e.altKey || e.target !== e.currentTarget ? undefined : keys[e.key]
          if (!act) return
          e.preventDefault()
          act()
        }}
        onWheel={(e) => {
          const at = e.currentTarget.getBoundingClientRect()
          const by = Math.exp(-e.deltaY / 500)
          if (!room) return
          // The point under the mouse stays where it is.
          const [dx, dy] = [e.clientX - at.x - room.w / 2, room.h / 2 - (e.clientY - at.y)]
          change((c) => {
            const next = zoomed(c, by)
            return { ...next, x: c.x + dx / c.scale - dx / next.scale, y: c.y + dy / c.scale - dy / next.scale }
          })
        }}
        onPointerDown={(e) => { if (e.button === 0 && !(e.target instanceof Element && e.target.closest('.body-mark, button'))) e.currentTarget.setPointerCapture(e.pointerId) }}
        onPointerMove={(e) => { if (e.currentTarget.hasPointerCapture(e.pointerId)) move(-e.movementX, e.movementY) }}
      >
        {room && camera && step !== null && (
          <svg width={room.w} height={room.h} aria-hidden="true" data-scale={camera.scale}>
            <g className="grid">
              {gridLines(camera.x, room.w, camera.scale, step).map((x) => { const at = toScreen([x, 0, 0, 0], camera, room).x; return <line key={`x${x}`} x1={at} x2={at} y1={0} y2={room.h} /> })}
              {gridLines(camera.y, room.h, camera.scale, step).map((y) => { const at = toScreen([0, y, 0, 0], camera, room).y; return <line key={`y${y}`} y1={at} y2={at} x1={0} x2={room.w} /> })}
            </g>
            {moves && (
              <g transform={`translate(${room.w / 2 + (origin.x - camera.x) * camera.scale} ${room.h / 2 - (origin.y - camera.y) * camera.scale}) scale(${camera.scale} ${-camera.scale})`}>
                {Object.entries(moves.paths).map(([name, places]) => <Path key={name} places={places} origin={origin} />)}
              </g>
            )}
            {all.filter(([, p]) => canDraw(p)).map(([name, p]) => {
              const at = toScreen(p, camera, room)
              if (at.x < -60 || at.y < -60 || at.x > room.w + 60 || at.y > room.h + 60) return null
              const isChosen = chosen === name
              return (
                <g key={name} className={`body-mark${isChosen ? ' chosen' : ''}`} data-body-mark={name} transform={`translate(${at.x} ${at.y})`} onClick={() => { choose(name) }}>
                  <title>{visible(name)}</title>
                  <circle r={11} />
                  <path d="M13 0 -7 8 -3 0 -7 -8z" transform={`rotate(${-p[3]})`} />
                  {(isChosen || all.length <= NAMES) && <text x={15} y={-9}>{visible(name)}</text>}
                </g>
              )
            })}
          </svg>
        )}
        {camera && step !== null && (
          <>
            <p className="north" aria-hidden="true">↑ north</p>
            <p className="scale" data-testid="scale"><i style={{ width: step * camera.scale }} />{visible(lengthWords(step))}</p>
          </>
        )}
        <div className="tools">
          <button type="button" aria-label="Zoom out" title="Zoom out (-)" onClick={() => { change((c) => zoomed(c, 0.8)) }}>−</button>
          <button type="button" aria-label="Zoom in" title="Zoom in (+)" onClick={() => { change((c) => zoomed(c, 1.25)) }}>+</button>
          <button type="button" disabled={mine === null} title="All bodies and paths, and it stays fitted (0)" onClick={() => { setMine(null) }}>Show everything</button>
        </div>
      </div>
    </div>
  )
}
