import { useMemo, useState } from 'react'
import { hiddenBy, linkHasNode } from '../map/drawing'
import { PROJECT, type Thing } from '../map/things'
import { kindOf, motionWords, nameOf, realismWords, SHAPE, WAY } from '../map/words'
import { visible } from '../map/visible'
import type { Finding } from '../shared/findings.gen'
import type { Link, Part, Port, SystemView } from '../shared/system-view.gen'
import { useDrawStore } from './draw-store'
import { useEditStore } from './edit-store'
import { Mark, Meter } from './Mark'
import { CopiesSwitch, DeleteButton, Title } from './panel/Actions'
import { Fields } from './panel/Fields'
import { groupsOf, namedKey } from './panel/values'
import { subject, usePanel } from './panel/panel-store'
import './panel.css'
import { partOfPort, useStore } from './store'

function Realism({ of }: { of: Part | Link }) {
  const words = realismWords(of.way, of.realism)
  const r = of.realism
  return (
    <section>
      <h3>How realistic</h3>
      <p className="realism">
        {r && <Meter lowest={r.lowest} highest={r.highest} />}
        {visible(words.model)}
        {words.checked && `, ${visible(words.checked)}`}
      </p>
      {of.way && <p>Runs as {visible(WAY[of.way.kind])}.</p>}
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
      {r && r.not_modelled.length > 0 && <p>Not modelled: {visible(r.not_modelled.join(', '))}.</p>}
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

/** `on`: the part whose values are changed. For all copies at once it is the counted name. */
function PortFacts({ part, on, port, open, linkOf, findings }: { part: Part; on: string; port: Port; open: boolean; linkOf: Link | undefined; findings: readonly Finding[] }) {
  return (
    <details open={open}>
      <summary>
        <span>{visible(port.name)}</span>
        <small>{visible(port.type)}</small>
      </summary>
      <p>
        {linkOf ? <>On <Go to={{ kind: 'link', path: linkOf.path }}>{visible(nameOf(linkOf))}</Go></> : 'No link uses this port'}
        {port.role && <>. It is the {visible(port.role)}</>}
        {port.label && <>. Printed on the case: {visible(port.label)}</>}
        {port.stands_for && <>. Inside: {visible(port.stands_for.part.slice(part.path.length + 1))}.{visible(port.stands_for.port)}</>}
      </p>
      <Fields on={{ kind: 'port', path: `${on}.${port.name}` }} facts={port.values} findings={findings} />
      {port.not_known.length > 0 && <p>Nobody found: {visible(port.not_known.join(', '))}.</p>}
    </details>
  )
}

export function Card({ view, findings }: { view: SystemView; findings: readonly Finding[] }) {
  const { chosen, finding, choose, opened, toggleAssembly } = useStore()
  const { editable, why, values, library } = useEditStore()
  const allOf = usePanel((s) => s.allOf)
  const ofProject = useMemo(() => (editable ? groupsOf(values, library, PROJECT) : null), [editable, values, library])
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

  const on = subject(view, chosen, allOf)
  const looking = !editable ? why : values?.complete === false ? 'The values of this project cannot be shown one by one, so they cannot be changed here.' : null
  const facts = part?.settings ?? link?.settings ?? []
  const shows = library?.classes.find((c) => c.id === link?.class)?.shows_realism ?? true

  return (
    <aside className="card" aria-label="About the chosen thing" key={`${chosen.kind}:${chosen.path}`}>
      <button type="button" className="shut" aria-label="Close" title="Close (Esc)" onClick={() => { choose(null) }}>
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="m2 2 8 8m0-8-8 8" /></svg>
      </button>
      {part && (
        <>
          <Title on={on} shown={on.path === part.path ? nameOf(part) : `all of ${on.path}`} />
          <p className="kind">{visible(kindOf(part))}</p>
          {part.summary && <p>{visible(part.summary)}.</p>}
        </>
      )}
      {link && (
        <>
          <Title on={on} shown={nameOf(link)} />
          <p className="kind">{visible(link.type_name) ?? `${visible(link.type)} was not found`}</p>
          {link.summary && <p>{visible(link.summary)}.</p>}
        </>
      )}
      {body && (
        <>
          <Title on={on} shown={nameOf({ path: body.path, label: null })} />
          <p className="kind">Body</p>
        </>
      )}
      {chosen.kind === 'project' && (
        <>
          <Title on={on} shown={view.project.name ?? 'The project file'} />
          <p className="kind">The whole project</p>
          {view.project.description && <p>{visible(view.project.description)}.</p>}
        </>
      )}

      {editable && part?.copy_of && <CopiesSwitch part={part} />}
      {editable && chosen.kind !== 'project' && <DeleteButton on={on} />}
      {looking !== null && <p className="look-only">{visible(looking)}</p>}

      {mine.length > 0 && (
        <section className="mine">
          {mine.map(({ f, number }) => (
            <div key={number} className={number === finding ? 'current' : ''}>
              <Mark level={f.level} />
              <p>
                {chosen.kind === 'project' && f.place && <strong>{visible(f.place)} </strong>}
                <Long text={f.text} />
                <small>
                  {visible(f.rule)}
                  {f.variant !== null && `, with variant ${visible(f.variant)}`}
                  {f.line !== null && `, line ${f.line}`}
                </small>
                <Named finding={f} name={chosen.kind === 'project' ? null : namedKey(f.text, ofProject)} />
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
            <div><dt>name</dt><dd>{visible(part.path)}</dd></div>
            <div><dt>type</dt><dd>{visible(part.type)}</dd></div>
            {part.copy_of && <div><dt>copy</dt><dd>number {part.copy_of.number} of {visible(part.copy_of.path)}</dd></div>}
            {!editable && part.body !== null && <div><dt>sits on</dt><dd>{view.bodies.some((b) => b.path === part.body) ? <Go to={{ kind: 'body', path: part.body }}>{visible(part.body)}</Go> : visible(part.body)}</dd></div>}
          </dl>
          <Settings on={on} facts={facts} findings={findings} />
          {part.ports.length > 0 && (
            <section>
              <h3>Ports</h3>
              {part.ports.map((p) => (
                <PortFacts key={p.name} part={part} on={on.path} port={p} findings={findings} open={chosen.kind === 'port' && chosen.path === `${part.path}.${p.name}`} linkOf={linkAt(part.path, p)} />
              ))}
            </section>
          )}
          {part.kind !== 'assembly' && part.kind !== 'not-found' && <Realism of={part} />}
        </>
      )}
      {link && (
        <>
          <dl className="values">
            <div><dt>name</dt><dd>{visible(link.path)}</dd></div>
            <div><dt>shape</dt><dd>{visible(SHAPE[link.shape])}</dd></div>
            <div><dt>type</dt><dd>{visible(link.type)}</dd></div>
          </dl>
          <section>
            <h3>Joins</h3>
            <ul className="ends">
              {link.ends.map((e, i) => (
                <li key={i}>
                  <Go to={{ kind: 'port', path: `${e.part}.${e.port}` }}>{visible(e.part)}.{visible(e.port)}</Go>
                  {e.side !== null && <small>{visible(e.side)} side</small>}
                  {!e.fits && <small className="bad">does not fit</small>}
                  <PlugElsewhere link={link} end={i} />
                </li>
              ))}
              {link.lost_ends.map((e) => <li key={e}>{visible(e)} <small className="bad">does not exist</small></li>)}
            </ul>
          </section>
          <Settings on={on} facts={facts} findings={findings} />
          {shows && <Realism of={link} />}
        </>
      )}
      {body && (
        <dl className="values">
          <div><dt>motion</dt><dd>{visible(motionWords(body))}</dd></div>
          {body.moved_by !== null && <div><dt>moved by</dt><dd>{view.parts.some((p) => p.path === body.moved_by) ? <Go to={{ kind: 'part', path: body.moved_by }}>{visible(body.moved_by)}</Go> : visible(body.moved_by)}</dd></div>}
          {body.attached_to !== null && <div><dt>rides on</dt><dd>{visible(body.attached_to)}</dd></div>}
        </dl>
      )}
      {body && <Settings on={on} facts={[]} findings={findings} />}
      {chosen.kind === 'project' && (
        <>
          <dl className="values">
            <div><dt>file</dt><dd>{visible(view.project.file)}</dd></div>
            {view.readable && <div><dt>holds</dt><dd>{view.parts.length} parts, {view.links.length} links, {view.bodies.length} bodies</dd></div>}
            {view.variants.length > 0 && <div><dt>variants</dt><dd>{visible(view.variants.join(', '))}</dd></div>}
            {view.scenarios.length > 0 && <div><dt>scenarios</dt><dd>{visible(view.scenarios.join(', '))}</dd></div>}
          </dl>
          <Settings on={on} facts={[]} findings={findings} open />
        </>
      )}
    </aside>
  )
}

/** What dragging the end of a cable on the map does, for the keyboard. */
function PlugElsewhere({ link, end }: { link: Link; end: number }) {
  const editable = useEditStore((s) => s.editable)
  const [from, stays] = [link.ends[end], link.ends[1 - end]].map((e) => e && `${e.part}.${e.port}`)
  if (!editable || linkHasNode(link) || link.inside !== null || from === undefined || stays === undefined) return null
  return (
    <button type="button" className="go plug" aria-label={`Plug the end at ${visible(from)} into another port`} title="Plug this end into another port. The cable keeps its values" onClick={() => { useDrawStore.getState().openList(stays, { link: link.path, type: link.type, from }) }}>
      Plug elsewhere…
    </button>
  )
}

/** The values of the thing itself. Without any, nothing is drawn. */
function Settings(props: React.ComponentProps<typeof Fields>) {
  const editable = useEditStore((s) => s.editable && s.values?.complete === true)
  if (!editable && props.facts.length === 0) return null
  return (
    <section>
      <h3>{editable ? 'Values' : 'Settings'}</h3>
      <Fields {...props} />
    </section>
  )
}

/** A finding here can name a value of the whole project. Then a click leads to that value. */
function Named({ finding, name }: { finding: Finding; name: string | null }) {
  if (name === null || finding.on.kind === 'project') return null
  return <Go to={PROJECT}>Set {visible(name)}</Go>
}

/** Some findings name every part of a project. They start short. */
function Long({ text }: { text: string }) {
  const [all, setAll] = useState(false)
  if (text.length <= 260 || all) return visible(text)
  return (
    <>
      {visible(text.slice(0, 200))}…{' '}
      <button type="button" className="go" onClick={() => { setAll(true) }}>
        Show all
      </button>
    </>
  )
}
