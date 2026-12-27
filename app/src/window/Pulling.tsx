import { keyOf, VERDICTS, type Verdict } from '../map/verdicts'
import { visible } from '../map/visible'
import { useDrawStore, useVerdicts } from './draw-store'

/** Each verdict has its own shape, so that colour is never needed to tell them apart. */
const SHAPE: Record<Verdict, React.ReactNode> = {
  fits: (
    <>
      <circle className="solid" cx="8" cy="8" r="7.2" />
      <path className="cut" d="m4.7 8.3 2.3 2.3 4.3-4.9" />
    </>
  ),
  mistake: (
    <>
      <path className="solid" d="M8 .8 15.4 14.8H.6z" />
      <path className="cut" d="M5.4 9h5.2M5.4 11.8h5.2M9.8 7.2 6.4 13.4" />
    </>
  ),
  no: (
    <>
      <circle className="hollow" cx="8" cy="8" r="6.4" />
      <path className="stroke" d="m3.6 12.4 8.8-8.8" />
    </>
  ),
}

export function Sign({ verdict }: { verdict: Verdict }) {
  return (
    <svg className={`sign ${verdict}`} data-verdict={verdict} viewBox="0 0 16 16" role="img" aria-label={visible(VERDICTS[verdict])}>
      {SHAPE[verdict]}
    </svg>
  )
}

/** The line that follows the mouse, and what the checker says about the place under it. */
export function Pulling() {
  const pull = useDrawStore((s) => s.pull)
  const verdicts = useVerdicts()
  if (!pull) return null
  const { from, to, over, dropped } = pull
  const judged = over && verdicts?.get(keyOf(over))
  const hopeless = !over && verdicts !== null && [...verdicts.values()].every((v) => v.verdict === 'no')
  const waits = dropped && !judged
  const words = judged ? VERDICTS[judged.verdict] : dropped ? 'Asking the checker…' : hopeless ? 'Nothing in this project can be joined to this port. Each place says why' : null
  const left = to.x > window.innerWidth - 360
  return (
    <div className="pulling">
      <svg aria-hidden="true">
        <path className={`pull-line ${judged?.verdict ?? ''}`} d={`M${from.x} ${from.y}L${to.x} ${to.y}`} />
        <circle className={`pull-end ${judged?.verdict ?? ''}`} cx={to.x} cy={to.y} r="5" />
      </svg>
      {words !== null && (
        <div className={`pull-words ${judged?.verdict ?? ''}`} role="status" style={{ top: Math.min(to.y + 18, window.innerHeight - 110), ...(left ? { right: window.innerWidth - to.x + 14 } : { left: to.x + 18 }) }}>
          {judged && <Sign verdict={judged.verdict} />}
          {waits && (
            <svg className="sign waits" data-testid="waits" viewBox="0 0 16 16" aria-hidden="true">
              <circle className="hollow" cx="8" cy="8" r="6.4" />
              <path className="stroke" d="M8 4.2V8l2.6 1.8" />
            </svg>
          )}
          <p>
            <strong>{visible(words)}</strong>
            {waits && <span>Escape or a click gives this line up</span>}
            {judged?.text != null && <span>{visible(judged.text)}</span>}
          </p>
        </div>
      )}
    </div>
  )
}
