import type { Value } from '../../shared/system-view.gen'

const FROM: Record<Value['from'], string> = {
  project: 'written in the project',
  assembly: 'written in the assembly',
  type: 'factory value',
  setting: 'follows from a setting',
}

/** Values that can only be looked at. */
export function Facts({ values }: { values: readonly Value[] }) {
  if (values.length === 0) return null
  return (
    <dl className="values">
      {values.map((v) => (
        <div key={v.name} data-fact={v.name}>
          <dt>{v.name}</dt>
          <dd>
            <span>{v.text}</span>
            <small>{v.invented ? 'invented' : FROM[v.from]}</small>
          </dd>
        </div>
      ))}
    </dl>
  )
}
