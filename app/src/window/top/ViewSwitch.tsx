import { useMemo } from 'react'
import { visible } from '../../map/visible'
import type { Started } from '../../shared/control.gen'
import { useRun } from '../run/run-store'
import { useShown, type Shown } from './shown'

const VIEWS: readonly { shown: Shown; words: string; title: string }[] = [
  { shown: 'map', words: 'Map', title: 'The parts and links of the project' },
  { shown: 'top', words: 'Top view', title: 'Where the bodies are, seen from above' },
  { shown: 'report', words: 'Report', title: 'What came of the run. It is there when the run has ended' },
]

/** The paths of the run that is shown, with their sentence. null: no body follows a written path. */
export function useMoves(): Started | null {
  const moves = useRun((s) => s.moves)
  return useMemo(() => (moves === null ? null : (JSON.parse(moves) as Started)), [moves])
}

/** From the first run on: the three views, and the sentence about written paths, which stays in sight in all of them. */
export function ViewSwitch() {
  const hasRun = useRun((s) => s.engine !== 'none' || s.state !== null)
  const { shown, show } = useShown()
  const moves = useMoves()
  if (!hasRun) return null
  return (
    <>
      {moves && <p className="about-paths" data-testid="about-paths">{visible(moves.about_paths)}</p>}
      <div className="views" role="group" aria-label="What is shown">
        {VIEWS.map((v) => (
          <button key={v.shown} type="button" className="button" aria-pressed={shown === v.shown} title={visible(v.title)} onClick={() => { show(v.shown) }}>
            {visible(v.words)}
          </button>
        ))}
      </div>
    </>
  )
}
