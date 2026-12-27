import type { Thing } from '../../map/things'
import { visible } from '../../map/visible'
import type { Part } from '../../shared/system-view.gen'
import { useEditStore } from '../edit-store'
import type { Thing as Exact } from '../../shared/values.gen'
import { Unseen } from './Facts'
import { lastWord, remove, rename, startRenaming, usePanel } from './panel-store'
import { at, giveUp, NAME, useTyped, type Typed } from './typed-store'
import { exact } from './values'

/** The title of the card. It can be changed there, or with F2. */
export function Title({ on, shown }: { on: Thing; shown: string }) {
  const editable = useEditStore((s) => s.editable)
  const renaming = usePanel((s) => s.renaming)
  const refused = useTyped((s) => s.typed).find((t) => t.why !== null && at(exact(on), NAME)(t))
  const name = on.kind === 'project' ? shown : lastWord(on.path)
  if (!editable) return <h2>{visible(shown)}</h2>
  if (renaming || refused) return <NameInput key={`${name} ${String(renaming)}`} on={exact(on)} name={name} refused={refused} active={renaming} />
  return (
    <div className="title">
      <h2>{visible(shown)}</h2>
      <button type="button" className="go rename" title="Give it another name (F2)" onClick={startRenaming}>
        Rename
      </button>
    </div>
  )
}

function NameInput({ on, name, refused, active }: { on: Exact; name: string; refused: Typed | undefined; active: boolean }) {
  const before = refused?.text ?? name
  const end = () => { usePanel.setState({ renaming: false }) }
  const done = (typed: string, again: boolean) => {
    end()
    if (typed === name || typed === '') giveUp(on, [NAME])
    else if (typed !== before || again) rename(typed)
  }
  const back = () => {
    end()
    giveUp(on, [NAME])
  }
  return (
    <>
    <input
      className="name"
      type="text"
      aria-label="New name"
      autoFocus={active}
      aria-invalid={refused ? true : undefined}
      aria-describedby={refused ? 'name-refused' : undefined}
      autoComplete="off"
      spellCheck={false}
      defaultValue={before}
      onFocus={(e) => { e.target.select() }}
      onBlur={(e) => { if (document.activeElement !== e.target) done(e.target.value, false) }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') done(e.currentTarget.value, true)
        else if (e.key === 'Escape') {
          e.stopPropagation() // only the renaming ends, not the card
          back()
        }
      }}
    />
    <Unseen text={before} />
    {refused && (
      <p id="name-refused" className="not-saved" role="status">
        <strong>Not saved.</strong> {visible(refused.why)}{' '}
        <button type="button" className="go" title="Escape does the same" onClick={back}>
          Back to {visible(name)}
        </button>
      </p>
    )}
    </>
  )
}

/** One copy of a counted part, or all of them. */
export function CopiesSwitch({ part }: { part: Part }) {
  const allOf = usePanel((s) => s.allOf)
  if (!part.copy_of) return null
  const { path } = part.copy_of
  const button = (words: string, value: string | null) => (
    <button type="button" className="button" aria-pressed={(allOf === path) === (value === path)} onClick={() => { usePanel.setState({ allOf: value }) }}>
      {visible(words)}
    </button>
  )
  return (
    <div className="copies" role="group" aria-label="What is changed here">
      {button(`Only ${lastWord(part.path)}`, null)}
      {button(`All copies of ${lastWord(path)}`, path)}
    </div>
  )
}

export function DeleteButton({ on }: { on: Thing }) {
  return (
    <button type="button" className="go delete" title="Delete it (Delete key)" onClick={remove}>
      Delete {visible(lastWord(on.path))}
    </button>
  )
}
