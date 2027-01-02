import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { isOnMap, type Thing } from '../../map/things'
import { visible } from '../../map/visible'
import type { Report } from '../../shared/control.gen'
import type { SystemView } from '../../shared/system-view.gen'
import { BY } from '../faults/Faults'
import { Unseen } from '../panel/Facts'
import { useRun } from '../run/run-store'
import { duration, LIFE, moment, speedWords, valueText } from '../run/words'
import { useStore } from '../store'
import { useShown } from '../top/shown'
import { labelWords, notModelled, writtenWords } from './gather'
import { askForReport, useReport } from './report-store'
import './report.css'

const many = (n: number, one: string, more = `${one}s`) => visible(`${n.toLocaleString('en')} ${n === 1 ? one : more}`)

/** A long list begins short. How many more there are always stands below it. */
function Some<T>({ of, first = 100, children, as: As = 'ul' }: { of: readonly T[]; first?: number; children: (item: T, i: number) => ReactNode; as?: 'ul' | 'tbody' }) {
  const [most, setMost] = useState(first)
  const left = of.length - most
  const button = left > 0 && (
    <button type="button" className="go" onClick={() => { setMost(most + 1000) }}>
      Show {Math.min(1000, left).toLocaleString('en')} more of {left.toLocaleString('en')} that are not shown
    </button>
  )
  return (
    <As>
      {of.slice(0, most).map(children)}
      {button && (As === 'ul' ? <li className="more">{button}</li> : <tr className="more"><td colSpan={9}>{button}</td></tr>)}
    </As>
  )
}

/** A name that leads to its thing on the map, if the map has it. */
function Name({ view, kind, path }: { view: SystemView; kind: Thing['kind']; path: string }) {
  const thing = { kind, path }
  if (!isOnMap(view, thing)) return visible(path)
  return (
    <button type="button" className="go" title="Show it on the map" onClick={() => { useStore.getState().choose(thing); useShown.getState().show('map') }}>
      {visible(path)}
    </button>
  )
}

const RESULT = { passed: '✓ passed', failed: '✕ failed', invalid: '? invalid' } as const

function verdictWords({ verdict, text, reason }: Report): string {
  if (verdict === undefined) return 'Not finished. The recording has no last line, so this run does not count as passed.'
  if (verdict === 'passed') return 'Passed'
  if (verdict === 'stopped') return 'Stopped by you before its end'
  return `Failed: ${text ?? reason ?? 'the report gives no reason'}`
}

/** What a reader must know before believing anything below: it stands at the top. */
function First({ report, view }: { report: Report; view: SystemView }) {
  const missing = useMemo(() => notModelled(report.realism), [report])
  const invalid = report.tests.filter((t) => t.result === 'invalid')
  const { stand_ins, about_paths, not_broken = [], too_late = [] } = report
  return (
    <section className="first" aria-label="What this run does not show">
      <h3>What this run does not show</h3>
      {about_paths !== undefined && <p data-testid="report-about-paths"><strong>{visible(about_paths)}</strong></p>}
      <div data-part-of="stand-ins">
        <h4>Stand-ins</h4>
        {stand_ins.length === 0 ? <p>No computer was replaced by a stand-in.</p> : (
          <>
            <p>{stand_ins.length === 1 ? 'This computer' : 'These computers'} did not run your programs, but a written list:</p>
            <Some of={stand_ins}>{(s) => <li key={s}><Name view={view} kind="part" path={s} /></li>}</Some>
          </>
        )}
      </div>
      <div data-part-of="invalid">
        <h4>Invalid tests</h4>
        {invalid.length === 0 ? <p>{report.tests.length === 0 ? 'There were no tests, so nothing was judged.' : 'No test was invalid.'}</p> : (
          <>
            <p>{many(invalid.length, 'test is', 'tests are')} invalid: nobody knows whether {invalid.length === 1 ? 'it' : 'they'} would pass. This does not count as passed.</p>
            <Some of={invalid}>{(t, i) => <li key={i} data-invalid={t.name}><strong>{visible(t.name)}</strong>: {visible(t.text)}</li>}</Some>
          </>
        )}
      </div>
      <div data-part-of="not-modelled">
        <h4>Not modelled</h4>
        {missing.length === 0 ? <p>The labels of the parts and links name nothing that is missing.</p> : (
          <Some of={missing}>
            {({ what, of }) => <li key={what} data-not-modelled={what}><strong>{visible(what)}</strong>: <Names view={view} of={of} /></li>}
          </Some>
        )}
      </div>
      {report.notes.length > 0 && (
        <div data-part-of="notes">
          <h4>What the engine notes about this run</h4>
          <Some of={report.notes}>{(t, i) => <li key={i} className="whole">{visible(t)}</li>}</Some>
        </div>
      )}
      {not_broken.length > 0 && (
        <div data-part-of="not-broken">
          <h4>Links that were not broken</h4>
          <Some of={not_broken}>{(l, i) => <li key={i}><Name view={view} kind="link" path={l.link} />: {visible(l.why)}</li>}</Some>
        </div>
      )}
      {too_late.length > 0 && (
        <div data-part-of="too-late">
          <h4>Events after the end</h4>
          <p>{too_late.length === 1 ? 'The moment of this event lies' : 'The moments of these events lie'} after the end of the run, so nothing of it happened:</p>
          <Some of={too_late}>{(e, i) => <li key={i}>{e.at_ns !== undefined && moment(e.at_ns)} <code>{visible(writtenWords(e.written))}</code></li>}</Some>
        </div>
      )}
    </section>
  )
}

function Names({ view, of }: { view: SystemView; of: { kind: 'part' | 'link'; path: string }[] }) {
  const [all, setAll] = useState(false)
  const shown = all ? of : of.slice(0, 12)
  return (
    <>
      {shown.map((t, i) => <span key={`${t.kind}:${t.path}`}>{i > 0 && ', '}<Name view={view} {...t} /></span>)}
      {shown.length < of.length && <> <button type="button" className="go" onClick={() => { setAll(true) }}>and {(of.length - shown.length).toLocaleString('en')} more</button></>}
    </>
  )
}

function Tests({ tests }: { tests: Report['tests'] }) {
  // What failed comes first. In each group the order is the one of the report.
  const sorted = useMemo(() => (['failed', 'invalid', 'passed'] as const).flatMap((r) => tests.filter((t) => t.result === r)), [tests])
  const count = (r: 'failed' | 'invalid' | 'passed') => visible(tests.filter((t) => t.result === r).length.toLocaleString('en'))
  return (
    <section aria-label="Tests">
      <h3>Tests</h3>
      {tests.length === 0 ? <p>There were no tests.</p> : (
        <>
          <p data-testid="test-counts">{count('failed')} failed, {count('invalid')} invalid, {count('passed')} passed</p>
          <table>
            <thead><tr><th scope="col">Result</th><th scope="col">Test</th><th scope="col">What was wanted and seen</th><th scope="col">First seen</th><th scope="col">Value</th><th scope="col">Looks</th><th scope="col">Needs</th></tr></thead>
            <Some of={sorted} as="tbody">
              {(t, i) => (
                <tr key={i} data-test={t.name} className={t.result}>
                  <td className="result">{visible(RESULT[t.result])}</td>
                  <th scope="row">{visible(t.name)}</th>
                  <td>{visible(t.text)}</td>
                  <td>{t.first_ns !== undefined && moment(t.first_ns)}</td>
                  <td>{t.value && visible(valueText(t.value))}</td>
                  <td>{t.looks.toLocaleString('en')}</td>
                  <td>{visible(t.needs.join(', '))}</td>
                </tr>
              )}
            </Some>
          </table>
        </>
      )}
    </section>
  )
}

/** The events by hand as lines for the project file. They are copied as they are, so a person sees if a sign hides in them. */
function ByHand({ lines }: { lines: readonly string[] }) {
  const box = useRef<HTMLTextAreaElement>(null)
  const [said, setSaid] = useState('')
  if (lines.length === 0) return null
  const text = lines.join('\n')
  return (
    <div className="by-hand">
      <h4>What you did by hand</h4>
      <p>Put these lines under <code>events:</code> of a scenario, and the run comes out the same.</p>
      <textarea ref={box} readOnly aria-label="Events by hand, as lines for the project file" spellCheck={false} rows={Math.min(8, lines.length)} value={text} />
      <Unseen text={text} />
      <p>
        <button
          type="button"
          className="button"
          onClick={() => {
            box.current?.select()
            // The window gives the page no leave for the newer way, and this one works only after a click.
            // eslint-disable-next-line @typescript-eslint/no-deprecated
            setSaid(document.execCommand('copy') ? 'Copied.' : 'It could not be copied. The lines are selected: press Ctrl+C.')
          }}
        >
          Copy these lines
        </button>{' '}
        <span role="status">{visible(said)}</span>
      </p>
    </div>
  )
}

function Events({ report, view }: { report: Report; view: SystemView }) {
  const { events, by_hand, generated } = report
  return (
    <section aria-label="Events">
      <h3>What was changed</h3>
      {generated && (
        <>
          <p>MechMesh made this scenario itself, to break every link:</p>
          <table>
            <thead><tr><th scope="col">Link</th><th scope="col">State</th><th scope="col">From</th><th scope="col">To</th></tr></thead>
            <Some of={generated.stretches} as="tbody">{(s, i) => <tr key={i}><th scope="row"><Name view={view} kind="link" path={s.link} /></th><td>{s.kind}</td><td>{moment(s.from_ns)}</td><td>{moment(s.to_ns)}</td></tr>}</Some>
          </table>
        </>
      )}
      {events.length === 0 ? <p>Nothing was changed in this run.</p> : (
        <table>
          <thead><tr><th scope="col">At</th><th scope="col">By</th><th scope="col">Event</th></tr></thead>
          <Some of={events} as="tbody">{(e) => <tr key={e.number} data-event={e.number}><td>{moment(e.time_ns)}</td><td>{BY[e.by]}</td><td><code>{visible(writtenWords(e.written))}</code></td></tr>}</Some>
        </table>
      )}
      <ByHand lines={by_hand} />
    </section>
  )
}

function Links({ links, view }: { links: Report['links']; view: SystemView }) {
  const all = Object.entries(links)
  if (all.length === 0) return null
  return (
    <section aria-label="Links">
      <h3>Links at the end</h3>
      <table>
        <thead><tr><th scope="col">Link</th><th scope="col">Sent</th><th scope="col">Arrived</th><th scope="col">Lost</th><th scope="col">On the way</th><th scope="col">Works</th><th scope="col">What it measured</th></tr></thead>
        <Some of={all} as="tbody">
          {([path, l]) => (
            <tr key={path} data-report-link={path}>
              <th scope="row"><Name view={view} kind="link" path={path} /></th>
              <td>{l.sent.toLocaleString('en')}</td><td>{l.delivered.toLocaleString('en')}</td><td>{l.lost.toLocaleString('en')}</td><td>{l.in_flight.toLocaleString('en')}</td>
              <td>{l.up === false ? '✕ no' : 'yes'}</td>
              <td>{visible(Object.entries(l.outputs ?? {}).map(([k, v]) => `${k}: ${valueText(v)}`).join(', '))}</td>
            </tr>
          )}
        </Some>
      </table>
    </section>
  )
}

function Labels({ realism, view }: { realism: Report['realism']; view: SystemView }) {
  const all = [...Object.entries(realism.parts).map(([path, r]) => ({ kind: 'part' as const, path, r })), ...Object.entries(realism.links).map(([path, r]) => ({ kind: 'link' as const, path, r }))]
  if (all.length === 0) return null
  return (
    <section aria-label="How realistic">
      <h3>How realistic each part and link is</h3>
      <table>
        <thead><tr><th scope="col">Name</th><th scope="col">Modelled</th><th scope="col">Compared with</th></tr></thead>
        <Some of={all} as="tbody">{({ kind, path, r }) => <tr key={`${kind}:${path}`} data-label-of={path}><th scope="row"><Name view={view} kind={kind} path={path} /></th><td>{visible(labelWords(r.modelled))}</td><td>{visible(r.checked) ?? ''}</td></tr>}</Some>
      </table>
    </section>
  )
}

function Texts({ title, texts }: { title: string; texts: readonly string[] }) {
  if (texts.length === 0) return null
  return <section aria-label={visible(title)}><h3>{visible(title)}</h3><Some of={texts}>{(t, i) => <li key={i} className="whole">{visible(t)}</li>}</Some></section>
}

function HowItRan({ report: { program, project, hosting, pc, real_time_ms } }: { report: Report }) {
  const facts: [string, string][] = [
    ['MechMesh', program],
    ['seed', project.seed],
    ...Object.entries(project.files).map(([name, mark]): [string, string] => [name, mark ?? 'there is no such file']),
    ['parts in Python', `${hosting.processes === 'one' ? 'in one process' : 'each in its own process'}, order ${hosting.order}`],
    ['speed', hosting.speed === undefined ? 'as the project says' : speedWords(hosting.speed)],
    ['time on this PC', `${real_time_ms / 1000} s`],
    ['PC', `${pc.system}, ${pc.processor}${pc.processors === undefined ? '' : `, ${pc.processors} processors`}`],
    ...(pc.python ? [['Python', `${pc.python.version}, ${pc.python.program}`] as [string, string]] : []),
  ]
  return <section aria-label="How it was run"><h3>How it was run</h3><dl className="values">{facts.map(([k, v], i) => <div key={i}><dt>{visible(k)}</dt><dd>{visible(v)}</dd></div>)}</dl></section>
}

function Whole({ report, view }: { report: Report; view: SystemView }) {
  return (
    <>
      <h2>Report of {visible(report.project.name)}</h2>
      <p className={`verdict-line ${report.verdict ?? 'failed'}`} data-testid="report-verdict">{visible(verdictWords(report))}</p>
      {report.reason !== undefined && <p>Reason in one word: <code data-testid="report-reason">{visible(report.reason)}</code></p>}
      <p>
        {report.scenario === undefined ? 'Run without a scenario' : <>Scenario <strong>{visible(report.scenario)}</strong></>}
        , {report.time_ns === undefined ? 'no moment was worked through' : <>worked through up to {moment(report.time_ns)}</>} of {duration(report.end_ns)}.
      </p>
      <First report={report} view={view} />
      {report.lives.length > 0 && (
        <section aria-label="Parts that are gone">
          <h3>{many(report.lives.length, 'part is', 'parts are')} gone</h3>
          <Some of={report.lives}>{(l, i) => <li key={i} data-report-life={l.part}><Name view={view} kind="part" path={l.part} /> {LIFE[l.what]} at {moment(l.time_ns)}{l.kind !== undefined && ` (${visible(l.kind)})`}{l.text !== '' && <span className="whole">{visible(l.text)}</span>}</li>}</Some>
        </section>
      )}
      <Tests tests={report.tests} />
      <Events report={report} view={view} />
      <Links links={report.links} view={view} />
      <Texts title="What the checker said" texts={report.findings} />
      <Labels realism={report.realism} view={view} />
      <HowItRan report={report} />
    </>
  )
}

/** What came of the run, as the engine says it. The page works nothing out: it only puts the same facts in an order. */
export function ReportPage({ view }: { view: SystemView }) {
  const run = useRun((s) => s.run)
  const isOver = useRun((s) => s.state?.phase === 'ended')
  const { report, trouble, run: of } = useReport()
  useEffect(() => {
    if (isOver) void askForReport()
  }, [isOver, run])
  return (
    <div className="view-page report-page" role="region" aria-label="Report" tabIndex={0}>
      {!isOver ? <p className="hint">The report comes when the run has ended.</p>
        : of !== run || (report === null && trouble === null) ? <p className="hint" role="status">Asking for the report…</p>
        : trouble !== null ? <p role="alert" className="trouble">There is no report of this run. {visible(trouble)}</p>
        : report && <Whole report={report} view={view} />}
    </div>
  )
}
