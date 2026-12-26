import { useState } from 'react'
import { hiddenBy } from '../map/drawing'
import type { Thing } from '../map/things'
import { kindOf, motionWords, nameOf, realismWords, SHAPE, WAY } from '../map/words'
import type { Finding } from '../shared/findings.gen'
import type { Link, Part, Port, SystemView, Value } from '../shared/system-view.gen'
import { Mark, Meter } from './Mark'
import { partOfPort, useStore } from './store'

const FROM: Record<Value['from'], string> = {
  project: 'written in the project',
  assembly: 'written in the assembly',
  type: 'factory value',
  setting: 'follows from a setting',
}

function Values({ values }: { values: readonly Value[] }) {
  if (values.length === 0) return null
  return (
    <dl className="values">
      {values.map((v) => (
        <div key={v.name}>
          <dt>{v.name}</dt>
          <dd>
            {v.text}
            <small>{v.invented ? 'invented' : FROM[v.from]}</small>
          </dd>
        </div>
      ))}
    </dl>
  )
}

function Realism({ of }: { of: Part | Link }) {
  const words = realismWords(of.way, of.realism)
  const r = of.realism
  return (
    <section>
      <h3>How realistic</h3>
      <p className="realism">
        {r && <Meter lowest={r.lowest} highest={r.highest} />}
        {words.model}
        {words.checked && `, ${words.checked}`}
      </p>
      {of.way && <p>Runs as {WAY[of.way.kind]}.</p>}
      {of.invented && <p>All values of this type are invented.</p>}
      {r && r.aspects.length > 0 && (
        <dl className="values">
          {r.aspects.map((a) => (
            <div key={a.name}>
              <dt>{a.name}</dt>
              <dd>{a.level}</dd>
            </div>
          ))}
        </dl>
      )}
      {r && r.not_modelled.length > 0 && <p>Not modelled: {r.not_modelled.join(', ')}.</p>}
    </section>
  )
}

/** A name that leads to another thing on the map. */
function Go({ to, children }: { to: Thing; children: React.ReactNode }) {
  const choose = useStore((s) => s.choose)
  return (
    <button type="button" className="go" onClick={() => { choose(to) }}>
      {children}
    </button>
  )
}

function PortFacts({ part, port, open, linkOf }: { part: Part; port: Port; open: boolean; linkOf: Link | undefined }) {
  return (
    <details open={open}>
      <summary>
        <span>{port.name}</span>
        <small>{port.type}</small>
      </summary>
      <p>
        {linkOf ? <>On <Go to={{ kind: 'link', path: linkOf.path }}>{nameOf(linkOf)}</Go></> : 'No link uses this port'}
        {port.role && <>. It is the {port.role}</>}
        {port.label && <>. Printed on the case: {port.label}</>}
        {port.stands_for && <>. Inside: {port.stands_for.part.slice(part.path.length + 1)}.{port.stands_for.port}</>}
      </p>
      <Values values={port.values} />
      {port.not_known.length > 0 && <p>Nobody found: {port.not_known.join(', ')}.</p>}
    </details>
  )
}

export function Card({ view, findings }: { view: SystemView; findings: readonly Finding[] }) {
  const { chosen, finding, choose, opened, toggleAssembly } = useStore()
  if (!chosen) return null

  const onPart = chosen.kind === 'port' ? partOfPort(chosen.path) : chosen.kind === 'part' ? chosen.path : null
  const part = view.parts.find((p) => p.path === onPart)
  const link = chosen.kind === 'link' ? view.links.find((l) => l.path === chosen.path) : undefined
  const body = chosen.kind === 'body' ? view.bodies.find((b) => b.path === chosen.path) : undefined
  const mine = findings
    .map((f, number) => ({ f, number }))
    .filter(({ f }) =>
      part ? (f.on.kind === 'part' && f.on.path === part.path) || (f.on.kind === 'port' && partOfPort(f.on.path) === part.path) : f.on.kind === chosen.kind && f.on.path === chosen.path,
    )
  const inside = part?.kind === 'assembly' ? findings.filter((f) => f.on.kind !== 'project' && f.on.path.startsWith(`${part.path}/`)).length : 0
  const linkAt = (p: string, port: Port) => {
    const real = port.stands_for ?? { part: p, port: port.name }
    return view.links.find((l) => l.ends.some((e) => e.part === real.part && e.port === real.port))
  }

  return (
    <aside className="card" aria-label="About the chosen thing" key={`${chosen.kind}:${chosen.path}`}>
      <button type="button" className="shut" aria-label="Close" title="Close (Esc)" onClick={() => { choose(null) }}>
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="m2 2 8 8m0-8-8 8" /></svg>
      </button>
      {part && (
        <>
          <h2>{nameOf(part)}</h2>
          <p className="kind">{kindOf(part)}</p>
          {part.summary && <p>{part.summary}.</p>}
        </>
      )}
      {link && (
        <>
          <h2>{nameOf(link)}</h2>
          <p className="kind">{link.type_name ?? `${link.type} was not found`}</p>
          {link.summary && <p>{link.summary}.</p>}
        </>
      )}
      {body && (
        <>
          <h2>{nameOf({ path: body.path, label: null })}</h2>
          <p className="kind">Body</p>
        </>
      )}
      {chosen.kind === 'project' && (
        <>
          <h2>{view.project.name ?? 'The project file'}</h2>
          <p className="kind">The whole project</p>
          {view.project.description && <p>{view.project.description}.</p>}
        </>
      )}

      {mine.length > 0 && (
        <section className="mine">
          {mine.map(({ f, number }) => (
            <div key={number} className={number === finding ? 'current' : ''}>
              <Mark level={f.level} />
              <p>
                {chosen.kind === 'project' && f.place && <strong>{f.place} </strong>}
                <Long text={f.text} />
                <small>
                  {f.rule}
                  {f.variant !== null && `, with variant ${f.variant}`}
                  {f.line !== null && `, line ${f.line}`}
                </small>
              </p>
            </div>
          ))}
        </section>
      )}

      {part && (
        <>
          {part.kind === 'assembly' && hiddenBy(part.path, opened) === null && (
            <p>
              <button type="button" className="button" onClick={() => { toggleAssembly(part.path) }}>
                {opened.assemblies.has(part.path) ? 'Close it' : 'Show what is inside'}
              </button>
              {inside > 0 && ` ${inside} ${inside === 1 ? 'finding' : 'findings'} inside`}
            </p>
          )}
          <dl className="values">
            <div><dt>name</dt><dd>{part.path}</dd></div>
            <div><dt>type</dt><dd>{part.type}</dd></div>
            {part.copy_of && <div><dt>copy</dt><dd>number {part.copy_of.number} of {part.copy_of.path}</dd></div>}
            {part.body !== null && <div><dt>sits on</dt><dd>{view.bodies.some((b) => b.path === part.body) ? <Go to={{ kind: 'body', path: part.body }}>{part.body}</Go> : part.body}</dd></div>}
          </dl>
          {part.kind !== 'assembly' && part.kind !== 'not-found' && <Realism of={part} />}
          {part.settings.length > 0 && (
            <section>
              <h3>Settings</h3>
              <Values values={part.settings} />
            </section>
          )}
          {part.ports.length > 0 && (
            <section>
              <h3>Ports</h3>
              {part.ports.map((p) => (
                <PortFacts key={p.name} part={part} port={p} open={chosen.kind === 'port' && chosen.path === `${part.path}.${p.name}`} linkOf={linkAt(part.path, p)} />
              ))}
            </section>
          )}
        </>
      )}
      {link && (
        <>
          <dl className="values">
            <div><dt>name</dt><dd>{link.path}</dd></div>
            <div><dt>shape</dt><dd>{SHAPE[link.shape]}</dd></div>
            <div><dt>type</dt><dd>{link.type}</dd></div>
          </dl>
          <section>
            <h3>Joins</h3>
            <ul className="ends">
              {link.ends.map((e, i) => (
                <li key={i}>
                  <Go to={{ kind: 'port', path: `${e.part}.${e.port}` }}>{e.part}.{e.port}</Go>
                  {e.side !== null && <small>{e.side} side</small>}
                  {!e.fits && <small className="bad">does not fit</small>}
                </li>
              ))}
              {link.lost_ends.map((e) => <li key={e}>{e} <small className="bad">does not exist</small></li>)}
            </ul>
          </section>
          {link.class !== 'power' && <Realism of={link} />}
          {link.settings.length > 0 && (
            <section>
              <h3>Settings</h3>
              <Values values={link.settings} />
            </section>
          )}
        </>
      )}
      {body && (
        <dl className="values">
          <div><dt>motion</dt><dd>{motionWords(body)}</dd></div>
          {body.moved_by !== null && <div><dt>moved by</dt><dd>{view.parts.some((p) => p.path === body.moved_by) ? <Go to={{ kind: 'part', path: body.moved_by }}>{body.moved_by}</Go> : body.moved_by}</dd></div>}
          {body.attached_to !== null && <div><dt>rides on</dt><dd>{body.attached_to}</dd></div>}
        </dl>
      )}
      {chosen.kind === 'project' && (
        <>
          <dl className="values">
            <div><dt>file</dt><dd>{view.project.file}</dd></div>
            {view.readable && <div><dt>holds</dt><dd>{view.parts.length} parts, {view.links.length} links, {view.bodies.length} bodies</dd></div>}
            {view.variants.length > 0 && <div><dt>variants</dt><dd>{view.variants.join(', ')}</dd></div>}
            {view.scenarios.length > 0 && <div><dt>scenarios</dt><dd>{view.scenarios.join(', ')}</dd></div>}
          </dl>
        </>
      )}
    </aside>
  )
}

/** Some findings name every part of a project. They start short. */
function Long({ text }: { text: string }) {
  const [all, setAll] = useState(false)
  if (text.length <= 260 || all) return text
  return (
    <>
      {text.slice(0, 200)}…{' '}
      <button type="button" className="go" onClick={() => { setAll(true) }}>
        Show all
      </button>
    </>
  )
}
