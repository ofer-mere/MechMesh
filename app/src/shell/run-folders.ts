import { createHash } from 'node:crypto'
import { existsSync, realpathSync } from 'node:fs'
import { mkdir, readdir, readFile, rm } from 'node:fs/promises'
import { basename, dirname, join, resolve, sep } from 'node:path'
import type { RecentFolder } from '../shared/source'
import { findProgram, type Where } from './find-program'

/** How many recordings the app keeps, with the new one. */
const KEEP = 10
const OURS = /^\d{8}-\d{9}$/

/** A new name in the app's own folder for recordings. The oldest ones go. The engine makes the folder itself. */
export async function newRunFolder(runs: string): Promise<string> {
  await mkdir(runs, { recursive: true })
  const old = (await readdir(runs, { withFileTypes: true })).filter((e) => e.isDirectory() && OURS.test(e.name)).map((e) => e.name).sort()
  // A recording that another program holds open stays for now.
  await Promise.all(old.slice(0, Math.max(0, old.length - KEEP + 1)).map((name) => rm(join(runs, name), { recursive: true, force: true }).catch(() => undefined)))
  for (let at = Date.now(); ; at++) {
    const name = new Date(at).toISOString().replace(/[-:.Z]/g, '').replace('T', '-')
    if (!existsSync(join(runs, name))) return join(runs, name)
  }
}

/** Is a file of the project another one than when the run started? `ranWith` is `project` of the engine's state. */
export async function projectChanged(folder: string, ranWith: Readonly<Record<string, string | null>>): Promise<boolean> {
  for (const [name, was] of Object.entries(ranWith)) {
    if (basename(name) !== name || name === '..' || name === '.' || name === '') continue // only files directly in the project folder
    const now = await readFile(join(folder, name)).then(
      (bytes) => `sha256:${createHash('sha256').update(bytes).digest('hex')}`,
      (e: unknown) => ((e as NodeJS.ErrnoException).code === 'ENOENT' ? null : undefined),
    )
    if (now !== undefined && now !== was) return true
  }
  return false
}

/** Where the examples that come with MechMesh are: beside the program, and in the repository that the app runs from. */
function exampleFolders(where: Where, appFolder: string): string[] {
  const found = findProgram(where)
  const beside = 'problem' in found ? [] : [join(dirname(found.program.args[0] ?? found.program.file), 'examples')]
  return [...beside, resolve(appFolder, '../examples')]
}

const EXAMPLE = 'This is an example that comes with MechMesh. It can be run but not changed. To change something, make a new project, or open a copy of its folder.'

/** Why this project can only be looked at, or null. However it was opened: nobody shall change an example by accident. */
export function lookOnly(where: Where, appFolder: string, folder: string): string | null {
  // The real path, so that a link or another way of writing the same folder makes no difference.
  const real = (path: string) => {
    try {
      return realpathSync.native(path)
    } catch {
      return resolve(path)
    }
  }
  const at = real(folder)
  return exampleFolders(where, appFolder).some((f) => at.startsWith(real(f) + sep)) ? EXAMPLE : null
}

/** Example projects that can really run: beside the program, else those of the repository that the app runs from. */
const RUNNABLE = ['first-run']
export function runnableExamples(where: Where, appFolder: string): RecentFolder[] {
  if ('problem' in findProgram(where)) return []
  const folders = exampleFolders(where, appFolder)
  return RUNNABLE.flatMap((name) => {
    const folder = folders.map((f) => join(f, name)).find((f) => existsSync(join(f, 'project.yaml')))
    return folder === undefined ? [] : [{ folder, name }]
  })
}
