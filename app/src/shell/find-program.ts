import { accessSync, constants, existsSync, statSync } from 'node:fs'
import { delimiter, dirname, extname, isAbsolute, join, resolve } from 'node:path'

/** How to start the mechmesh program. */
export interface Program {
  file: string
  /** Arguments that stand before the ones of mechmesh. */
  args: string[]
  env: Record<string, string>
}

export type Found = { program: Program } | { problem: string }

export interface Where {
  env: NodeJS.ProcessEnv
  /** Folders beside the app, for an app that ships with the program. */
  beside: string[]
}

const NAME = process.platform === 'win32' ? 'mechmesh.exe' : 'mechmesh'

function canStart(file: string): boolean {
  try {
    if (!statSync(file).isFile()) return false
    accessSync(file, constants.X_OK)
    return true
  } catch {
    return false
  }
}

/** The environment variable MECHMESH_BIN, then a program beside the app, then the PATH. */
export function findProgram({ env, beside }: Where): Found {
  const named = env['MECHMESH_BIN']
  if (named) {
    const file = resolve(named)
    // A script in JavaScript, such as the stand-in of our tests, is run by the app's own Node.
    if (extname(file) === '.mjs' && existsSync(file)) return { program: { file: process.execPath, args: [file], env: { ELECTRON_RUN_AS_NODE: '1' } } }
    // Windows starts .cmd and .bat files only through a shell, and the app never uses one.
    if (/\.(cmd|bat)$/i.test(file)) return { problem: `MECHMESH_BIN names “${file}”. The app cannot start a .cmd or .bat file. Name the program itself.` }
    if (canStart(file)) return { program: { file, args: [], env: {} } }
    return { problem: `The environment variable MECHMESH_BIN names “${file}”, but there is no program there that can be started.` }
  }
  // Only full paths from the PATH: an empty or relative entry would depend on where the app was started.
  const path = (env['PATH'] ?? env['Path'] ?? '').split(delimiter).map((p) => p.replace(/^"(.*)"$/, '$1')).filter((p) => isAbsolute(p))
  for (const folder of [...beside, ...path]) {
    const file = join(folder, NAME)
    if (canStart(file)) return { program: { file, args: [], env: {} } }
  }
  return { problem: 'The mechmesh program, which checks a project, was not found. Put it on the PATH, or name it in the environment variable MECHMESH_BIN.' }
}

/**
 * The folder of the core library: MECHMESH_CORE, else `library` beside the program, else `library` of the repository
 * that the app runs from. null: none of these; the program then looks for `library` in the folder it starts in.
 */
export function findCore({ env }: Where, program: Program, appFolder: string): string | null {
  const named = env['MECHMESH_CORE']
  if (named) return resolve(named)
  const beside = dirname(program.args[0] ?? program.file)
  return [join(beside, 'library'), resolve(appFolder, '../library')].find((f) => existsSync(join(f, 'library.yaml'))) ?? null
}
