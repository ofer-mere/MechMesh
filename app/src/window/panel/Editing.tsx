import { useEffect } from 'react'
import { useEditStore } from '../edit-store'
import { LayoutTrouble, useLayoutTrouble } from '../LayoutTrouble'
import { Question } from '../Question'
import { onKey } from './panel-store'
import { visible } from '../../map/visible'

/** What belongs to changing a project and to no single thing: the keys, the questions and the messages. */
export function Editing() {
  useEffect(() => {
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
    }
  }, [])
  return (
    <>
      <Question />
      <Messages />
    </>
  )
}

/** Why something was not done, and what a change does that is easy to miss. All of it is text of others: never HTML. */
export function Messages() {
  const { message, notes, question, dismiss, dismissLost, lost, details, closing } = useEditStore()
  const trouble = useLayoutTrouble()
  // The question says the message itself, so it waits until the question is answered. It is not taken away.
  const now = question === null && (message !== null || notes.length > 0)
  if (!now && lost.length === 0 && closing === null && trouble === null) return null
  return (
    <div className="messages">
      {trouble !== null && <LayoutTrouble finding={trouble} />}
      {closing !== null && (
        <div role="status">
          <p>{closing} {closing === 1 ? 'change is' : 'changes are'} still being saved. The window closes by itself.</p>
        </div>
      )}
      {lost.map((text, i) => (
        <div key={i} className="lost refused" role="alert">
          <p>{visible(text)}</p>
          <button type="button" className="button" aria-label={`Close: ${visible(text)}`} onClick={() => { dismissLost(i) }}>
            Close
          </button>
        </div>
      ))}
      {now && (
        <div className={message === null ? '' : 'refused'} role={message === null ? 'status' : 'alert'}>
          <div>
            {message !== null && <p>{visible(message)}</p>}
            {notes.map((n, i) => (
              <p key={i}>{visible(n)}</p>
            ))}
            {message !== null && details !== null && <Details text={details} />}
          </div>
          <button type="button" className="button" onClick={dismiss}>
            Close
          </button>
        </div>
      )}
      {message === null && details !== null && question === null && <div><Details text={details} /></div>}
    </div>
  )
}

/** What the program wrote to its error output. We did not write it, so it is not part of our sentence. */
function Details({ text }: { text: string }) {
  return (
    <details>
      <summary>Details</summary>
      <p className="as-written">{visible(text)}</p>
    </details>
  )
}

export function UndoButtons() {
  const { editable, undoTitle, redoTitle, undo, redo, running } = useEditStore()
  if (!editable) return null
  return (
    <>
      {running && <span className="when" role="status">Saving…</span>}
      <button type="button" className="quiet" disabled={undoTitle === null} title={undoTitle === null ? 'Nothing to undo' : `Undo: ${visible(undoTitle)} (Ctrl+Z)`} onClick={undo}>
        Undo
      </button>
      <button type="button" className="quiet" disabled={redoTitle === null} title={redoTitle === null ? 'Nothing to redo' : `Redo: ${visible(redoTitle)} (Ctrl+Shift+Z)`} onClick={redo}>
        Redo
      </button>
    </>
  )
}
