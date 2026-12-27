import type { ReactNode } from 'react'
import { useStore } from '../store'
import './run.css'
import { visible } from '../../map/visible'

/** The first page with one line under it: the example that can really run. `children` is the page itself. */
export function FirstPage({ children }: { children: ReactNode }) {
  const { first, busy, open } = useStore()
  const all = first?.runnable ?? []
  return (
    <div className="first-page">
      {children}
      {all.length > 0 && (
        <section className="runnable" aria-label="An example that runs">
          {all.map((e) => (
            <p key={e.folder}>
              <button type="button" className="button primary" data-runnable={e.name} disabled={busy} onClick={() => void open(e.folder)}>
                Open “{visible(e.name.replaceAll('-', ' '))}”
              </button>
              <span>
                <strong>A small project that runs.</strong> It is a real folder, so you can look into its files: <span className="path">{visible(e.folder)}</span>
              </span>
            </p>
          ))}
        </section>
      )}
    </div>
  )
}
