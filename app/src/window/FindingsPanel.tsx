import { useEffect, useMemo, useRef, useState } from 'react'
import { LEVELS, MEANING } from '../map/words'
import { visible } from '../map/visible'
import type { Finding, Findings } from '../shared/findings.gen'
import { LAYOUT } from './LayoutTrouble'
import { Mark } from './Mark'
import { useStore } from './store'

const placeWords = (f: Finding) => f.place || (f.line !== null ? `Line ${f.line}${LAYOUT.test(f.file ?? '') ? ` of ${LAYOUT.exec(f.file ?? '')?.[1] ?? ''}` : ''}` : 'The whole project')

export function FindingsPanel({ findings }: { findings: Findings }) {
  const { finding: shown, show } = useStore()
  const groups = useMemo(
    () => LEVELS.map((l) => ({ ...l, list: findings.findings.map((finding, number) => ({ finding, number })).filter((x) => x.finding.level === l.level) })).filter((g) => g.list.length > 0),
    [findings],
  )
  const order = useMemo(() => groups.flatMap((g) => g.list.map((x) => x.number)), [groups])
  const [at, setAt] = useState(0) // where the arrow keys stand
  const list = useRef<HTMLDivElement>(null)
  const here = order[Math.min(at, order.length - 1)]

  useEffect(() => {
    if (list.current?.contains(document.activeElement)) document.getElementById(`finding-${here}`)?.scrollIntoView({ block: 'nearest' })
  }, [here])

  const onKey = (e: React.KeyboardEvent) => {
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: order.length - 1 }[e.key]
    if (to !== undefined) setAt(Math.max(0, Math.min(order.length - 1, to)))
    else if ((e.key === 'Enter' || e.key === ' ') && here !== undefined) show(here)
    else return
    e.preventDefault()
  }

  return (
    <nav className="findings" aria-label="Findings of the checker">
      <h2>What the checker found</h2>
      {order.length === 0 ? (
        <p className="empty">Nothing. The checker found nothing to report.</p>
      ) : (
        <div ref={list} className="list" role="listbox" tabIndex={0} aria-label="Findings. Arrow keys move, Enter shows the place on the map" aria-activedescendant={here === undefined ? undefined : `finding-${here}`} onKeyDown={onKey}>
          {groups.map((g) => (
            <div role="group" aria-labelledby={`group-${g.level}`} key={g.level}>
              <h3 id={`group-${g.level}`} title={visible(MEANING[g.level])}>
                <Mark level={g.level} />
                {visible(g.title)}
                <span className="number">{g.list.length}</span>
              </h3>
              {g.list.map(({ finding: f, number }) => (
                <div
                  key={number}
                  id={`finding-${number}`}
                  data-finding={number}
                  role="option"
                  aria-selected={shown === number}
                  className={`finding${here === number ? ' here' : ''}`}
                  onClick={() => {
                    setAt(order.indexOf(number))
                    show(number)
                  }}
                >
                  <div className="place">
                    {visible(placeWords(f))}
                    {f.variant !== null && <span className="variant">variant {visible(f.variant)}</span>}
                  </div>
                  <div className="text">{visible(f.text)}</div>
                </div>
              ))}
            </div>
          ))}
        </div>
      )}
    </nav>
  )
}
