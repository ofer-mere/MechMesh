import { existsSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { extname, join, resolve, sep } from 'node:path'
import { app, BrowserWindow, ipcMain, Menu, nativeTheme, protocol, session } from 'electron'
import type { Answer, SystemSource } from '../shared/source'
import { FixtureSource } from './fixture-source'

// The page comes from this address inside the app. It is no file: address, so the page cannot read files.
const SCHEME = 'mechmesh'
const PAGE = `${SCHEME}://app/index.html`
const FILES = resolve(__dirname, '../../window')
const TYPES: Record<string, string> = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8' }

// Projects may come from strangers. The page can load its own three files and nothing else.
const RULES = "default-src 'none'; script-src 'self'; style-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'"

if (process.env['MECHMESH_USER_DATA']) app.setPath('userData', process.env['MECHMESH_USER_DATA'])
protocol.registerSchemesAsPrivileged([{ scheme: SCHEME, privileges: { standard: true, secure: true } }])

const source: SystemSource = new FixtureSource(resolve(__dirname, '../../../fixtures'))

/** A folder on the command line: electron . path/to/folder */
function startFolder(): string | null {
  const args = process.argv.slice(app.isPackaged ? 1 : 2).filter((a) => !a.startsWith('-'))
  const last = args.at(-1)
  return last !== undefined && existsSync(last) && resolve(last) !== app.getAppPath() ? resolve(last) : null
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

function answer<T>(channel: string, call: (...args: unknown[]) => Promise<T> | T) {
  ipcMain.handle(channel, async (event, ...args): Promise<Answer<T>> => {
    if (event.senderFrame?.url.split(/[?#]/)[0] !== PAGE) return { error: 'This page may not ask.' }
    try {
      return { ok: await call(...(args as unknown[])) }
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) }
    }
  })
}

const text = (x: unknown) => {
  if (typeof x !== 'string') throw new Error('A text is needed.')
  return x
}
answer('examples', () => source.examples())
answer('open', (folder: unknown) => source.open(text(folder)))
answer('check', (variant: unknown) => source.check(variant === undefined ? undefined : text(variant)))
answer('start-folder', startFolder)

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
  Menu.setApplicationMenu(null)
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
app.on('window-all-closed', () => {
  app.quit()
})
