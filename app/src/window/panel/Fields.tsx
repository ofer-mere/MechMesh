import { useEffect, useId, useMemo, useRef, useState } from 'react'
import type { Thing } from '../../map/things'
import type { Finding } from '../../shared/findings.gen'
import type { Value } from '../../shared/system-view.gen'
import { useEditStore } from '../edit-store'
import { Mark } from '../Mark'
import { useStore } from '../store'
import { Facts } from './Facts'
import { emptied, exact, findingsAt, groupsOf, hintOf, isOwn, opsFor, ORIGIN, type Group, type Row } from './values'

interface Props {
  on: Thing
  /** The same values in the words of the system view. They are shown when nothing can be changed. */
  facts: readonly Value[]
  findings: readonly Finding[]
  /** Show also the values that nobody has set. */
  open?: boolean
}

/** All values of one thing, as inputs. It sends what was typed and judges nothing: that is the work of the program. */
export function Fields({ on, facts, findings, open = false }: Props) {
  const { editable, values, library } = useEditStore()
  const [all, setAll] = useState(open)
  const { kind, path } = on
  const groups = useMemo(() => (editable ? groupsOf(values, library, { kind, path }) : null), [editable, values, library, kind, path])
  if (groups === null) return <Facts values={facts} />

  const rows = groups.flatMap((g) => g.rows)
  const shown = (r: Row) => all || r.value.text !== null || r.field.needed || r.field.kind === 'body' || findingsAt(r, rows, on, findings).length > 0
  const hidden = rows.filter((r) => !shown(r)).length
  const inFields = new Set(rows.map((r) => r.fact))
  return (
    <div className="fields">
      {groups.map((g) => (
        <GroupInputs key={g.id} on={on} group={g} rows={g.rows.filter(shown)} all={rows} facts={facts} findings={findings} />
      ))}
      <Facts values={facts.filter((f) => !inFields.has(f.name))} />
      {(hidden > 0 || (all && !open)) && (
        <button type="button" className="go more-values" aria-expanded={all} onClick={() => { setAll(!all) }}>
          {all ? 'Show only what is set' : `${hidden} more ${hidden === 1 ? 'value' : 'values'} can be set`}
        </button>
      )}
    </div>
  )
}

/**
 * The inputs of one group. What a person types stays here until it is sent: when the input is left, or with Enter.
 * After that the input shows what the project says, so it can never keep a value that is not in the file.
 */
function GroupInputs({ on, group, rows, all, facts, findings }: { on: Thing; group: Group; rows: Row[]; all: Row[]; facts: readonly Value[]; findings: readonly Finding[] }) {
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  /** Sent, and not answered yet. */
  const [sent, setSent] = useState<Record<string, string>>({})
  useEffect(
    () =>
      useEditStore.subscribe((now) => {
        if (!now.running && now.waiting === 0) setSent((s) => (Object.keys(s).length === 0 ? s : {}))
      }),
    [],
  )
  if (rows.length === 0) return null

  const send = (typed: Record<string, string>) => {
    setDrafts({})
    const ops = opsFor(exact(on), group, typed)
    if (ops.length === 0) return
    setSent({ ...sent, ...typed })
    useEditStore.getState().apply(ops)
  }
  const newBody = (row: Row, name: string) => {
    setSent({ ...sent, [row.id]: name })
    useEditStore.getState().apply([{ 'add-body': { name } }, { set: { on: exact(on), key: row.value.key, typed: name } }])
  }
  const canEmpty = group.together && rows.some((r) => isOwn(r.value) && r.value.can_set)
  return (
    <div
      className="group"
      role="group"
      aria-label={group.key.join('.') || undefined}
      onBlur={(e) => {
        if (document.activeElement === e.target) return // the whole window lost the focus: the person is not done here
        if (group.together && e.currentTarget.contains(e.relatedTarget)) return
        send(drafts)
      }}
    >
      {group.key.length > 0 && group.key.join() !== 'settings' && <h4>{group.key.join('.')}</h4>}
      {rows.map((row) => (
        <RowInput
          key={row.id}
          on={on}
          row={row}
          invented={facts.some((f) => f.name === row.fact && f.invented && f.text === row.value.text)}
          findings={findingsAt(row, all, on, findings)}
          typed={drafts[row.id] ?? sent[row.id]}
          draft={drafts[row.id] !== undefined}
          waiting={Object.keys(drafts).length > 0}
          type={(text) => { setDrafts({ ...drafts, [row.id]: text }) }}
          forget={() => { setDrafts(Object.fromEntries(Object.entries(drafts).filter(([id]) => id !== row.id))) }}
          choose={(text) => {
            if (group.together) setDrafts({ ...drafts, [row.id]: text })
            else send({ ...drafts, [row.id]: text })
          }}
          enter={() => { send(drafts) }}
          reset={group.together ? null : () => { send({ [row.id]: '' }) }}
          newBody={(name) => { newBody(row, name) }}
        />
      ))}
      {group.together && (
        <p className="together">
          These values are sent together, when you leave the last one or press Enter.{' '}
          {canEmpty && (
            <button type="button" className="go" onClick={() => { send(emptied(group)) }}>
              Take them out
            </button>
          )}
        </p>
      )}
    </div>
  )
}

interface RowProps {
  on: Thing
  row: Row
  invented: boolean
  findings: readonly Finding[]
  /** What the person typed. undefined: nothing, so the value of the project is shown. */
  typed: string | undefined
  draft: boolean
  /** Something was typed in this group and is not sent. */
  waiting: boolean
  type: (text: string) => void
  forget: () => void
  /** Chosen with the mouse: there is nothing more to wait for. */
  choose: (text: string) => void
  enter: () => void
  reset: (() => void) | null
  newBody: (name: string) => void
}

function RowInput({ on, row, invented, findings, typed, draft, waiting, type, forget, choose, enter, reset, newBody }: RowProps) {
  const id = useId()
  const { value, field } = row
  const own = isOwn(value)
  const written = own ? (value.text ?? '') : ''
  const usual = own ? field.default : value.text
  const missing = field.needed && value.text === null
  const says = missing ? 'needed' : invented ? `${ORIGIN[value.from]}, invented` : ORIGIN[value.from]
  const hint = hintOf(field)
  const input = { id, text: typed ?? written, usual, describedBy: `${id}-about`, invalid: findings.some((f) => f.level === 'error') || missing }

  return (
    <div
      className={`field${own ? ' own' : ''}${missing ? ' missing' : ''}`}
      data-field={row.fact}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && waiting && !(e.target instanceof HTMLButtonElement)) {
          e.preventDefault()
          enter()
        } else if (e.key === 'Escape' && draft) {
          e.stopPropagation() // only the text goes, not the card
          forget()
        }
      }}
    >
      <label htmlFor={value.can_set ? id : undefined} title={field.help ?? undefined}>
        {row.name}
      </label>
      <div>
        {!value.can_set ? <output>{value.text ?? '–'}</output> : <Input row={row} on={on} input={input} type={type} choose={choose} forget={forget} newBody={newBody} />}
        <small id={`${id}-about`}>
          <span className="origin">{says}</span>
          {value.can_set && hint !== null && `, ${hint}`}
          {own && value.can_set && !field.needed && reset && (
            // Tab goes from input to input. With the keyboard, an empty input does the same as this button.
            <button type="button" className="go back" tabIndex={-1} onClick={reset}>
              Back to {field.default ?? 'not set'}
            </button>
          )}
        </small>
        {!value.can_set && value.why_not !== null && <small className="why">{value.why_not}.</small>}
        {value.variants.map((v) => (
          <small key={v.variant} className="in-variant">
            The variant {v.variant} sets it to {v.text}.
          </small>
        ))}
        {findings.map((f, i) => (
          <p key={i} className="at-field">
            <Mark level={f.level} />
            <span>{f.text}</span>
          </p>
        ))}
      </div>
    </div>
  )
}

interface InputProps {
  row: Row
  on: Thing
  input: { id: string; text: string; usual: string | null; describedBy: string; invalid: boolean }
  type: (text: string) => void
  choose: (text: string) => void
  forget: () => void
  newBody: (name: string) => void
}

/** A list to choose from for the kinds that have one. Every other kind, also one that this app does not know, is text. */
function Input({ row: { field }, on, input, type, choose, forget, newBody }: InputProps) {
  const common = { id: input.id, 'aria-describedby': input.describedBy, 'aria-invalid': input.invalid || undefined, 'aria-required': field.needed || undefined }
  const props = { ...common, text: input.text, usual: input.usual, type, choose }
  if (field.kind === 'body') return <BodyInput {...props} on={on} forget={forget} newBody={newBody} />
  if (field.kind === 'choice' && field.choices.length > 0) return <Select {...props} choices={field.choices} />
  if (field.kind === 'switch') return <Select {...props} choices={field.choices.length > 0 ? field.choices : ['true', 'false']} />
  return (
    <>
      <input
        {...common}
        type="text"
        autoComplete="off"
        spellCheck={false}
        value={input.text}
        placeholder={input.usual ?? ''}
        list={field.choices.length > 0 ? `${input.id}-list` : undefined}
        onChange={(e) => { type(e.target.value) }}
      />
      {field.choices.length > 0 && (
        <datalist id={`${input.id}-list`}>
          {field.choices.map((c) => (
            <option key={c} value={c} />
          ))}
        </datalist>
      )}
    </>
  )
}

interface SelectProps {
  id: string
  text: string
  usual: string | null
  choices: readonly string[]
  type: (text: string) => void
  choose: (text: string) => void
  extra?: React.ReactNode
}

function Select({ text, usual, choices, type, choose, extra, ...rest }: SelectProps) {
  // Arrow keys change a closed list at every step. Only the last step counts, so it waits for Enter or for leaving.
  const byKey = useRef(false)
  const { library } = useEditStore()
  const words = (c: string) => {
    const known = library?.links.find((l) => l.type === c)
    return known ? `${known.name} (${c})` : c
  }
  return (
    <select
      {...rest}
      value={text}
      className={text === '' ? 'usual' : ''}
      onPointerDown={() => { byKey.current = false }}
      onKeyDown={(e) => { byKey.current = e.key !== 'Enter' }}
      onChange={(e) => {
        if (byKey.current) type(e.target.value)
        else choose(e.target.value)
      }}
    >
      <option value="">{usual === null ? 'not set' : `usual: ${usual}`}</option>
      {text !== '' && !choices.includes(text) && <option value={text}>{text}</option>}
      {choices.map((c) => (
        <option key={c} value={c}>
          {words(c)}
        </option>
      ))}
      {extra}
    </select>
  )
}

const NEW = '\n' // no name can be a line end

function BodyInput({ on, forget, newBody, type, choose, ...rest }: Omit<SelectProps, 'choices' | 'extra'> & { on: Thing; forget: () => void; newBody: (name: string) => void }) {
  const view = useStore((s) => s.view)
  const [name, setName] = useState<string | null>(null)
  const names = (view?.bodies ?? []).filter((b) => b.inside === null && !(on.kind === 'body' && b.path === on.path)).map((b) => b.path)
  if (name !== null) {
    const done = () => {
      setName(null)
      if (name !== '') newBody(name)
    }
    return (
      <input
        type="text"
        autoFocus
        autoComplete="off"
        spellCheck={false}
        aria-label="Name of the new body"
        placeholder="Name of the new body"
        value={name}
        onChange={(e) => { setName(e.target.value) }}
        onBlur={(e) => { if (document.activeElement !== e.target) done() }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') done()
          else if (e.key === 'Escape') {
            e.stopPropagation()
            setName(null)
          }
        }}
      />
    )
  }
  const take = (next: (text: string) => void) => (text: string) => {
    if (text === NEW) {
      forget() // a body that was passed on the way here
      setName('')
    } else next(text)
  }
  return <Select {...rest} choices={names} type={take(type)} choose={take(choose)} extra={<option value={NEW}>New body…</option>} />
}
