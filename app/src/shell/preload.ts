import { contextBridge, ipcRenderer } from 'electron'
import type { Bridge } from '../shared/source'

const bridge: Bridge = {
  examples: () => ipcRenderer.invoke('examples') as ReturnType<Bridge['examples']>,
  open: (folder) => ipcRenderer.invoke('open', folder) as ReturnType<Bridge['open']>,
  check: (variant) => ipcRenderer.invoke('check', variant) as ReturnType<Bridge['check']>,
  startFolder: () => ipcRenderer.invoke('start-folder') as ReturnType<Bridge['startFolder']>,
}
contextBridge.exposeInMainWorld('mechmesh', bridge)
