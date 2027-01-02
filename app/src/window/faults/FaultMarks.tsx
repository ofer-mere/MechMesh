import { useEffect, useMemo } from 'react'
import type { SystemView } from '../../shared/system-view.gen'
import { useRun } from '../run/run-store'
import { useStore } from '../store'
import { marksOf, rulesOf } from './marks'

/** The signs on the map for what is cut, silent, without power, pulled out or changed. It draws nothing itself. */
export function FaultMarks({ view }: { view: SystemView }) {
  const opened = useStore((s) => s.opened)
  const { state, lives, changes } = useRun()
  const links = state?.links
  const parts = state?.parts
  // State comes ten times a second. Only if a sign is different, the page gets new rules.
  const rules = useMemo(() => rulesOf(marksOf(view, opened, { ...(links ? { links } : {}), ...(parts ? { parts } : {}) }, lives, changes)), [view, opened, links, parts, lives, changes])
  useEffect(() => {
    if (rules === '') return
    const sheet = new CSSStyleSheet()
    sheet.replaceSync(rules)
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]
    return () => {
      document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet)
    }
  }, [rules])
  return null
}
