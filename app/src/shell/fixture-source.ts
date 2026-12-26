import { readdir, readFile } from 'node:fs/promises'
import { basename, join } from 'node:path'
import type { Findings } from '../shared/findings.gen'
import type { Example, SystemSource } from '../shared/source'
import type { SystemView } from '../shared/system-view.gen'

/** Prepared answers of the checker: a folder with view.json and findings.json for each project. */
export class FixtureSource implements SystemSource {
  private current: string | null = null

  constructor(private readonly root: string) {}

  async examples(): Promise<Example[]> {
    const names = (await readdir(this.root, { withFileTypes: true })).filter((e) => e.isDirectory()).map((e) => e.name)
    const all = await Promise.all(
      names.map(async (name) => {
        const folder = join(this.root, name)
        const [view, findings] = await Promise.all([this.view(folder), this.findings(folder)])
        // Several broken examples have the same project name, so the name of the folder is clearer.
        return { folder, name, file: view.project.file, description: view.project.description, counts: findings.counts }
      }),
    )
    return all.sort((a, b) => a.name.localeCompare(b.name, 'en', { numeric: true }))
  }

  async open(folder: string): Promise<SystemView> {
    const view = await this.view(folder)
    this.current = folder
    return view
  }

  async check(variant?: string): Promise<Findings> {
    if (this.current === null) throw new Error('Open a project first.')
    const all = await this.findings(this.current)
    if (variant === undefined) return all
    const findings = all.findings.filter((f) => f.variant === variant)
    const counts = { ...all.counts }
    for (const level of Object.keys(counts) as (keyof typeof counts)[]) counts[level] = findings.filter((f) => f.level === level).length
    return { ...all, findings, counts }
  }

  private view(folder: string) {
    return this.read<SystemView>(folder, 'view.json', 'system-view-1')
  }

  private findings(folder: string) {
    return this.read<Findings>(folder, 'findings.json', 'findings-1')
  }

  private async read<T extends { form: string }>(folder: string, file: string, form: T['form']): Promise<T> {
    let text: string
    try {
      text = await readFile(join(folder, file), 'utf8')
    } catch {
      throw new Error(`There is no prepared project in the folder “${basename(folder)}”. This version of the app opens only the projects in app/fixtures.`)
    }
    const data = JSON.parse(text) as T
    if (data.form !== form) throw new Error(`${file} has the form “${data.form}”, but this app reads “${form}”. The app and the checker do not have the same version.`)
    return data
  }
}
