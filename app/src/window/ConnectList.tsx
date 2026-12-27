import { useEffect, useMemo, useRef, useState } from 'react'
import { portHint } from '../map/words'
import { ORDER, VERDICTS } from '../map/verdicts'
import type { SystemView } from '../shared/system-view.gen'
import { useDrawStore, useVerdicts } from './draw-store'
import { useEditStore } from './edit-store'
import { Sign } from './Pulling'
import { partOfPort } from './store'

/** "Connect to…": the same question and the same answer as with the mouse, as a list for the keyboard. `path`: a part or a port. */
export function ConnectList({ view, path }: { view: SystemView; path: string }) {
  const part = view.parts.find((p) => p.path === path) ?? view.parts.find((p) => p.path === partOfPort(path))
  const [port, setPort] = useState(() => (part && part.path === path ? (part.ports[0] ? `${path}.${part.ports[0].name}` : null) : path))
  const [search, setSearch] = useState('')
  const [at, setAt] = useState(0)
  const dialog = useRef<HTMLDialogElement>(null)
  const { closeList, join } = useDrawStore()
  const [asked, setAsked] = useState<string | null>(null) // the port whose question has ended, with an answer or without
  const failed = asked === port
  const verdicts = useVerdicts()

  useEffect(() => {
    dialog.current?.showModal()
  }, [])
  useEffect(() => {
    if (port === null) return
    let mine = true
    void useEditStore.getState().dragStart(port).then(() => { if (mine) setAsked(port) })
    return () => { mine = false }
  }, [port])
  const rows = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean)
    return [...(verdicts ?? [])]
      .map(([key, judged]) => ({ kind: key.startsWith('link:') ? ('link' as const) : ('port' as const), path: key.slice(key.indexOf(':') + 1), judged }))
      .filter((r) => words.every((w) => `${r.path} ${VERDICTS[r.judged.verdict]}`.toLowerCase().includes(w)))
      .sort((a, b) => ORDER.indexOf(a.judged.verdict) - ORDER.indexOf(b.judged.verdict))
  }, [verdicts, search])
  const here = Math.min(at, rows.length - 1)
  useEffect(() => {
    document.getElementById(`end-${here}`)?.scrollIntoView({ block: 'nearest' })
  }, [here])

  const take = (n: number) => {
    const row = rows[n]
    if (row && port !== null && join(port, { kind: row.kind, path: row.path }, null)) closeList()
    else setAt(n) // the sentence of the row says why not
  }
  const onKey = (e: React.KeyboardEvent) => {
    e.stopPropagation() // Escape closes the list, not the card behind it
    const to = { ArrowDown: here + 1, ArrowUp: here - 1 }[e.key]
    if (to !== undefined) setAt(Math.max(0, Math.min(rows.length - 1, to)))
    else if (e.key === 'Enter' && e.target instanceof HTMLInputElement) take(here)
    else return
    e.preventDefault()
  }

  return (
    <dialog ref={dialog} className="connect" aria-label="Connect to" onClose={closeList} onKeyDown={onKey}>
      <header>
        <h2>Connect</h2>
        {part && (
          <select aria-label="Port" value={port ?? ''} onChange={(e) => { setPort(e.target.value); setAsked(null); setAt(0) }}>
            {part.ports.map((p) => (
              <option key={p.name} value={`${part.path}.${p.name}`}>{part.path}.{p.name} ({portHint(p)})</option>
            ))}
          </select>
        )}
        <h2>to</h2>
        <button type="button" className="button" onClick={closeList}>Close</button>
      </header>
      {port === null ? (
        <p>This part has no ports.</p>
      ) : (
        <>
          <input autoFocus type="search" placeholder="Search a port, a bus or a radio channel" aria-label="Search" role="combobox" aria-expanded aria-controls="ends-list" aria-activedescendant={here >= 0 ? `end-${here}` : undefined} value={search} onChange={(e) => { setSearch(e.target.value); setAt(0) }} />
          {verdicts === null && <p role="status">{failed ? 'The checker gave no answer.' : 'Asking the checker…'}</p>}
          {verdicts !== null && rows.length === 0 && <p role="status">{search ? 'Nothing has this name.' : 'There is nothing else in this project yet.'}</p>}
          <ul id="ends-list" role="listbox" aria-label="Possible ends">
            {rows.map(({ kind, path: end, judged }, n) => (
              <li key={`${kind}:${end}`} id={`end-${n}`} role="option" aria-selected={n === here} aria-disabled={judged.verdict === 'no'} className={`verdict ${judged.verdict}`} data-end-of={end} onClick={() => { take(n) }}>
                <Sign verdict={judged.verdict} />
                <strong>{end}</strong>
                <span>{judged.text ?? VERDICTS[judged.verdict]}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </dialog>
  )
}
