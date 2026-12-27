import type { Operation } from '../shared/editing'
import { Ask } from './Ask'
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
  const removes = question.kind === 'has-uses'
  return (
    <Ask
      title={removes ? visible(refusal.text) : 'Another MechMesh may be writing this project. Remove the lock?'}
      no={removes ? 'Keep everything' : 'No'}
      yes={removes ? 'Remove them all' : ops.length > 0 ? 'Remove the lock and try again' : 'Remove the lock'}
      onNo={no}
      onYes={yes}
    >
      {removes ? (
        <>
          {goes.length > 0 && <p>These lines will be removed too:</p>}
          {goes.length > 0 && list(goes)}
          {stays.length > 0 && <p>These lines stay, because the file belongs to one PC. Change them yourself:</p>}
          {stays.length > 0 && list(stays)}
          <p>Undo brings these lines back only until you close the project or change the file outside the app.</p>
        </>
      ) : (
        <>
          <p>Remove it only if no other MechMesh is open with this project.</p>
          <p className="said">{visible(refusal.text)}</p>
        </>
      )}
      {message !== null && message !== refusal.text && <p>{visible(message)}</p>}
    </Ask>
  )
}
