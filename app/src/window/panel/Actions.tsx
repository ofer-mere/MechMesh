import type { Thing } from '../../map/things'
import type { Part } from '../../shared/system-view.gen'
import { useEditStore } from '../edit-store'
import { lastWord, remove, rename, startRenaming, usePanel } from './panel-store'

/** The title of the card. It can be changed there, or with F2. */
export function Title({ on, shown }: { on: Thing; shown: string }) {
  const editable = useEditStore((s) => s.editable)
  const renaming = usePanel((s) => s.renaming)
  const name = on.kind === 'project' ? shown : lastWord(on.path)
  if (!editable) return <h2>{shown}</h2>
  if (renaming) return <NameInput key={name} name={name} />
  return (
    <div className="title">
      <h2>{shown}</h2>
      <button type="button" className="go rename" title="Give it another name (F2)" onClick={startRenaming}>
        Rename
      </button>
    </div>
  )
}

function NameInput({ name }: { name: string }) {
  const end = () => { usePanel.setState({ renaming: false }) }
  const done = (typed: string) => {
    end()
    if (typed !== name && typed !== '') rename(typed)
  }
  return (
    <input
      className="name"
      type="text"
      aria-label="New name"
      autoFocus
      autoComplete="off"
      spellCheck={false}
      defaultValue={name}
      onFocus={(e) => { e.target.select() }}
      onBlur={(e) => { if (document.activeElement !== e.target) done(e.target.value) }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') done(e.currentTarget.value)
        else if (e.key === 'Escape') {
          e.stopPropagation() // only the renaming ends, not the card
          end()
        }
      }}
    />
  )
}

/** One copy of a counted part, or all of them. */
export function CopiesSwitch({ part }: { part: Part }) {
  const allOf = usePanel((s) => s.allOf)
  if (!part.copy_of) return null
  const { path } = part.copy_of
  const button = (words: string, value: string | null) => (
    <button type="button" className="button" aria-pressed={(allOf === path) === (value === path)} onClick={() => { usePanel.setState({ allOf: value }) }}>
      {words}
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
      Delete {lastWord(on.path)}
    </button>
  )
}
