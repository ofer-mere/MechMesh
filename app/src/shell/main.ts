import { existsSync, statSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { basename, dirname, extname, isAbsolute, join, resolve, sep } from 'node:path'
import { app, BrowserWindow, dialog, ipcMain, Menu, nativeTheme, protocol, session, type MenuItemConstructorOptions, type WebContents } from 'electron'
import { pack, type Answer, type MenuCommand, type Packed, type StartPage } from '../shared/source'
import { answerOf } from './answer-of'
import { joinClosing } from './closing'
import { joinEdits } from './edit-ipc'
import { findProgram, type Where } from './find-program'
import { FixtureSource } from './fixture-source'
import { ProgramSource } from './program-source'
import { recentFolders, remember } from './recent'
import { lookOnly, runnableExamples } from './run-folders'
import { joinRuns } from './run-ipc'

// The page comes from this address inside the app. It is no file: address, so the page cannot read files.
const SCHEME = 'mechmesh'
const PAGE = `${SCHEME}://app/index.html`
const FILES = resolve(__dirname, '../../window')
const TYPES: Record<string, string> = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8' }

// Projects may come from strangers. The page can load its own three files and nothing else.
const RULES = "default-src 'none'; script-src 'self'; style-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'"

if (process.env['MECHMESH_USER_DATA']) app.setPath('userData', process.env['MECHMESH_USER_DATA'])
protocol.registerSchemesAsPrivileged([{ scheme: SCHEME, privileges: { standard: true, secure: true } }])

const APP = resolve(__dirname, '../../..')
const examples = new FixtureSource(join(APP, 'fixtures'))
const where: Where = { env: process.env, beside: app.isPackaged ? [dirname(process.execPath), resolve(dirname(process.execPath), '..'), process.resourcesPath] : [APP] }
const program = new ProgramSource(where, APP)

// The only folders that the page may ask for: the ones that the shell itself named.
const prepared = new Set<string>() // folders with prepared answers
const projects = new Set<string>() // project folders of the person
const recentFile = () => join(app.getPath('userData'), 'recent-folders.json')

async function startPage(): Promise<StartPage> {
  const [all, recent] = await Promise.all([examples.examples(), recentFolders(recentFile())])
  for (const e of all) prepared.add(e.folder)
  for (const f of recent) projects.add(f)
  const runnable = runnableExamples(where, APP)
  for (const e of runnable) projects.add(e.folder)
  const found = findProgram(where)
  return { examples: all, runnable, recent: recent.map((folder) => ({ folder, name: basename(folder) || folder })), noProgram: 'problem' in found ? found.problem : null }
}

async function open(folder: string) {
  const isExample = prepared.has(folder)
  if (!isExample && !projects.has(folder)) throw new Error('This folder was not chosen by you, so it is not opened.')
  const view = await (isExample ? edits.openExample(folder) : edits.open(folder, lookOnly(where, APP, folder)))
  await runs.opened(isExample ? null : folder)
  if (!isExample) await remember(recentFile(), folder).catch(() => undefined) // a list that cannot be written is no reason to fail
  return view
}

async function pickFolder(sender: WebContents, options: Electron.OpenDialogOptions) {
  const window = BrowserWindow.fromWebContents(sender)
  if (!window) return null
  const chosen = await dialog.showOpenDialog(window, options)
  return (chosen.canceled ? undefined : chosen.filePaths[0]) ?? null
}

async function chooseFolder(sender: WebContents) {
  const folder = await pickFolder(sender, { title: 'Open a project folder', buttonLabel: 'Open', properties: ['openDirectory'] })
  if (folder === null) return null
  projects.add(folder)
  return folder
}

function droppedFolder(path: string) {
  if (!isAbsolute(path) || !statSync(path, { throwIfNoEntry: false })?.isDirectory()) throw new Error('Drop the folder of a project here, not a single file.')
  projects.add(path)
  return path
}

/** A folder on the command line: electron . path/to/folder */
function startFolder(): string | null {
  const args = process.argv.slice(app.isPackaged ? 1 : 2).filter((a) => !a.startsWith('-'))
  const last = args.at(-1)
  if (last === undefined || !existsSync(last) || resolve(last) === app.getAppPath()) return null
  const folder = resolve(last)
  // A folder with prepared answers is read as an example. Any other folder goes to the program.
  const hasAnswers = existsSync(join(folder, 'view.json')) && !existsSync(join(folder, 'project.yaml'))
  ;(hasAnswers ? prepared : projects).add(folder)
  return folder
}

async function serve(request: Request): Promise<Response> {
  const file = resolve(join(FILES, decodeURIComponent(new URL(request.url).pathname)))
  const type = TYPES[extname(file)]
  if (!file.startsWith(FILES + sep) || type === undefined) return new Response(null, { status: 404 })
  try {
    return new Response(new Uint8Array(await readFile(file)), {
      headers: { 'content-type': type, 'content-security-policy': RULES, 'x-content-type-options': 'nosniff' },
    })
  } catch {
    return new Response(null, { status: 404 })
  }
}

type Call<T> = (sender: WebContents, ...args: unknown[]) => Promise<T> | T
/** The page unpacks these: they may hold a whole project. */
const answer = <T>(channel: string, call: Call<T>) => { handle(channel, call, pack) }
const answerPlain = <T>(channel: string, call: Call<T>) => { handle(channel, call, (a) => a) }
function handle<T>(channel: string, call: Call<T>, wrap: (answer: Answer<T>) => Packed<T>) {
  ipcMain.handle(channel, async (event, ...args): Promise<Packed<T>> => {
    if (event.senderFrame?.url.split(/[?#]/)[0] !== PAGE) return { error: 'This page may not ask.' }
    try {
      return wrap({ ok: await call(event.sender, ...(args as unknown[])) })
    } catch (e) {
      return answerOf(e)
    }
  })
}

const text = (x: unknown) => {
  if (typeof x !== 'string') throw new Error('A text is needed.')
  return x
}
answer('start-page', startPage)
answer('open', (_sender, folder) => open(text(folder)))
answer('check', (_sender, variant) => {
  return edits.source().check(variant === undefined ? undefined : text(variant))
})
answer('choose-folder', chooseFolder)
answer('dropped-folder', (_sender, path) => droppedFolder(text(path)))
answer('start-folder', startFolder)
const runs = joinRuns(answerPlain, where, APP)
const edits = joinEdits(
  answer,
  { program, examples, where, appFolder: APP },
  (sender) => pickFolder(sender, { title: 'New project: choose an empty folder', buttonLabel: 'Create', properties: ['openDirectory', 'createDirectory', 'promptToCreate'] }),
  (folder) => projects.add(folder),
)
const holdClosing = joinClosing(answer, edits)

function menu() {
  const tell = (command: MenuCommand) => () => {
    ;(BrowserWindow.getFocusedWindow() ?? BrowserWindow.getAllWindows()[0])?.webContents.send('menu', command)
  }
  const template: MenuItemConstructorOptions[] = [
    ...(process.platform === 'darwin' ? [{ role: 'appMenu' as const }] : []),
    {
      label: '&File',
      submenu: [
        { id: 'new-project', label: '&New project…', accelerator: 'CmdOrCtrl+N', click: tell('new-project') },
        { id: 'open-folder', label: '&Open folder…', accelerator: 'CmdOrCtrl+O', click: tell('open-folder') },
        { id: 'check-again', label: '&Check again', accelerator: 'F5', click: tell('check-again') },
        { type: 'separator' },
        { role: process.platform === 'darwin' ? 'close' : 'quit' },
      ],
    },
    {
      label: '&Edit',
      submenu: [
        // The page acts on the keys of these two itself: in a text input they belong to the text.
        { id: 'undo', label: '&Undo', accelerator: 'CmdOrCtrl+Z', registerAccelerator: false, click: tell('undo') },
        { id: 'redo', label: '&Redo', accelerator: 'CmdOrCtrl+Shift+Z', registerAccelerator: false, click: tell('redo') },
        { type: 'separator' },
        { role: 'cut' },
        { role: 'copy' },
        { role: 'paste' },
        { role: 'selectAll' },
      ],
    },
    {
      label: '&View',
      submenu: [
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        { type: 'separator' },
        { role: 'togglefullscreen' },
        ...(app.isPackaged ? [] : [{ role: 'toggleDevTools' as const }]),
      ],
    },
    { label: '&Window', submenu: [{ role: 'minimize' }, { role: 'close' }] },
  ]
  return Menu.buildFromTemplate(template)
}

function openWindow() {
  const window = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 900,
    minHeight: 560,
    show: false,
    title: 'MechMesh',
    backgroundColor: nativeTheme.shouldUseDarkColors ? '#12191c' : '#e8edee',
    webPreferences: { preload: join(__dirname, 'preload.js'), contextIsolation: true, nodeIntegration: false, sandbox: true, webviewTag: false, spellcheck: false },
  })
  window.once('ready-to-show', () => {
    window.show()
  })
  holdClosing(window)
  void window.loadURL(PAGE)
}

app.on('web-contents-created', (_event, contents) => {
  contents.setWindowOpenHandler(() => ({ action: 'deny' }))
  contents.on('will-navigate', (event) => {
    event.preventDefault()
  })
  contents.on('will-attach-webview', (event) => {
    event.preventDefault()
  })
})

void app.whenReady().then(() => {
  Menu.setApplicationMenu(menu())
  protocol.handle(SCHEME, serve)
  session.defaultSession.setPermissionRequestHandler((_contents, _permission, done) => {
    done(false)
  })
  session.defaultSession.setPermissionCheckHandler(() => false)
  // No network at all: only our own pages (and the developer tools, while we build the app) may load.
  session.defaultSession.webRequest.onBeforeRequest((details, done) => {
    done({ cancel: !/^(mechmesh|devtools):/.test(details.url) })
  })
  openWindow()
  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) openWindow()
  })
})
app.on('will-quit', () => {
  program.stop()
})
app.on('window-all-closed', () => {
  app.quit()
})
