import { useEffect, useMemo } from 'react'
import { useRun } from './run-store'

/**
 * The sign on the map that something is on a link now: its line moves, and its name says how much is on the way.
 *
 * It adds rules for the lines and names that the map has drawn already (data-of, data-label, data-link), so the map
 * itself is not drawn again ten times in a second and knows nothing of runs.
 */
export function BusyLinks() {
  const links = useRun((s) => (s.engine === 'there' ? s.state?.links : undefined))
  const moves = useRun((s) => s.state?.phase === 'running') // while time stands still, so does the line
  const rules = useMemo(
    () =>
      Object.entries(links ?? {})
        .filter(([, c]) => c.in_flight > 0)
        .map(([path, c]) => {
          const at = CSS.escape(path)
          const id = CSS.escape(`link:${path}`)
          return `[data-of="${at}"] .wire { ${moves ? 'animation: on-the-way 0.6s linear infinite; ' : ''}stroke: var(--focus); stroke-width: 4; stroke-dasharray: 9 6; }
[data-label="${id}"]::after, [data-link="${at}"]::after { content: "● ${c.in_flight} on the way"; color: var(--focus); font-weight: 600; font-size: 11.5px; }`
        })
        .join('\n'),
    [links, moves],
  )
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
