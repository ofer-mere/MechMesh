import { useState } from 'react'
import type { SystemView } from '../../shared/system-view.gen'
import './run.css'
import { useRun } from './run-store'
import { ViewSwitch } from '../top/ViewSwitch'
import { duration, measured, moment, PHASE, REAL_TIME, SPEEDS, speedWords, verdictWords } from './words'
import { visible } from '../../map/visible'

/** Run, pause, step, stop, speed and time. `why`: a sentence, if this project cannot run. */
export function RunBar({ view, example }: { view: SystemView; example: boolean }) {
  const { engine, state, speed, start, ask, setSpeed, changed, out } = useRun()
  const [scenario, setScenario] = useState(view.scenarios[0])
  const [seconds, setSeconds] = useState('10')
  if (example)
    return (
      <section className="run-bar" aria-label="Run">
        <p>This is a prepared example for looking only, so it cannot run. To see something run, open the example “first run” on the first page, or a project folder of your own.</p>
      </section>
    )

  const chosen = scenario !== undefined && view.scenarios.includes(scenario) ? scenario : view.scenarios[0]
  const ns = Math.round(Number(seconds) * 1e9)
  const length = chosen !== undefined ? { scenario: chosen } : ns > 0 && ns <= 8_985_600_000_000_000 ? { duration_ns: ns } : null
  const phase = engine === 'there' ? state?.phase : undefined
  const isGoing = phase === 'running' || phase === 'paused'
  const canStart = view.readable && length !== null && engine !== 'starting' && !isGoing && (engine === 'none' || phase === 'ended')
  const place = speed === 'max' ? REAL_TIME : SPEEDS.indexOf(speed)
  const words = engine === 'starting' ? 'Starting…' : engine === 'none' && state !== null && state.phase !== 'ended' ? 'The engine is gone' : state ? PHASE[state.phase] : 'Not started'

  return (
    <section className="run-bar" aria-label="Run">
      {view.scenarios.length > 0 && (
        <label>
          Scenario{' '}
          <select value={chosen} disabled={isGoing} onChange={(e) => { setScenario(e.target.value) }}>
            {view.scenarios.map((s) => <option key={s} value={s}>{visible(s)}</option>)}
          </select>
        </label>
      )}
      {view.scenarios.length === 0 && (
        <label title="This project has no scenario, so you say how long it runs">
          Run for <input className="seconds" inputMode="decimal" value={seconds} aria-invalid={length === null} disabled={isGoing} onChange={(e) => { setSeconds(e.target.value) }} /> s
        </label>
      )}
      <div className="buttons">
        {phase === 'running' ? (
          <button type="button" className="button" onClick={() => void ask('pause')}>Pause</button>
        ) : phase === 'paused' ? (
          <button type="button" className="button go-on" onClick={() => void ask('resume')}>Resume</button>
        ) : (
          <button type="button" className="button go-on" disabled={!canStart} onClick={() => { if (length) void start(length, false) }}>
            {state?.phase === 'ended' ? 'Run again' : 'Run'}
          </button>
        )}
        {isGoing ? (
          <button type="button" className="button" disabled={phase !== 'paused'} title="Work through the next moment at which something happens" onClick={() => void ask('step')}>Step</button>
        ) : (
          <button type="button" className="button" disabled={!canStart} title="Start, and wait before the first moment" onClick={() => { if (length) void start(length, true) }}>Start paused</button>
        )}
        <button type="button" className="button" disabled={!isGoing} onClick={() => void ask('stop')}>Stop</button>
      </div>
      <div className="speed">
        <label>
          Speed{' '}
          <input type="range" min={0} max={SPEEDS.length - 1} value={place} disabled={speed === 'max'} aria-valuetext={visible(speedWords(speed))} onChange={(e) => void setSpeed(SPEEDS[Number(e.target.value)] ?? 1)} />
        </label>
        <span className="speed-words">
          <span data-testid="speed">{visible(speedWords(speed))}</span>
          <small>{state?.phase === 'running' ? visible(measured(state.real_speed)) : ''}</small>
        </span>
        <label>
          <input type="checkbox" checked={speed === 'max'} onChange={(e) => void setSpeed(e.target.checked ? 'max' : 1)} /> As fast as possible
        </label>
      </div>
      <div className="clock">
        <span data-testid="time">{moment(state?.time_ns ?? 0)}</span>
        {state?.end_ns !== undefined && <span className="of">of {duration(state.end_ns)}</span>}
        <progress aria-label="How much of the run is over" max={1} value={state?.end_ns ? state.time_ns / state.end_ns : 0} />
      </div>
      <strong role="status" data-testid="phase" className={state?.verdict ?? ''} title={out === null ? undefined : `The recording is in ${visible(out)}`}>
        {visible(words)}
        {state?.phase === 'ended' && `. ${visible(verdictWords(state))}`}
      </strong>
      <ViewSwitch />
      {changed && state !== null && <p className="changed">The project has changed since this run started. The run shows the project as it was.</p>}
    </section>
  )
}
