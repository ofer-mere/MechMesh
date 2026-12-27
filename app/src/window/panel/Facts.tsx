import type { Value } from '../../shared/system-view.gen'
import { hidesSigns, visible } from '../../map/visible'

const FROM: Record<Value['from'], string> = {
  project: 'written in the project',
  assembly: 'written in the assembly',
  type: 'factory value',
  setting: 'follows from a setting',
}

/** An input holds the text itself. If a person cannot see all of it there, it stands below, written out. */
export function Unseen({ text }: { text: string }) {
  return hidesSigns(text) && <small className="unseen">This holds signs that cannot be seen: {visible(text)}</small>
}

/** Values that can only be looked at. */
export function Facts({ values }: { values: readonly Value[] }) {
  if (values.length === 0) return null
  return (
    <dl className="values">
      {values.map((v) => (
        <div key={v.name} data-fact={v.name}>
          <dt>{visible(v.name)}</dt>
          <dd>
            <span>{visible(v.text)}</span>
            <small>{v.invented ? 'invented' : visible(FROM[v.from])}</small>
          </dd>
        </div>
      ))}
    </dl>
  )
}
