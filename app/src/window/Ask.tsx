import { useEffect, useRef } from 'react'
import { visible } from '../map/visible'

interface Asked {
  title: string
  /** The answer that changes nothing. It is the usual one. */
  no: string
  yes: string
  onNo: () => void
  onYes: () => void
  children: React.ReactNode
}

/** A question over the whole window. Nothing is done until the person answers. */
export function Ask({ title, no, yes, onNo, onYes, children }: Asked) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const shown = dialog.current
    shown?.showModal()
    return () => { shown?.close() }
  }, [])
  return (
    <dialog
      ref={dialog}
      className="question"
      aria-labelledby="question-title"
      onCancel={(e) => {
        e.preventDefault()
        onNo()
      }}
      onKeyDown={(e) => { e.stopPropagation() }} // the keys of the window behind it do nothing now
    >
      <h2 id="question-title">{visible(title)}</h2>
      {children}
      <div className="answers">
        <button type="button" className="button primary" autoFocus onClick={onNo}>
          {visible(no)}
        </button>
        <button type="button" className="button danger" onClick={onYes}>
          {visible(yes)}
        </button>
      </div>
    </dialog>
  )
}
