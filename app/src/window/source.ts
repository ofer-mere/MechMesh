import type { Answer, Bridge, SystemSource } from '../shared/source'

declare global {
  interface Window {
    mechmesh: Bridge
  }
}

async function ok<T>(answer: Promise<Answer<T>>): Promise<T> {
  const a = await answer
  if ('error' in a) throw new Error(a.error)
  return a.ok
}

/** The same interface as in the shell, on the page's side of the wall. */
export const source: SystemSource & { startFolder(): Promise<string | null> } = {
  examples: () => ok(window.mechmesh.examples()),
  open: (folder) => ok(window.mechmesh.open(folder)),
  check: (variant) => ok(window.mechmesh.check(variant)),
  startFolder: () => ok(window.mechmesh.startFolder()),
}
