import { BrowserWindow, dialog, type WebContents } from 'electron'
import type { PageCount } from '../shared/editing'
import type { Edits } from './edit-ipc'
import { Closing } from './closing-rule'

type Answer = <T>(channel: string, call: (sender: WebContents, ...args: unknown[]) => Promise<T> | T) => void

const count = (x: unknown): number => (typeof x === 'number' && Number.isSafeInteger(x) && x >= 0 ? x : 0)
const read = (x: unknown): PageCount => {
  const { unfinished, notMade } = (typeof x === 'object' && x !== null ? x : {}) as Record<string, unknown>
  return { unfinished: count(unfinished), notMade: count(notMade) }
}

/** Closing a window waits for the changes that are not saved yet. The function that comes back looks after one window. */
export function joinClosing(answer: Answer, edits: Edits): (window: BrowserWindow) => void {
  const windows = new Map<number, Closing>()
  const questions = new Map<number, (count: PageCount) => void>()
  let last = 0
  answer('edit-report', (sender, says) => {
    windows.get(sender.id)?.tell(read(says))
  })
  answer('edit-closing-answer', (_sender, question, says) => {
    questions.get(question as number)?.(read(says))
    questions.delete(question as number)
  })

  return (window) => {
    const { webContents } = window
    const { id } = webContents
    const title = window.getTitle()
    const closing = new Closing({
      edits,
      page: (saving) =>
        new Promise((done) => {
          questions.set(++last, done)
          // A page that broke down never answers. The question to the person comes after a while.
          if (!webContents.isDestroyed()) webContents.send('edit-closing', last, saving)
        }),
      show: (saving) => {
        window.setTitle(saving === null ? title : saving === 0 ? `${title}: closes when the window answers again` : `${title}: ${saving} ${saving === 1 ? 'change is' : 'changes are'} still being saved`)
      },
      ask: async (saving, signal) => {
        const { response } = await dialog.showMessageBox(window, {
          type: 'warning',
          title: 'MechMesh',
          message: saving === 0 ? 'The window does not answer, so something that you typed last may not be saved. Close anyway?' : `${saving} ${saving === 1 ? 'change was' : 'changes were'} not saved. Close anyway?`,
          detail: 'The change that is being written now is finished also when you close. The ones that wait behind it are lost.',
          buttons: ['Wait', 'Close anyway'],
          defaultId: 0,
          cancelId: 0,
          noLink: true,
          signal,
        })
        return response === 1
      },
      // This also ends the app when it was asked to quit: the app quits with its last window.
      close: () => {
        window.close()
      },
    })
    windows.set(id, closing)
    window.on('close', (event) => {
      if (closing.mayClose()) return
      event.preventDefault()
      closing.requested()
    })
    window.on('closed', () => {
      windows.delete(id)
    })
  }
}
