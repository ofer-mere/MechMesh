import { useEffect } from 'react'
import { PROJECT } from '../map/things'
import { countLine, worst } from '../map/words'
import { Card } from './Card'
import { FindingsPanel } from './FindingsPanel'
import { MapView } from './MapView'
import { Mark } from './Mark'
import { Start } from './Start'
import { useStore } from './store'

export function App() {
  const { view, findings, close, choose, chosen } = useStore()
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
  if (!view || !findings) return <Start />

  const whole = findings.findings.filter((f) => f.on.kind === 'project')
  const level = worst(whole.map((f) => f.level))
  return (
    <div className="app">
      <header className="bar">
        <button type="button" className="quiet" onClick={close}>
          All projects
        </button>
        <button type="button" className="project" aria-pressed={chosen?.kind === 'project'} title="Show what is known about the whole project" onClick={() => { choose(PROJECT) }}>
          <h1>{view.project.name ?? 'This file cannot be read'}</h1>
          {level && <Mark level={level} count={whole.length} title={`${whole.length} about the whole project`} />}
        </button>
        <span className="file">{view.project.file}</span>
        <span className="counts" data-testid="counts">{countLine(findings.counts)}</span>
      </header>
      <FindingsPanel findings={findings} />
      <main>
        {view.readable ? (
          <MapView view={view} findings={findings.findings} />
        ) : (
          <div className="nothing">
            <h2>There is no map yet</h2>
            <p>The project file cannot be read, so nobody knows which parts it has. Correct the mistake in the list on the left first.</p>
          </div>
        )}
        <Card view={view} findings={findings.findings} />
      </main>
    </div>
  )
}
