import { contextBridge, ipcRenderer, webUtils, type IpcRendererEvent } from 'electron'
import type { Bridge, MenuCommand } from '../shared/source'

const ask = <K extends keyof Bridge>(channel: string, ...args: unknown[]) => ipcRenderer.invoke(channel, ...args) as ReturnType<Extract<Bridge[K], (...a: never[]) => Promise<unknown>>>

const bridge: Bridge = {
  startPage: () => ask<'startPage'>('start-page'),
  open: (folder) => ask<'open'>('open', folder),
  check: (variant) => ask<'check'>('check', variant),
  chooseFolder: () => ask<'chooseFolder'>('choose-folder'),
  // The path comes from the file that the system handed over. A file made by the page has none.
  droppedFolder: (file) => ask<'droppedFolder'>('dropped-folder', webUtils.getPathForFile(file)),
  startFolder: () => ask<'startFolder'>('start-folder'),
  onMenu: (listener) => {
    const call = (_event: IpcRendererEvent, command: MenuCommand) => {
      listener(command)
    }
    ipcRenderer.on('menu', call)
    // Nothing may come back: off() returns ipcRenderer itself, which the page must never get.
    return () => {
      ipcRenderer.off('menu', call)
    }
  },
}
contextBridge.exposeInMainWorld('mechmesh', bridge)
