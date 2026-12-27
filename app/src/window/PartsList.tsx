import { useEffect, useMemo, useRef, useState } from 'react'
import { realismWords } from '../map/words'
import type { PartType } from '../map/putting'
import { visible } from '../map/visible'
import { useDrawStore } from './draw-store'
import { useEditStore } from './edit-store'
import { Meter } from './Mark'

/** What a dragged part carries. Another program cannot give us a part by chance, and an unknown one is not added. */
export const PART_TYPE = 'application/x-mechmesh-part'

const title = (word: string) => word.charAt(0).toUpperCase() + word.slice(1).replaceAll('-', ' ')

/** All parts that this project can use, as the library answers. The groups are those of the answer too. */
export function PartsList() {
  const editable = useEditStore((s) => s.editable)
  const library = useEditStore((s) => s.library)
  const add = useDrawStore((s) => s.add)
  const [open, setOpen] = useState(true)
  const [search, setSearch] = useState('')
  const [at, setAt] = useState(0)
  const list = useRef<HTMLDivElement>(null)

  const groups = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean)
    const found = (library?.parts ?? []).filter((p) => {
      const text = `${p.name} ${p.type} ${p.summary ?? ''} ${p.maker ?? ''} ${p.group}`.toLowerCase()
      return words.every((w) => text.includes(w))
    })
    const all = new Map<string, PartType[]>()
    for (const p of found.sort((a, b) => a.group.localeCompare(b.group) || a.name.localeCompare(b.name))) all.set(p.group, [...(all.get(p.group) ?? []), p])
    return [...all]
  }, [library, search])
  const order = groups.flatMap(([, parts]) => parts)
  const here = Math.min(at, order.length - 1)
  useEffect(() => {
    list.current?.querySelector(`#part-type-${here}`)?.scrollIntoView({ block: 'nearest' })
  }, [here])
  if (!editable) return null

  const onKey = (e: React.KeyboardEvent) => {
    const to = { ArrowDown: here + 1, ArrowUp: here - 1 }[e.key]
    const one = order[here]
    if (to !== undefined) setAt(Math.max(0, Math.min(order.length - 1, to)))
    else if (e.key === 'Enter' && one) add?.(one.type)
    else return
    e.preventDefault()
  }

  return (
    <section className={`library${open ? '' : ' folded'}`} aria-label="Parts that can be added">
      <h2>
        <button type="button" aria-expanded={open} onClick={() => { setOpen(!open) }}>
          <span aria-hidden="true">{open ? '▾' : '▸'}</span> Parts
        </button>
        {open && <small>Drag one to the map</small>}
      </h2>
      {open && (
        <>
          <input type="search" placeholder="Search. Enter adds the marked part" aria-label="Search the parts" role="combobox" aria-expanded aria-controls="part-types" aria-activedescendant={here >= 0 ? `part-type-${here}` : undefined} value={search} onChange={(e) => { setSearch(e.target.value); setAt(0) }} onKeyDown={onKey} />
          <div ref={list} id="part-types" className="types" role="listbox" aria-label="Parts">
            {library === null && <p>The parts of the library are not there yet.</p>}
            {library !== null && order.length === 0 && <p>No part has these words.</p>}
            {groups.map(([group, parts]) => (
              <div role="group" aria-label={visible(title(group))} key={group}>
                <h3>{visible(title(group))}</h3>
                {parts.map((p) => {
                  const n = order.indexOf(p)
                  return (
                    <div
                      key={p.type}
                      id={`part-type-${n}`}
                      role="option"
                      aria-selected={n === here}
                      className="type"
                      data-type={p.type}
                      draggable
                      onDragStart={(e) => {
                        e.dataTransfer.setData(PART_TYPE, p.type)
                        e.dataTransfer.effectAllowed = 'copy'
                      }}
                      onClick={() => { setAt(n) }}
                      onDoubleClick={() => { add?.(p.type) }}
                    >
                      <strong>{visible(p.name)}</strong>
                      {p.summary !== null && <span>{visible(p.summary)}</span>}
                      <small className="realism">
                        {p.realism && <Meter lowest={p.realism.lowest} highest={p.realism.highest} />}
                        {p.realism ? visible(realismWords(null, p.realism).model) : 'not known'}
                        {p.placeholder_values && ', invented values'}
                      </small>
                    </div>
                  )
                })}
              </div>
            ))}
          </div>
        </>
      )}
    </section>
  )
}
