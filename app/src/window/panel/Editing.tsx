import { useEffect } from 'react'
import { useEditStore } from '../edit-store'
import { Question } from '../Question'
import { useStore } from '../store'
import { onKey } from './panel-store'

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

/** Why something was not done, and what a change does that is easy to miss. */
function Messages() {
  const { message, notes, question, dismiss } = useEditStore()
  const readable = useStore((s) => s.view?.readable ?? true)
  if (!readable) return null // the findings say what is wrong with the file
  if (question !== null || (message === null && notes.length === 0)) return null // the question says it already
  return (
    <div className={`messages${message === null ? '' : ' refused'}`} role={message === null ? 'status' : 'alert'}>
      <div>
        {message !== null && <p>{message}</p>}
        {notes.map((n, i) => (
          <p key={i}>{n}</p>
        ))}
      </div>
      <button type="button" className="button" onClick={dismiss}>
        Close
      </button>
    </div>
  )
}

export function UndoButtons() {
  const { editable, undoTitle, redoTitle, undo, redo, running } = useEditStore()
  if (!editable) return null
  return (
    <>
      {running && <span className="when" role="status">Saving…</span>}
      <button type="button" className="quiet" disabled={undoTitle === null} title={undoTitle === null ? 'Nothing to undo' : `Undo: ${undoTitle} (Ctrl+Z)`} onClick={undo}>
        Undo
      </button>
      <button type="button" className="quiet" disabled={redoTitle === null} title={redoTitle === null ? 'Nothing to redo' : `Redo: ${redoTitle} (Ctrl+Shift+Z)`} onClick={redo}>
        Redo
      </button>
    </>
  )
}
