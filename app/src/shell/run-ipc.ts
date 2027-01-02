import { join } from 'node:path'
import { app, BrowserWindow, dialog, type WebContents } from 'electron'
import type { Speed } from '../shared/control.gen'
import type { ActWish, RunWish } from '../shared/run'
import { engineCommand } from './engine-client'
import { findProgram, type Where } from './find-program'
import { newRunFolder, projectChanged } from './run-folders'
import { Runs } from './runs'
import { trustQuestion } from './trust-question'

type Answer = <T>(channel: string, call: (sender: WebContents, ...args: unknown[]) => Promise<T> | T) => void

/**
 * The channels between the page and a run. Each one does one thing, with parameters whose form is checked. None of them
 * passes on a line for the engine, and none can cause `trust`: only the click in the dialog here does.
 */
export function joinRuns(answer: Answer, where: Where, appFolder: string): Runs {
  let page: WebContents | null = null
  const watched = new WeakSet<WebContents>()
  const runs = new Runs({
    command: (folder) => {
      const found = findProgram(where)
      if ('problem' in found) throw new Error(found.problem)
      return engineCommand(found.program, where, appFolder, folder)
    },
    trust: async (trust) => {
      const { message, detail } = trustQuestion(trust)
      const window = page && !page.isDestroyed() ? BrowserWindow.fromWebContents(page) : null
      if (!window) return false
      const { response } = await dialog.showMessageBox(window, { type: 'warning', title: 'MechMesh', message, detail, buttons: ['Do not run', 'Run'], defaultId: 0, cancelId: 0, noLink: true })
      return response === 1
    },
    out: () => newRunFolder(join(app.getPath('userData'), 'runs')),
    changed: projectChanged,
  })

  answer('run-start', (sender, wish) => {
    page = sender
    if (!watched.has(sender)) {
      watched.add(sender)
      sender.once('destroyed', () => void runs.end())
    }
    return runs.start(wish as RunWish)
  })
  answer('run-pause', () => runs.pause())
  answer('run-resume', () => runs.resume())
  answer('run-step', () => runs.step())
  answer('run-stop', () => runs.stop())
  answer('run-speed', (_sender, speed) => runs.speed(speed as Speed))
  answer('run-watch', (_sender, link) => runs.watch(link as string))
  answer('run-unwatch', () => runs.unwatch())
  answer('run-next', () => runs.next())
  answer('run-actions', (_sender, run) => runs.actions(run as number))
  answer('run-act', (_sender, run, wish) => runs.act(run as number, wish as ActWish))
  answer('run-results', (_sender, run) => runs.results(run as number))
  answer('run-end', () => runs.end())
  answer('run-changed', () => runs.changed())

  // The app waits for the end of the engine, so that none is left behind.
  // exit and not quit: a second quit from here is lost, and the app would stay without a window (seen on Windows).
  app.on('will-quit', (event) => {
    if (!runs.busy) return
    event.preventDefault()
    void runs.end().finally(() => {
      app.exit()
    })
  })
  return runs
}
