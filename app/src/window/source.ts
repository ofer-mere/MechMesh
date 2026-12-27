import { unpack, type Bridge, type Packed, type StartPage, type SystemSource } from '../shared/source'

declare global {
  interface Window {
    mechmesh: Bridge
  }
}

async function ok<T>(answer: Promise<Packed<T>>): Promise<T> {
  const a = unpack(await answer)
  if ('error' in a) throw new Error(a.error)
  return a.ok
}

/** The same interface as in the shell, on the page's side of the wall, and the few other things that the page may ask. */
export const source: SystemSource & {
  startPage(): Promise<StartPage>
  chooseFolder(): Promise<string | null>
  droppedFolder(file: File): Promise<string>
  startFolder(): Promise<string | null>
} = {
  open: (folder) => ok(window.mechmesh.open(folder)),
  check: (variant) => ok(window.mechmesh.check(variant)),
  startPage: () => ok(window.mechmesh.startPage()),
  chooseFolder: () => ok(window.mechmesh.chooseFolder()),
  droppedFolder: (file) => ok(window.mechmesh.droppedFolder(file)),
  startFolder: () => ok(window.mechmesh.startFolder()),
}
