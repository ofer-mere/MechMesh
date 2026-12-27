import { useState } from 'react'
import { visible } from '../map/visible'
import type { Finding } from '../shared/findings.gen'
import { Ask } from './Ask'
import { useEditStore } from './edit-store'
import { useStore } from './store'

/** The file beside the project that holds the places of the boxes. */
export const LAYOUT = /[\\/](project\.layout\.yaml)$/

/** What the checker said about a drawing that cannot be read. null: it can be read, or nothing can be changed here. */
export function useLayoutTrouble(): Finding | null {
  const finding = useStore((s) => s.findings?.findings.find((f) => f.level === 'error' && LAYOUT.test(f.file ?? '')))
  const placed = useStore((s) => (s.view?.layout.parts.length ?? 0) + (s.view?.layout.links.length ?? 0) > 0)
  const editable = useEditStore((s) => s.editable)
  return finding && !placed && editable ? finding : null
}

/** Such a drawing stops every change of it, and the project itself may be fine. This is the way out. */
export function LayoutTrouble({ finding }: { finding: Finding }) {
  const [asks, setAsks] = useState(false)
  const file = LAYOUT.exec(finding.file ?? '')?.[1] ?? ''
  const forget = () => {
    setAsks(false)
    // An edit of the drawing alone does not check the project again, and what the checker said about the file is old then.
    const off = useEditStore.subscribe((now, before) => {
      if (!before.running || now.running) return
      off()
      if (now.message === null) void useStore.getState().checkAgain()
    })
    useEditStore.getState().apply([{ place: { forget: true } }])
  }
  return (
    <div className="refused layout-trouble" role="alert">
      <div>
        <p>The drawing cannot be read, so no box can be moved and no part can be added.</p>
        <p>{visible(file)}{finding.line === null ? '' : `, line ${finding.line}`}: {visible(finding.text)}</p>
        <p>Correct the file and press “Check again”, or give the drawing up:</p>
        <p><button type="button" className="button danger" onClick={() => { setAsks(true) }}>Throw the drawing away and arrange again</button></p>
      </div>
      {asks && (
        <Ask title="Throw the drawing away?" no="Keep the file" yes="Throw it away" onNo={() => { setAsks(false) }} onYes={forget}>
          <p>The places of all boxes in {visible(file)} are lost, and the app arranges the boxes again. Nothing of the project itself changes.</p>
        </Ask>
      )}
    </div>
  )
}
