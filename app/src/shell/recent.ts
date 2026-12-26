import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { dirname, isAbsolute } from 'node:path'

const MOST = 5

/** The project folders that were opened last, the newest first. A damaged list counts as empty. */
export async function recentFolders(file: string): Promise<string[]> {
  try {
    const list: unknown = JSON.parse(await readFile(file, 'utf8'))
    if (!Array.isArray(list)) return []
    return list.filter((f): f is string => typeof f === 'string' && isAbsolute(f)).slice(0, MOST)
  } catch {
    return []
  }
}

export async function remember(file: string, folder: string) {
  const list = [folder, ...(await recentFolders(file)).filter((f) => f !== folder)].slice(0, MOST)
  await mkdir(dirname(file), { recursive: true })
  await writeFile(file, JSON.stringify(list, null, 1) + '\n')
}
