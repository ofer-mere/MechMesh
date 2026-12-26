import { countLine } from '../map/words'
import { useStore } from './store'

export function Start() {
  const { examples, problem, open } = useStore()
  const systems = examples?.filter((e) => !e.name.startsWith('broken-')) ?? []
  const broken = examples?.filter((e) => e.name.startsWith('broken-')) ?? []
  const list = (all: typeof systems) => (
    <ul>
      {all.map((e) => (
        <li key={e.folder}>
          <button type="button" data-example={e.name} onClick={() => void open(e.folder)}>
            <strong>{e.name.replace(/^broken-\d+-/, '').replaceAll('-', ' ')}</strong>
            <span>{e.file}</span>
            <span className={e.counts.error ? 'has-errors' : ''}>{countLine(e.counts)}</span>
          </button>
        </li>
      ))}
    </ul>
  )
  return (
    <div className="start">
      <h1>MechMesh</h1>
      <p>Open a project to see its parts, how they are joined, and what the checker found.</p>
      {problem !== null && <p role="alert">{problem}</p>}
      <h2>Example systems</h2>
      {list(systems)}
      <h2>Examples with one mistake each</h2>
      {list(broken)}
      <p className="small">This first version shows prepared examples. It cannot open your own project folders yet.</p>
    </div>
  )
}
