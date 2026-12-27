import { useId, useMemo, useRef, useState } from 'react'
import type { Thing } from '../../map/things'
import { hidesSigns, visible } from '../../map/visible'
import type { Finding } from '../../shared/findings.gen'
import type { Value } from '../../shared/system-view.gen'
import { useEditStore } from '../edit-store'
import { Mark } from '../Mark'
import { useStore } from '../store'
import { Facts, Unseen } from './Facts'
import { at, giveUp, send, sendAgain, useTyped } from './typed-store'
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
  const typed = useTyped((s) => s.typed)
  const [all, setAll] = useState(open)
  const { kind, path } = on
  const groups = useMemo(() => (editable ? groupsOf(values, library, { kind, path }) : null), [editable, values, library, kind, path])
  if (groups === null) return <Facts values={facts} />

  const rows = groups.flatMap((g) => g.rows)
  const shown = (r: Row) => all || r.value.text !== null || r.field.needed || r.field.kind === 'body' || typed.some(at(exact(on), r.id)) || findingsAt(r, rows, on, findings).length > 0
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
          {all ? 'Show only what is set' : `Show ${hidden} more ${hidden === 1 ? 'value' : 'values'}`}
        </button>
      )}
    </div>
  )
}

/**
 * The inputs of one group. What a person types stays here until it is sent: when the input is left, or with Enter.
 * After that the input shows what the project says. Only a text that was refused stays, marked, until it is given up.
 */
function GroupInputs({ on, group, rows, all, facts, findings }: { on: Thing; group: Group; rows: Row[]; all: Row[]; facts: readonly Value[]; findings: readonly Finding[] }) {
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const typed = useTyped((s) => s.typed).filter(at(exact(on)))
  if (rows.length === 0) return null

  const sendAll = (texts: Record<string, string>) => {
    setDrafts({})
    const ops = opsFor(exact(on), group, texts)
    if (ops.length > 0) send(exact(on), texts, ops)
    else giveUp(exact(on), Object.keys(texts)) // the person typed what the project says already
  }
  const sendDrafts = (more: Record<string, string> = {}) => {
    const texts = { ...drafts, ...more }
    if (Object.keys(texts).length === 0) return
    // One of them alone may have been refused because the other one was missing.
    const refused = group.together ? typed.filter((t) => t.why !== null && group.rows.some((r) => r.id === t.row)) : []
    sendAll({ ...Object.fromEntries(refused.map((t) => [t.row, t.text])), ...texts })
  }
  const canEmpty = group.together && rows.some((r) => isOwn(r.value) && r.value.can_set)
  return (
    <div
      className="group"
      role="group"
      aria-label={visible(group.key.join('.')) || undefined}
      onBlur={(e) => {
        if (document.activeElement === e.target) return // the whole window lost the focus: the person is not done here
        if (group.together && e.currentTarget.contains(e.relatedTarget)) return
        sendDrafts()
      }}
    >
      {group.key.length > 0 && group.key.join() !== 'settings' && <h4>{visible(group.key.join('.'))}</h4>}
      {rows.map((row) => {
        const sent = typed.find((t) => t.row === row.id)
        return (
        <RowInput
          key={row.id}
          on={on}
          row={row}
          invented={facts.some((f) => f.name === row.fact && f.invented && f.text === row.value.text)}
          findings={findingsAt(row, all, on, findings)}
          typed={drafts[row.id] ?? sent?.text}
          draft={drafts[row.id] !== undefined}
          refused={sent?.why ?? null}
          waiting={Object.keys(drafts).length > 0 || (sent?.why ?? null) !== null}
          type={(text) => { setDrafts({ ...drafts, [row.id]: text }) }}
          forget={() => {
            setDrafts(Object.fromEntries(Object.entries(drafts).filter(([id]) => id !== row.id)))
            giveUp(exact(on), [row.id])
          }}
          choose={(text) => {
            if (group.together) setDrafts({ ...drafts, [row.id]: text })
            else sendDrafts({ [row.id]: text })
          }}
          enter={() => {
            if (Object.keys(drafts).length === 0 && sent) sendAgain(sent.ops)
            else sendDrafts()
          }}
          reset={group.together ? null : () => { sendAll({ [row.id]: '' }) }}
          newBody={(name) => { send(exact(on), { [row.id]: name }, [{ 'add-body': { name } }, { set: { on: exact(on), key: row.value.key, typed: name } }]) }}
        />
        )
      })}
      {group.together && (
        <p className="together">
          These values are sent together, when you leave the last one or press Enter.{' '}
          {canEmpty && (
            <button type="button" className="go" onClick={() => {
              giveUp(exact(on), group.rows.map((r) => r.id))
              sendAll(emptied(group))
            }}>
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
  /** Why the typed text was not written. */
  refused: string | null
  /** Something was typed here that Enter can send. */
  waiting: boolean
  type: (text: string) => void
  forget: () => void
  /** Chosen with the mouse: there is nothing more to wait for. */
  choose: (text: string) => void
  enter: () => void
  reset: (() => void) | null
  newBody: (name: string) => void
}

function RowInput({ on, row, invented, findings, typed, draft, refused, waiting, type, forget, choose, enter, reset, newBody }: RowProps) {
  const id = useId()
  const { value, field } = row
  const own = isOwn(value)
  const written = own ? (value.text ?? '') : ''
  const usual = own ? field.default : value.text
  const missing = field.needed && value.text === null
  const says = missing ? 'needed' : invented ? `${ORIGIN[value.from]}, invented` : ORIGIN[value.from]
  const hint = hintOf(field)
  const input = { id, text: typed ?? written, usual, describedBy: refused === null ? `${id}-about` : `${id}-about ${id}-refused`, invalid: refused !== null || findings.some((f) => f.level === 'error') || missing }

  return (
    <div
      className={`field${own ? ' own' : ''}${missing ? ' missing' : ''}`}
      data-field={row.fact}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && waiting && !(e.target instanceof HTMLButtonElement)) {
          e.preventDefault()
          enter()
        } else if (e.key === 'Escape' && (draft || refused !== null)) {
          e.stopPropagation() // only the text goes, not the card
          forget()
        }
      }}
    >
      <label htmlFor={value.can_set ? id : undefined} title={visible(field.help) ?? undefined}>
        {visible(row.name)}
      </label>
      <div>
        {!value.can_set ? <output>{visible(value.text) ?? '–'}</output> : <Input row={row} on={on} input={input} type={type} choose={choose} forget={forget} newBody={newBody} />}
        {value.can_set && <Unseen text={input.text} />}
        <small id={`${id}-about`}>
          <span className="origin">{visible(says)}</span>
          {value.can_set && hint !== null && `, ${visible(hint)}`}
          {own && value.can_set && !field.needed && reset && (
            // Tab goes from input to input. With the keyboard, an empty input does the same as this button.
            <button type="button" className="go back" tabIndex={-1} onClick={reset}>
              Back to {visible(field.default) ?? 'not set'}
            </button>
          )}
        </small>
        {refused !== null && (
          <p id={`${id}-refused`} className="not-saved" role="status">
            <strong>Not saved.</strong> {visible(refused)}{' '}
            <button type="button" className="go" title="Escape does the same" onClick={forget}>
              Back to what the file says
            </button>
          </p>
        )}
        {!value.can_set && value.why_not !== null && <small className="why">{visible(value.why_not)}.</small>}
        {value.variants.map((v) => (
          <small key={v.variant} className="in-variant">
            The variant {visible(v.variant)} sets it to {visible(v.text)}.
          </small>
        ))}
        {findings.map((f, i) => (
          <p key={i} className="at-field">
            <Mark level={f.level} />
            <span>{visible(f.text)}</span>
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
        placeholder={visible(input.usual) ?? ''}
        list={field.choices.length > 0 ? `${input.id}-list` : undefined}
        onChange={(e) => { type(e.target.value) }}
      />
      {field.choices.length > 0 && (
        <datalist id={`${input.id}-list`}>
          {field.choices.map((c) => (
            <option key={c} value={c} label={hidesSigns(c) ? visible(c) : undefined} />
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
      <option value="">{usual === null ? 'not set' : `usual: ${visible(usual)}`}</option>
      {text !== '' && !choices.includes(text) && <option value={text}>{visible(text)}</option>}
      {choices.map((c) => (
        <option key={c} value={c}>
          {visible(words(c))}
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
