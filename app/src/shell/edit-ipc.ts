import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import type { WebContents } from 'electron'
import type { Answer as EditAnswer, NewAnswer, Patch, Result } from '../shared/edit.gen'
import type { Created, EditState, Fits, Library, Outcome, Outside } from '../shared/editing'
import type { Files } from '../shared/files.gen'
import type { SystemSource } from '../shared/source'
import type { SystemView } from '../shared/system-view.gen'
import * as checks from './answer-check.cjs'
import { start, type Ran } from './edit-run'
import { findCore, findProgram, type Where } from './find-program'
import type { FixtureSource } from './fixture-source'
import { History, type Direction } from './history'
import { LIMITS, type Limits, type OpenProject, type ProgramSource } from './program-source'

export interface EditTools {
  program: ProgramSource
  examples: FixtureSource
  where: Where
  appFolder: string
  limits?: Limits
  history?: History
}

/** What is open. Every opening has a number of its own; the same project read again keeps it. */
interface Shown {
  what: 'nothing' | 'example' | 'project'
  folder: string | null
  number: number
}

const OTHER = 'Another project is open now, so this was not done.'
const LOOK_ONLY = 'This is a prepared example. It can only be looked at.'
const CHANGED = 'The file was changed outside. Earlier steps can no longer be undone here.'

/** Everything about changing a project, without a window: joinEdits gives it its channels. */
export class Edits {
  private readonly history: History
  private readonly limits: Limits
  /** The project and the files that the history fits. */
  private fitsTo = ''
  /** The folders with a writing program that has not ended yet. */
  private readonly writing = new Map<string, Promise<void>>()
  private lockedSeen: string | null = null
  /** The last reading or writing of each folder. The next one waits for it. */
  private readonly turns = new Map<string, Promise<unknown>>()

  private shown: Shown = { what: 'nothing', folder: null, number: 0 }

  constructor(private readonly tools: EditTools) {
    this.history = tools.history ?? new History()
    this.limits = tools.limits ?? LIMITS
  }

  /** Reads a project, in turn with its edits, and makes it the open one. The same one again is read again. */
  open(folder: string): Promise<SystemView> {
    const at = resolve(folder)
    return this.reading(at, async () => {
      const read = await this.tools.program.read(at)
      // These two belong together: nothing may come between the new project and its new number.
      this.tools.program.take(read)
      this.show('project', at)
      return read.view
    })
  }

  async openExample(folder: string): Promise<SystemView> {
    const view = await this.tools.examples.open(folder)
    this.show('example', folder)
    return view
  }

  closed() {
    this.show('nothing', null)
  }

  private show(what: Shown['what'], folder: string | null) {
    const { shown: now } = this
    if (now.what === what && now.folder === folder) return
    this.shown = { what, folder, number: now.number + 1 }
  }

  /** Where `check` finds its answers. */
  source(): SystemSource {
    if (this.shown.what === 'nothing') throw new Error('Open a project first.')
    return this.shown.what === 'project' ? this.tools.program : this.tools.examples
  }

  /** Is this the number of what is open now? */
  private is(number: unknown): boolean {
    return this.shown.what !== 'nothing' && number === this.shown.number
  }

  /** Waits until no program writes into this folder. */
  async settled(folder: string) {
    await this.writing.get(resolve(folder))
  }

  /**
   * Reading and changing one project happen one after another, so that no view is made between the two files of an
   * edit, and no older view comes after a newer one. A program that outlived its time limit is not waited for: then
   * the call is refused.
   */
  reading<T>(folder: string, work: () => Promise<T>): Promise<T> {
    const at = resolve(folder)
    const next = (this.turns.get(at) ?? Promise.resolve()).then(() => {
      if (this.writing.has(at)) throw new Error('The mechmesh program is still working on the last change of this project. Try again when it has ended.')
      return work()
    })
    this.turns.set(
      at,
      next.catch(() => undefined),
    )
    return next
  }

  state(): EditState {
    const { number } = this.shown
    const why = this.whyNot()
    if (why !== null) return { project: number, editable: false, why, values: null, undo: null, redo: null }
    const project = this.project()
    this.sync(project)
    return { project: number, editable: true, why: null, values: project.values, ...this.history.titles() }
  }

  /** `request` is what the page sent: `{ops}` and nothing else. It never names a folder, `made_for` or `take_back`. */
  apply(request: unknown, number: unknown): Promise<Outcome> {
    const only = typeof request === 'object' && request !== null && Object.keys(request).join() === 'ops'
    const ops = only ? (request as { ops: unknown }).ops : undefined
    // The names of the operations are not looked at: the program checks them.
    if (!Array.isArray(ops) || ops.length === 0) return Promise.reject(new Error('This request is not allowed: it must hold a list of operations, and nothing else.'))
    return this.change({ ops: ops as unknown[] }, number)
  }

  undo(number: unknown): Promise<Outcome> {
    return this.back('undo', number)
  }

  redo(number: unknown): Promise<Outcome> {
    return this.back('redo', number)
  }

  private back(direction: Direction, number: unknown): Promise<Outcome> {
    if (!this.is(number)) return Promise.resolve(STALE)
    let patch: Patch
    try {
      this.sync(this.project())
      const step = this.history.peek(direction)
      if (!step) throw new Error(`There is nothing to ${direction}.`)
      patch = step.patch
    } catch (e) {
      return Promise.reject(e as Error)
    }
    return this.change({ take_back: patch }, number, direction)
  }

  private change(body: { ops: unknown[] } | { take_back: Patch }, number: unknown, direction?: Direction): Promise<Outcome> {
    if (!this.is(number)) return Promise.resolve(STALE)
    let folder: string
    try {
      folder = this.project().folder
    } catch (e) {
      return Promise.reject(e as Error)
    }
    return this.reading(folder, () => this.changeNow(folder, body, number, direction))
  }

  private async changeNow(folder: string, body: { ops: unknown[] } | { take_back: Patch }, number: unknown, direction?: Direction): Promise<Outcome> {
    if (!this.is(number)) return STALE // it waited for its turn, and another project was opened meanwhile
    const project = this.project()
    this.sync(project)
    const request = { form: 'edit-1', made_for: project.files.files, ...body }
    const ran = await this.run(['edit'], [folder, '--request', '-'], { input: JSON.stringify(request), writes: true })
    const answer = this.answer(ran, checks.edit_Answer) as EditAnswer
    if (!this.is(number)) return { ...STALE, made: 'ok' in answer }
    if ('error' in answer) {
      if (answer.error.code === 'busy') this.lockedSeen = folder
      const reread = answer.error.code === 'changed-since' ? await this.reread(folder, number) : null
      return { kind: 'refused', refusal: answer.error, reread, ...this.history.titles() }
    }
    const { title, names, notes, gone, patch, result } = answer.ok
    this.tools.program.update(result)
    let kept = true
    if (direction) this.history.moved(direction, patch)
    else kept = this.history.push(title, patch)
    this.fitsTo = key(this.project())
    return { kind: 'done', done: { title, names, notes, gone, result }, kept, ...this.history.titles() }
  }

  /** Looks whether somebody else changed the files. null: nobody did, or a program of ours is writing them now. */
  async outside(number: unknown): Promise<Outside | null> {
    const { what, folder } = this.shown
    if (!this.is(number) || what !== 'project' || folder === null || this.writing.has(folder)) return null
    return this.reading(folder, () => this.outsideNow(number))
  }

  private async outsideNow(number: unknown): Promise<Outside | null> {
    const project = this.tools.program.project()
    if (!this.is(number) || !project?.files) return null
    const now = await Promise.all(Object.entries(project.files.files).map(async ([name, was]) => (await fingerprint(join(project.folder, name))) === was))
    if (now.every(Boolean) || this.tools.program.project() !== project) return null
    const result = await this.reread(project.folder, number)
    return result && { result, message: CHANGED, ...this.history.titles() }
  }

  async breakLock(number: unknown): Promise<string> {
    if (!this.is(number)) throw new Error(OTHER)
    const { folder } = this.project()
    if (this.lockedSeen !== folder) throw new Error('A lock can only be removed after a change was refused because of it.')
    const ran = await this.reading(folder, () => {
      if (!this.is(number)) throw new Error(OTHER)
      return this.run(['edit'], [folder, '--break-lock'], { writes: true })
    })
    if (ran.code !== 0) throw new Error(said(ran))
    this.lockedSeen = null
    return ran.stdout.toString('utf8').trim().slice(0, 600)
  }

  async library(number: unknown): Promise<Library> {
    if (!this.is(number)) throw new Error(OTHER)
    let ran: Ran
    if (this.shown.what === 'example') ran = { code: 0, stdout: await this.tools.examples.library(), stderr: '' }
    else ran = await this.run(['library'], [this.folder()])
    const answer = this.answer(ran, checks.library) as { ok: Library } | { error: { text: string } }
    if ('error' in answer) throw new Error(answer.error.text)
    return answer.ok
  }

  async fits(port: unknown, without: unknown, number: unknown): Promise<Fits> {
    if (!this.is(number)) throw new Error(OTHER)
    // A word that begins with a minus would be read as an option.
    const word = (x: unknown) => {
      if (typeof x !== 'string' || x === '' || x.startsWith('-')) throw new Error('This is no name of a thing.')
      return x
    }
    const words = [word(port), ...(without === undefined ? [] : ['--without', word(without)])]
    const ran = await this.run(['fits'], [this.folder(), ...words])
    const answer = this.answer(ran, checks.fits) as { ok: Fits } | { error: { text: string } }
    if ('error' in answer) throw new Error(answer.error.text)
    return answer.ok
  }

  /** `mechmesh new` in a folder that the person chose in the system's dialog. */
  async create(folder: string): Promise<Created> {
    const target = resolve(folder)
    const ran = await this.run(['new', '--json'], [target], { writes: true, core: false })
    const answer = this.answer(ran, checks.edit_NewAnswer) as NewAnswer
    if ('error' in answer) return { refused: answer.error.text }
    return { folder: target, notes: answer.ok.notes }
  }

  /** Why what is open can only be looked at. null: it can be changed. */
  private whyNot(): string | null {
    const { what } = this.shown
    if (what === 'nothing') return 'No project is open.'
    if (what === 'example') return LOOK_ONLY
    return this.tools.program.project()?.files ? null : 'This mechmesh program cannot change projects.'
  }

  /** The folder of the open project, also when it can only be looked at. */
  private folder(): string {
    const { what, folder } = this.shown
    if (what !== 'project' || folder === null) throw new Error(this.whyNot() ?? LOOK_ONLY)
    return folder
  }

  /** The open project, if it can be changed. */
  private project(): OpenProject & { files: Files } {
    const project = this.tools.program.project()
    const why = this.whyNot()
    if (why !== null || !project?.files) throw new Error(why ?? LOOK_ONLY)
    return project as OpenProject & { files: Files }
  }

  /** The history fits one state of one project. After another one was read, it is gone. */
  private sync(project: OpenProject) {
    if (key(project) === this.fitsTo) return
    this.history.clear()
    this.fitsTo = key(project)
  }

  /** null: another project was opened meanwhile, or this one has no files to watch any more. */
  private async reread(folder: string, number: unknown): Promise<Result | null> {
    const read = await this.tools.program.read(folder)
    if (!this.is(number)) return null
    this.tools.program.take(read)
    this.history.clear()
    this.fitsTo = key(read)
    const { view, findings, values, files } = read
    return files && { view, findings, values: values ?? { form: 'values-1', complete: false, things: [] }, files }
  }

  private async run(command: string[], rest: string[], options: { input?: string; writes?: boolean; core?: boolean } = {}): Promise<Ran> {
    const { where, appFolder } = this.tools
    const found = findProgram(where)
    if ('problem' in found) throw new Error(found.problem)
    const core = options.core === false ? null : findCore(where, found.program, appFolder)
    const args = [...command, ...(core === null ? [] : ['--core', core]), ...rest]
    const writes = options.writes ?? false
    const running = start({ program: found.program, args, env: where.env, input: options.input, ...this.limits, writes })
    if (writes) {
      // The folder stays locked until the program is gone, also when we have stopped waiting for its answer.
      const folder = rest[0] ?? ''
      this.writing.set(
        folder,
        running.ended.then(() => void this.writing.delete(folder)),
      )
    }
    return running.answer
  }

  /** Reads an answer and checks its form. Nothing of the answer goes into a message: it holds the text of the user. */
  private answer(ran: Ran, check: checks.Check): unknown {
    if (ran.code !== 0 && ran.code !== 1) throw new Error(said(ran))
    let data: unknown
    try {
      data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(ran.stdout))
    } catch {
      throw new Error(ran.code === 0 ? 'The answer of the mechmesh program cannot be used: it is not JSON text in UTF-8.' : said(ran))
    }
    if (!check(data)) throw new Error('The answer of the mechmesh program cannot be used: it does not have the form that this app reads.')
    return data
  }
}

const STALE: Extract<Outcome, { kind: 'stale' }> = { kind: 'stale', made: false, undo: null, redo: null }

const said = (ran: Ran) => (ran.stderr ? `The mechmesh program could not do its work. It said: ${ran.stderr}` : 'The mechmesh program stopped unexpectedly and said nothing.')

const key = (project: OpenProject) => JSON.stringify([project.folder, project.files?.files])

async function fingerprint(path: string): Promise<string | null> {
  try {
    return `sha256:${createHash('sha256').update(await readFile(path)).digest('hex')}`
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null
    return 'unreadable' // never equal to a fingerprint, so the project is read again and the reason is shown
  }
}

type Channel = <T>(channel: string, call: (sender: WebContents, ...args: unknown[]) => Promise<T> | T) => void

/** The channels between the page and the edits. `chooseFolder` shows the system's dialog; `added` allows the folder. */
export function joinEdits(answer: Channel, tools: EditTools, chooseFolder: (sender: WebContents) => Promise<string | null>, added: (folder: string) => void): Edits {
  const edits = new Edits(tools)
  answer('edit-state', () => edits.state())
  answer('edit', (_sender, request, project) => edits.apply(request, project))
  answer('undo', (_sender, project) => edits.undo(project))
  answer('redo', (_sender, project) => edits.redo(project))
  answer('edit-outside', (_sender, project) => edits.outside(project))
  answer('break-lock', (_sender, project) => edits.breakLock(project))
  answer('library', (_sender, project) => edits.library(project))
  answer('fits', (_sender, port, without, project) => edits.fits(port, without, project))
  answer('project-closed', () => {
    edits.closed()
  })
  answer('new-project', async (sender) => {
    const folder = await chooseFolder(sender)
    if (folder === null) return null
    const made = await edits.create(folder)
    if ('folder' in made) added(made.folder)
    return made
  })
  return edits
}
