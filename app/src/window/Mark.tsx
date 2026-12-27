import { LEVELS, type Level } from '../map/words'
import { visible } from '../map/visible'

/** The sign of a level. Each level has its own shape, so that colour is never needed to tell them apart. */
const SHAPE: Record<Level, React.ReactNode> = {
  error: (
    <>
      <path className="solid" d="M5 .8h6L15.2 5v6L11 15.2H5L.8 11V5z" />
      <path className="cut" d="m5.4 5.4 5.2 5.2m0-5.2-5.2 5.2" />
    </>
  ),
  warning: (
    <>
      <path className="solid" d="M8 1 15.4 14.6H.6z" />
      <path className="cut" d="M8 6v4.2m0 1.9v.3" />
    </>
  ),
  'not-checked': (
    <>
      <circle className="hollow" cx="8" cy="8" r="6.7" />
      <path className="stroke" d="M6 6.4c0-2.7 4.1-2.7 4.1 0 0 1.5-2.1 1.5-2.1 3.1m0 1.9v.3" />
    </>
  ),
  placeholder: (
    <>
      <rect className="hollow dashed" x="1.6" y="1.6" width="12.8" height="12.8" rx="2" />
      <path className="stroke" d="M4.6 8.8c1.2-2.2 2.4-2.2 3.4-.8s2.2 1.4 3.4-.8" />
    </>
  ),
  notice: (
    <>
      <circle className="hollow" cx="8" cy="8" r="6.7" />
      <path className="stroke" d="M8 7.4v4m0-6.9v.3" />
    </>
  ),
  accepted: (
    <>
      <circle className="hollow" cx="8" cy="8" r="6.7" />
      <path className="stroke" d="m4.9 8.3 2.2 2.2 4-4.6" />
    </>
  ),
}

export function Mark({ level, count, title }: { level: Level; count?: number; title?: string }) {
  const one = LEVELS.find((l) => l.level === level)?.one ?? level
  return (
    <span className={`mark ${level}`} data-level={level} title={visible(title) ?? visible(one)}>
      <svg viewBox="0 0 16 16" role="img" aria-label={visible(one)}>
        {SHAPE[level]}
      </svg>
      {count !== undefined && count > 1 && <span className="count">{count}</span>}
    </span>
  )
}

const STEPS = ['none', 'placeholder', 'traffic', 'behaviour']

/** Three steps that show how much is modelled. The words always stand beside it. */
export function Meter({ lowest, highest }: { lowest: string; highest: string }) {
  return (
    <svg className="meter" viewBox="0 0 17 10" aria-hidden="true">
      {[1, 2, 3].map((n) => (
        <rect key={n} className={n <= STEPS.indexOf(lowest) ? 'full' : n <= STEPS.indexOf(highest) ? 'half' : 'empty'} x={(n - 1) * 6 + 0.5} y={9.5 - n * 3} width="4" height={n * 3} />
      ))}
    </svg>
  )
}
