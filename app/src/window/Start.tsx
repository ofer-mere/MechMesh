import { countLine } from '../map/words'
import { visible } from '../map/visible'
import { useEditStore } from './edit-store'
import { Messages } from './panel/Editing'
import { useStore } from './store'

export function Start() {
  const { first, problem, busy, open, chooseFolder } = useStore()
  const { newProject } = useEditStore()
  const examples = first?.examples ?? []
  const systems = examples.filter((e) => !e.name.startsWith('broken-'))
  const broken = examples.filter((e) => e.name.startsWith('broken-'))
  const list = (all: typeof examples) => (
    <ul>
      {all.map((e) => (
        <li key={e.folder}>
          <button type="button" data-example={e.name} disabled={busy} onClick={() => void open(e.folder)}>
            <strong>{visible(e.name.replace(/^broken-\d+-/, '').replaceAll('-', ' '))}</strong>
            <span>{visible(e.file)}</span>
            <span className={e.counts.error ? 'has-errors' : ''}>{visible(countLine(e.counts))}</span>
          </button>
        </li>
      ))}
    </ul>
  )
  return (
    <div className="start">
      <h1>MechMesh</h1>
      <p>Open a project to see its parts, how they are joined, and what the checker found.</p>
      <div className="choose">
        <button type="button" className="button primary" disabled={busy || first === null || first.noProgram !== null} onClick={() => void chooseFolder()}>
          Open a project folder…
        </button>
        <button type="button" className="button" disabled={busy || first === null || first.noProgram !== null} onClick={() => void newProject()}>
          New project…
        </button>
        <span role="status">{busy && first !== null ? 'Checking the project. This can take up to a minute.' : first?.noProgram ? '' : 'Or drop the folder on this window. It is the folder that holds project.yaml.'}</span>
      </div>
      {problem !== null && <p role="alert">{visible(problem)}</p>}
      <Messages />
      {first !== null && first.noProgram !== null && (
        <p className="no-program">
          <strong>Your own projects cannot be opened yet.</strong> {visible(first.noProgram)} The examples below work without it.
        </p>
      )}
      {first !== null && first.recent.length > 0 && (
        <>
          <h2>Opened before</h2>
          <ul>
            {first.recent.map((r) => (
              <li key={r.folder}>
                <button type="button" data-recent={r.name} disabled={busy} onClick={() => void open(r.folder)}>
                  <strong className="as-written">{visible(r.name)}</strong>
                  <span className="path">{visible(r.folder)}</span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      <h2>Examples</h2>
      <p className="small">Prepared examples that come with the app. They are for looking only: nothing in them can be changed or run.</p>
      <h3>Example systems</h3>
      {list(systems)}
      <h3>With one mistake each</h3>
      {list(broken)}
    </div>
  )
}
