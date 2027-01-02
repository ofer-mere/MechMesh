import type { SystemView } from '../../shared/system-view.gen'
import { ReportPage } from '../report/ReportPage'
import { useShown } from './shown'
import { TopView } from './TopView'
import './top.css'

/** What lies over the map. The map stays as it is behind it, with its zoom and place. */
export function Views({ view }: { view: SystemView }) {
  const shown = useShown((s) => s.shown)
  if (shown === 'top') return <TopView view={view} />
  if (shown === 'report') return <ReportPage view={view} />
  return null
}
