import { create } from 'zustand'
import type { Report } from '../../shared/control.gen'
import { source, useRun } from '../run/run-store'

/** The report of a run that has ended. It is asked for when somebody looks at it, and kept until the next run. */
export const useReport = create<{ run: number | null; report: Report | null; trouble: string | null }>()(() => ({ run: null, report: null, trouble: null }))

export async function askForReport() {
  const { run } = useRun.getState()
  const now = useReport.getState()
  if (run === null || (now.run === run && now.trouble === null)) return // it is there, or on its way
  useReport.setState({ run, report: null, trouble: null })
  const tell = (more: { report: Report } | { trouble: string }) => {
    if (useReport.getState().run === run) useReport.setState(more)
  }
  try {
    tell({ report: JSON.parse(await source.results(run)) as Report })
  } catch (e) {
    tell({ trouble: e instanceof Error ? e.message : String(e) })
  }
}
