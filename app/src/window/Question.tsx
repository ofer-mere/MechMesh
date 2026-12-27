import { useEffect, useRef } from 'react'
import type { Operation } from '../shared/editing'
import { sendAgain } from './panel/typed-store'
import { useEditStore, type Question as Asked } from './edit-store'
import { visible } from '../map/visible'

type Use = Extract<Asked['refusal'], { uses: unknown }>['uses'][number]
const usesOf = (refusal: Asked['refusal']): readonly Use[] => ('uses' in refusal ? refusal.uses : [])
const withUses = (op: Operation): Operation => ('remove' in op ? { remove: { ...op.remove, with_uses: true } } : op)

/** What must be asked before a change is made: a removal that takes other things along, and a lock that is in the way. */
export function Question() {
  const { question } = useEditStore()
  return question && <Dialog key={question.asked} question={question} />
}

function Dialog({ question }: { question: Asked }) {
  const { apply, breakLock, closeQuestion, message } = useEditStore()
  const { refusal, ops, asked } = question
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const shown = dialog.current
    shown?.showModal()
    return () => { shown?.close() }
  }, [])
  const no = closeQuestion
  const yes = () => {
    no()
    if (question.kind === 'has-uses') apply(ops.map(withUses), asked)
    else {
      breakLock()
      // Then the change is tried again. If the lock could not be removed, the store does nothing that waits behind it.
      if (ops.length > 0) sendAgain(ops, asked)
    }
  }
  const uses = usesOf(refusal)
  const list = (some: readonly Use[]) => (
    <ul>
      {some.map((u, i) => (
        <li key={i}>
          <span className="where">{visible(u.file)}, line {u.line}</span> {visible(u.text)}
        </li>
      ))}
    </ul>
  )
  const goes = uses.filter((u) => u.goes)
  const stays = uses.filter((u) => !u.goes)
  return (
    <dialog
      ref={dialog}
      className="question"
      aria-labelledby="question-title"
      onCancel={(e) => {
        e.preventDefault()
        no()
      }}
      onKeyDown={(e) => { e.stopPropagation() }} // the keys of the window behind it do nothing now
    >
      {question.kind === 'has-uses' ? (
        <>
          <h2 id="question-title">{visible(refusal.text)}</h2>
          {goes.length > 0 && <p>These lines will be removed too:</p>}
          {goes.length > 0 && list(goes)}
          {stays.length > 0 && <p>These lines stay, because the file belongs to one PC. Change them yourself:</p>}
          {stays.length > 0 && list(stays)}
          <p>Undo brings these lines back only until you close the project or change the file outside the app.</p>
        </>
      ) : (
        <>
          <h2 id="question-title">Another MechMesh may be writing this project. Remove the lock?</h2>
          <p>Remove it only if no other MechMesh is open with this project.</p>
          <p className="said">{visible(refusal.text)}</p>
        </>
      )}
      {message !== null && message !== refusal.text && <p>{visible(message)}</p>}
      <div className="answers">
        <button type="button" className="button primary" autoFocus onClick={no}>
          {question.kind === 'has-uses' ? 'Keep everything' : 'No'}
        </button>
        <button type="button" className="button danger" onClick={yes}>
          {question.kind === 'has-uses' ? 'Remove them all' : ops.length > 0 ? 'Remove the lock and try again' : 'Remove the lock'}
        </button>
      </div>
    </dialog>
  )
}
