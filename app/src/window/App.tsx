import { useEffect } from 'react'
import { isLarge, PROJECT } from '../map/things'
import { countLine, worst } from '../map/words'
import { visible } from '../map/visible'
import { Card } from './Card'
import { useEditStore } from './edit-store'
import { FindingsPanel } from './FindingsPanel'
import { MapView } from './MapView'
import { Mark } from './Mark'
import { PartsList } from './PartsList'
import { BusyLinks } from './run/BusyLinks'
import { FirstPage } from './run/FirstPage'
import { RunBar } from './run/RunBar'
import { RunPanel } from './run/RunPanel'
import { Editing, UndoButtons } from './panel/Editing'
import { onMenu } from './panel/panel-store'
import { Start } from './Start'
import { useStore } from './store'
import { FaultMarks } from './faults/FaultMarks'
import { Views } from './top/Views'

export function App() {
  const { view, findings, close, choose, chosen, folder, first, busy, checkedAt, problem, checkAgain, dismiss } = useStore()
  const { editable, why } = useEditStore()
  useEffect(() => {
    void useStore.getState().start()
  }, [])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') useStore.getState().choose(null)
    }
    window.addEventListener('keydown', key)
    return () => {
      window.removeEventListener('keydown', key)
    }
  }, [])
  useEffect(
    () =>
      window.mechmesh.onMenu((command) => {
        if (onMenu(command)) return
        const s = useStore.getState()
        void (command === 'open-folder' ? s.chooseFolder() : s.checkAgain())
      }),
    [],
  )
  useEffect(() => {
    // A folder dropped anywhere on the window is opened.
    const over = (e: DragEvent) => {
      if (e.dataTransfer?.types.includes('Files')) e.preventDefault()
    }
    const drop = (e: DragEvent) => {
      e.preventDefault()
      const file = e.dataTransfer?.files[0]
      if (file) void useStore.getState().drop(file)
    }
    window.addEventListener('dragover', over)
    window.addEventListener('drop', drop)
    return () => {
      window.removeEventListener('dragover', over)
      window.removeEventListener('drop', drop)
    }
  }, [])
  if (!view || !findings || folder === null) return <FirstPage><Start /></FirstPage>

  const example = first?.examples.some((e) => e.folder === folder) ?? false

  const whole = findings.findings.filter((f) => f.on.kind === 'project')
  const level = worst(whole.map((f) => f.level))
  return (
    <div className="app">
      <header className="bar">
        <button type="button" className="quiet" disabled={busy} onClick={close}>
          All projects
        </button>
        <button type="button" className="project" aria-pressed={chosen?.kind === 'project'} title="Show what is known about the whole project" onClick={() => { choose(PROJECT) }}>
          <h1>{visible(view.project.name) ?? 'This file cannot be read'}</h1>
          {level && <Mark level={level} count={whole.length} title={`${whole.length} about the whole project`} />}
        </button>
        <span className="file" title={example ? visible(view.project.file) : visible(folder)}>
          {example ? visible(view.project.file) : visible(folder)}
        </span>
        <span className="counts" data-testid="counts">{visible(countLine(findings.counts))}</span>
        {!editable && why !== null && <span className="when" data-testid="look-only" title={visible(why)}>Can only be looked at</span>}
        {!example && (
          <>
            <span className="when" role="status">
              {busy ? 'Checking…' : checkedAt && `Checked at ${checkedAt.toLocaleTimeString()}`}
            </span>
            {isLarge(view) && <span className="when">This project is large: every change takes several seconds.</span>}
            <UndoButtons />
            <button type="button" className="quiet" disabled={busy} title="Read the project again (F5)" onClick={() => void checkAgain()}>
              Check again
            </button>
          </>
        )}
      </header>
      <RunBar key={`run ${folder}`} view={view} example={example} />
      <div className="side"><PartsList /><FindingsPanel key={folder} findings={findings} /></div>
      <main>
        {view.readable ? (
          <MapView key={folder} view={view} findings={findings.findings} />
        ) : (
          <div className="nothing">
            <h2>There is no map yet</h2>
            <p>The checker could not read the project, so nobody knows which parts it has. Correct the mistake in the list on the left first.</p>
          </div>
        )}
        <Views view={view} />
        <Card view={view} findings={findings.findings} />
        <Editing />
        {problem !== null && (
          <div className="problem" role="alert">
            <p>{visible(problem)}</p>
            <button type="button" className="button" onClick={dismiss}>
              Close
            </button>
          </div>
        )}
      </main>
      <BusyLinks />
      <FaultMarks view={view} />
      <RunPanel />
    </div>
  )
}
