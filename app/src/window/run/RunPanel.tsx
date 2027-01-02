import { useEffect, useMemo, useRef } from 'react'
import { Faults } from '../faults/Faults'
import { useStore } from '../store'
import { notShown, useRun } from './run-store'
import { rowsOf, type Arrival, type Row } from './traffic'
import { LIFE, moment, sign, valueText } from './words'
import { visible } from '../../map/visible'

const count = (n: number, one: string, many = `${one}s`) => visible(`${n.toLocaleString('en')} ${n === 1 ? one : many}`)

const Way = ({ row }: { row: Extract<Row, { arrivals: Arrival[] }> }) => (
  <td>{visible(row.from)}{row.arrivals.map((a) => <span key={a.to}> → {visible(a.to)}</span>)}</td>
)

/** Neighbours with the same fate are one piece of text. */
function Bytes({ row, write, between }: { row: Extract<Row, { kind: 'sent' }>; write: (byte: number) => string; between: string }) {
  const parts: { lost: boolean; text: string }[] = []
  row.bytes.forEach((b, i) => {
    const lost = row.lost.has(i)
    const last = parts.at(-1)
    if (last?.lost === lost) last.text += between + write(b)
    else parts.push({ lost, text: (i > 0 ? between : '') + write(b) })
  })
  return parts.map((p, i) => (p.lost ? <del key={i} title="Lost on the way">{visible(p.text)}</del> : <span key={i}>{visible(p.text)}</span>))
}

/** An item that is not bytes: the name of its kind, and all that it holds. */
function Item({ row }: { row: Extract<Row, { kind: 'item' }> }) {
  return (
    <>
      <strong>{visible(row.what)}</strong>
      <dl className="item-values">
        {row.fields.map((f) => <div key={f.name}>{f.name !== '' && <dt>{visible(f.name)}</dt>}<dd>{visible(f.value)}</dd></div>)}
      </dl>
    </>
  )
}

/** An item that is not bytes arrives as a whole, or it is lost as a whole. */
function fateOfItem(a: Arrival, now: number) {
  return a.open === 0 && a.lost > 0 ? `lost, it would have arrived ${moment(a.last_ns)}` : fate(a, now)
}

function fate(a: Arrival, now: number) {
  const lost = a.lost > 0 ? `, ${count(a.lost, 'byte')} lost` : ''
  if (a.open === 0) return `arrived ${moment(a.last_ns)}${lost}`
  return a.last_ns > now ? `on the way, expected ${moment(a.last_ns)}${lost}` : `no arrival seen yet${lost}`
}

function Traffic() {
  const { link, entries, trafficProblem, state } = useRun()
  const rows = useMemo(() => rowsOf(entries), [entries])
  const list = useRef<HTMLDivElement>(null)
  const atEnd = useRef(true)
  useEffect(() => {
    // The newest is in sight, unless the person has moved up to read.
    if (atEnd.current && list.current) list.current.scrollTop = list.current.scrollHeight
  }, [rows])
  if (link === null)
    return (
      <section className="traffic" aria-label="Traffic">
        <h2>Traffic</h2>
        <p className="hint">Choose a cable or another link on the map to see what travels on it.</p>
      </section>
    )
  const missing = notShown(entries)
  const counters = state?.links[link]
  const now = state?.time_ns ?? 0
  return (
    <section className="traffic" aria-label="Traffic">
      <h2>
        Traffic of {visible(link)}
        {counters && (
          <small data-testid="counters">
            {counters.sent.toLocaleString('en')} sent, {counters.delivered.toLocaleString('en')} arrived, {counters.lost.toLocaleString('en')} lost, {counters.in_flight.toLocaleString('en')} on the way
          </small>
        )}
      </h2>
      <p className="hint">Only what was sent and what arrived is listed. A full queue, something dropped, or a link that went down shows in the numbers above and on the map.</p>
      {trafficProblem !== null && <p role="alert">{visible(trafficProblem)}</p>}
      {missing > 0 && (
        <p className="missing">
          <strong data-testid="missing">{count(missing, 'record is', 'records are')} not shown here.</strong> They came too fast or are too old. The recording holds all of them.
        </p>
      )}
      <div ref={list} className="rows" tabIndex={0} role="region" aria-label={`Records of ${visible(link)}`} onScroll={(e) => { const t = e.currentTarget; atEnd.current = t.scrollHeight - t.scrollTop - t.clientHeight < 24 }}>
        {rows.length === 0 && trafficProblem === null ? (
          <p className="hint">Nothing has been sent yet.</p>
        ) : (
          <table>
            <thead>
              <tr><th scope="col">Sent at</th><th scope="col">From, to</th><th scope="col">Text</th><th scope="col">Hex</th><th scope="col">What became of it</th></tr>
            </thead>
            <tbody>
              {rows.map((r) =>
                r.kind === 'gap' ? (
                  <tr key={r.key} className="gap"><td colSpan={5}>{count(r.count, 'record')} left out here</td></tr>
                ) : r.kind === 'arrived' ? (
                  <tr key={r.key} data-row="arrived"><td /><td>→ {visible(r.to)}</td><td colSpan={2} className="hint">what was sent is not shown</td><td>{r.lost > 0 ? `${r.lost} lost, due ` : 'arrived '}{moment(r.time_ns)}</td></tr>
                ) : r.kind === 'item' ? (
                  <tr key={r.key} data-row="item" data-from={r.from}>
                    <td>{moment(r.time_ns)}</td>
                    <Way row={r} />
                    <td colSpan={2}><Item row={r} /></td>
                    <td>{r.arrivals.map((a) => <div key={a.to}>{r.arrivals.length > 1 && `${visible(a.to)}: `}{visible(fateOfItem(a, now))}</div>)}</td>
                  </tr>
                ) : (
                  <tr key={r.key} data-row="sent" data-from={r.from}>
                    <td>{moment(r.time_ns)}</td>
                    <Way row={r} />
                    <td className="text"><Bytes row={r} write={sign} between="" /></td>
                    <td className="hex"><Bytes row={r} write={(b) => b.toString(16).padStart(2, '0')} between=" " /></td>
                    <td>{r.arrivals.map((a) => <div key={a.to}>{r.arrivals.length > 1 && `${visible(a.to)}: `}{visible(fate(a, now))}</div>)}</td>
                  </tr>
                ),
              )}
            </tbody>
          </table>
        )}
      </div>
    </section>
  )
}

function Parts() {
  const { state, lives, texts, textsLeftOut } = useRun()
  const choose = useStore((s) => s.choose)
  const outputs = Object.entries(state?.outputs ?? {}).filter(([, values]) => Object.keys(values).length > 0)
  const name = (part: string) => <button type="button" className="go" onClick={() => { choose({ kind: 'part', path: part }) }}>{visible(part)}</button>
  return (
    <section className="parts" aria-label="Parts">
      {lives.length > 0 && (
        <div className="lives" role="alert">
          <h2>{count(lives.length, 'part is', 'parts are')} gone</h2>
          {lives.map((l, i) => (
            <p key={i} data-life={l.part}>
              {name(l.part)} {LIFE[l.what]} at {moment(l.time_ns)}{l.kind !== undefined && ` (${visible(l.kind)})`}
              {l.text !== '' && <span className="said">{visible(l.text)}</span>}
            </p>
          ))}
        </div>
      )}
      <h2>What the parts report</h2>
      {outputs.length === 0 && <p className="hint">Nothing yet.</p>}
      {outputs.map(([part, values]) => (
        <div key={part} data-outputs={part}>
          <h3>{name(part)}</h3>
          <dl className="values">
            {Object.entries(values).map(([k, v]) => <div key={k}><dt>{visible(k)}</dt><dd>{visible(valueText(v))}</dd></div>)}
          </dl>
        </div>
      ))}
      {(texts.length > 0 || textsLeftOut > 0) && (
        <>
          <h2>What the parts printed</h2>
          {textsLeftOut > 0 && <p className="missing">{count(textsLeftOut, 'text')} left out before these.</p>}
          {texts.map((t, i) => <p key={i} data-text={t.part}><small>{moment(t.time_ns)}</small> {visible(t.part)}: <span className="said">{visible(t.text)}</span></p>)}
        </>
      )}
    </section>
  )
}

/** Under the map, from the first run on: the traffic of the chosen link, and what the parts say. */
export function RunPanel() {
  const { problem, dismiss } = useRun()
  const hasPanel = useRun((s) => s.engine !== 'none' || s.state !== null)
  return (
    <>
      {problem !== null && (
        <div className="run-problem" role="alert">
          <p>{visible(problem)}</p>
          <button type="button" className="button" onClick={dismiss}>Close</button>
        </div>
      )}
      {hasPanel && (
        <div className="run-panel">
          <Traffic />
          <Faults />
          <Parts />
        </div>
      )}
    </>
  )
}
