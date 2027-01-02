import { create } from 'zustand'
import { useStore } from '../store'

/** What stands in the large area: the map, the bodies from above, or the report of the run. */
export type Shown = 'map' | 'top' | 'report'
export const useShown = create<{ shown: Shown; show: (shown: Shown) => void }>()((set) => ({
  shown: 'map',
  show(shown) {
    set({ shown })
  },
}))
useStore.subscribe((now, before) => {
  if (now.folder !== before.folder) useShown.setState({ shown: 'map' })
})
