import { useState } from 'react'
import { visible } from '../../map/visible'
import type { Action, ThingActions } from '../../shared/control.gen'
import { Unseen } from '../panel/Facts'
import { useRun } from '../run/run-store'
import { moment } from '../run/words'
import { useStore } from '../store'
import { tell } from './changes'
import { groupsFor, idOf, same, useFaults, type On } from './fault-store'
import './faults.css'

/**
 * The words of an event that this page understands. The list of actions comes from the engine; this says only whether
 * the page knows what it would send. Anything else is shown as text.
 */
const VERBS = new Set(['cut', 'restore', 'power_off', 'power_on', 'restart', 'unplug', 'plug_in', 'set'])
const BESIDE = new Set(['as', 'from'])
export function isKnown({ event }: Action): boolean {
  const names = Object.keys(event)
  return names.filter((n) => VERBS.has(n)).length === 1 && names.every((n) => VERBS.has(n) || BESIDE.has(n))
}

export const BY = { scenario: 'the scenario', script: 'a script', hand: 'you', generated: 'the test of all links' } as const
const KIND = { part: 'Part', port: 'Port', link: 'Link' } as const

/** What may be typed for a value, in the words of the engine. */
function hintOf({ kind, least, most, usual }: NonNullable<Action['value']>): string {
  const range = least !== undefined && most !== undefined ? `${least} to ${most}` : least !== undefined ? `at least ${least}` : most !== undefined ? `at most ${most}` : kind
  return usual === undefined ? range : `${range}, ${usual} at the start`
}

function Row({ action, disabled }: { action: Action; disabled: boolean }) {
  const { act, said, doing } = useFaults()
  const [to, setTo] = useState('')
  const [lasts, setLasts] = useState('')
  const id = idOf(action)
  const { value } = action
  const choices = value?.choices ?? (value?.kind === 'switch' ? ['true', 'false'] : undefined)
  const name = visible(action.label)
  if (!isKnown(action))
    return (
      <div className="action unknown" data-action={id}>
        <p>{name}</p>
        <p className="hint">This version of the app does not know this action, so it has no button: <code>{visible(Object.entries(action.event).map(([k, v]) => `${k}: ${v}`).join(', '))}</code></p>
      </div>
    )
  return (
    <form
      className="action"
      data-action={id}
      onSubmit={(e) => {
        e.preventDefault()
        void act(action, value ? to : undefined, lasts.trim() === '' ? undefined : lasts)
      }}
    >
      <fieldset disabled={disabled}>
        {value &&
          (choices ? (
            <select aria-label={`${name}: value`} value={to} onChange={(e) => { setTo(e.target.value) }}>
              <option value="">choose…</option>
              {choices.map((c) => <option key={c} value={c}>{visible(c)}</option>)}
            </select>
          ) : (
            <input aria-label={`${name}: value, ${visible(hintOf(value))}`} placeholder="value" autoComplete="off" spellCheck={false} value={to} onChange={(e) => { setTo(e.target.value) }} />
          ))}
        {action.can_last && (
          <label title="After this time it is undone, for example 2s or 500ms. Empty: it stays.">
            for <input className="lasts" aria-label={`${name}: for how long, empty if it stays`} placeholder="it stays" autoComplete="off" spellCheck={false} value={lasts} onChange={(e) => { setLasts(e.target.value) }} />
          </label>
        )}
        <button type="submit" className="button">{name}</button>
      </fieldset>
      {value && <small>{visible(hintOf(value))}</small>}
      <Unseen text={to + lasts} />
      <p role="status" className={said?.ok === false ? 'refused' : ''}>{doing === id ? 'Asking…' : said?.id === id ? visible(said.text) : ''}</p>
    </form>
  )
}

function Group({ of, disabled, only }: { of: ThingActions; disabled: boolean; only: boolean }) {
  return (
    <section aria-label={`${KIND[of.on.kind]} ${visible(of.on.path)}`}>
      {!only && <h3>{KIND[of.on.kind]} {visible(of.on.path)}</h3>}
      {of.actions.map((a) => <Row key={idOf(a)} action={a} disabled={disabled} />)}
    </section>
  )
}

const keyOf = (on: On) => `${on.kind}:${on.path}`

function Chooser() {
  const { offered, picked, pick } = useFaults()
  const things = offered?.things ?? []
  const isOffered = picked !== null && things.some((t) => same(t.on, picked))
  return (
    <label className="chooser">
      Change{' '}
      <select
        value={picked ? keyOf(picked) : ''}
        onChange={(e) => { pick(things.find((t) => keyOf(t.on) === e.target.value)?.on ?? null) }}
      >
        <option value="">choose a thing…</option>
        {picked && !isOffered && <option value={keyOf(picked)}>{visible(KIND[picked.kind].toLowerCase())} {visible(picked.path)}</option>}
        {things.map(({ on }) => <option key={keyOf(on)} value={keyOf(on)}>{visible(KIND[on.kind].toLowerCase())} {visible(on.path)}</option>)}
      </select>
    </label>
  )
}

/** What was changed, the newest first. It tells what happened, never how a thing is now: news can be left out. */
function History() {
  const { happened, happenedLeftOut } = useRun()
  const choose = useStore((s) => s.choose)
  if (happened.length === 0 && happenedLeftOut === 0) return null
  return (
    <section aria-label="What was changed">
      <h3>What was changed</h3>
      {happenedLeftOut > 0 && <p className="missing"><strong data-testid="changes-missing">{happenedLeftOut.toLocaleString('en')} not shown here.</strong> They came too fast or are too old. The recording holds all of them.</p>}
      <ol>
        {happened.toReversed().map((h, i) => {
          const { on, words } = tell(h.does)
          return (
            <li key={happened.length - i} data-change={h.number}>
              <small>{moment(h.time_ns)}, by {BY[h.by]}</small>{' '}
              {on ? <button type="button" className="go" onClick={() => { choose(on) }}>{visible(on.path)}</button> : 'Note'}: {visible(words)}
              {h.phase === 'undo' && <small> (its time is over)</small>}
              {typeof h.phase === 'object' && <small> (step {h.phase.step} of 100)</small>}
            </li>
          )
        })}
      </ol>
      <p className="hint">Numbers stand here as the engine has them: times in nanoseconds, shares from 0 to 1.</p>
    </section>
  )
}

/** Beside the traffic: what a person can do to the chosen thing now. All of it comes from the engine. */
export function Faults() {
  const { offered, trouble, picked } = useFaults()
  const { state, engine, happened } = useRun()
  if (!offered && happened.length === 0) return trouble === null ? null : <p className="no-faults" role="status">Nothing can be changed by a click in this run: {visible(trouble)}</p>
  const isOver = engine !== 'there' || state?.phase === 'ended'
  const groups = offered && picked ? groupsFor(offered, picked) : []
  return (
    <section className="faults" aria-label="Faults">
      <h2>Faults and changes</h2>
      {offered && <Chooser />}
      {isOver ? <p className="hint">The run is over, so nothing can be changed any more.</p>
        : offered === null ? <p className="hint">{visible(trouble) ?? 'Asking what can be changed…'}</p>
        : offered.things.length === 0 ? <p className="hint">The engine offers nothing that could be changed in this run.</p>
        : picked === null ? <p className="hint">Choose a part, a port or a link on the map, or from this list, to cut it, switch it off or change it.</p>
        : groups.length === 0 && <p className="hint">The engine offers nothing for {visible(picked.path)}.</p>}
      {!isOver && groups.map((g) => <Group key={keyOf(g.on)} of={g} disabled={isOver} only={groups.length === 1} />)}
      <History />
    </section>
  )
}
