import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import type { WebContents } from 'electron'
import type { Result } from '../shared/edit.gen'
import type { Created, EditState, Fits, Library, Outcome, Outside, Unread } from '../shared/editing'
import type { Files } from '../shared/files.gen'
import type { SystemSource } from '../shared/source'
import type { SystemView } from '../shared/system-view.gen'
import * as checks from './answer-check.cjs'
import { Fault } from './answer-of'
import { endIt, OverTime, start, tooLarge, type Ran, type Running } from './edit-run'
import { findCore, findProgram, type Where } from './find-program'
import type { FixtureSource } from './fixture-source'
import { History, type MOST, type Direction, type Step } from './history'
import { LIMITS, type Limits, type OpenProject, type ProgramSource, type Read } from './program-source'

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
  /** Why this project can never be changed here, or null. */
  lookOnly: string | null
  /** Did the program understand the project file at the last reading? */
  readable: boolean
  /** Why it cannot be changed until it was read again, or null. */
  unread: string | null
}

/** A program that writes into a folder. */
interface Writer {
  process: number | undefined
  done: Promise<void>
}

/** At most so many calls wait for one folder. The page has a limit of its own, but the shell does not trust it. */
const MOST_TURNS = 100

/** Operations of the page, or a step of the history. */
type What = { ops: unknown[]; answers?: number } | Direction

const OTHER = 'Another project is open now, so this was not done.'
const LOOK_ONLY = 'This is a prepared example. It can only be looked at.'
const UNREAD = 'The project cannot be read any more, so it can only be looked at. What you see is from the last time. Press “Check again” when the reason is gone.'
const UNREADABLE = 'The project file has a mistake that must be corrected in the text first. After that press “Check again”.'
const COULD_NOT = 'The mechmesh program could not do its work.'
const NOT_ALLOWED = 'This request is not allowed: it must hold a list of operations, and nothing else.'
const ASK_AGAIN = 'The project changed while this question was open. Ask again.'
const NO_MORE = 'Earlier steps can no longer be undone here.'
const CHANGED = `The file was changed outside. ${NO_MORE}`

/** Everything about changing a project, without a window: joinEdits gives it its channels. */
export class Edits {
  private readonly history: History
  private readonly limits: Limits
  /** The project and the files that the history fits. */
  private fitsTo = ''
  private fitsFolder = ''
  /** The folders with a writing program whose work is not taken in yet, each with these programs. */
  private readonly writing = new Map<string, Set<Writer>>()
  /** What becomes of a change whose program is over its time limit, by the number of the project. */
  private readonly lates = new Map<unknown, Promise<Outcome>>()
  /** Questions that write nothing: one of each kind at a time. */
  private readonly asked = new Map<string, Running>()
  private lockedSeen: string | null = null
  /** The last question that a refusal became, and the project and files that it was about. */
  /** Why the history was cleared or shortened, until an answer has taken it to the page. */
  private forgotten: string | null = null
  private saidLimit = false
  private listed = { number: 0, about: '' }
  /** The last reading or writing of each folder, for which the next one waits, and how many there are. */
  private readonly turns = new Map<string, { last: Promise<unknown>; count: number }>()
  /** Changes that were asked for and are not finished, and the ones among them that are over their time limit. */
  private saves = 0
  private over = 0
  private readonly watchers = new Set<() => void>()
  private shown: Shown = { what: 'nothing', folder: null, number: 0, lookOnly: null, readable: true, unread: null }

  constructor(private readonly tools: EditTools) {
    this.history = tools.history ?? new History()
    this.limits = tools.limits ?? LIMITS
  }

  /**
   * Reads a project, in turn with its edits, and makes it the open one. The same one again is read again.
   * `lookOnly`: a sentence that says why it cannot be changed.
   */
  open(folder: string, lookOnly: string | null = null): Promise<SystemView> {
    const at = resolve(folder)
    return this.reading(at, async () => {
      const read = await this.tools.program.read(at)
      // These two belong together: nothing may come between the new project and its new number.
      this.tools.program.take(read)
      this.show('project', at, lookOnly)
      this.shown.readable = read.view.readable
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

  private show(what: Shown['what'], folder: string | null, lookOnly: string | null = null) {
    const { shown: now } = this
    const same = now.what === what && now.folder === folder
    this.shown = { what, folder, lookOnly, readable: true, unread: null, number: same ? now.number : now.number + 1 }
    if (!same) this.lockedSeen = null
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

  /** How many changes were asked for and are not finished: they wait for their turn, or their program still works. */
  saving(): number {
    return this.saves
  }

  /** Does one of them take longer than the time limit? */
  overTime(): boolean {
    return this.over > 0
  }

  /** Calls the listener when one of these two may have changed. The function that comes back ends that. */
  watch(listener: () => void): () => void {
    this.watchers.add(listener)
    return () => this.watchers.delete(listener)
  }

  private counted(saves: number, over: number) {
    this.saves += saves
    this.over += over
    for (const listener of this.watchers) listener()
  }

  /** Counts a change until it is finished. What it says over its time limit is not its end. */
  private saved<T>(change: Promise<T>, end: (said: T) => Promise<unknown> = () => Promise.resolve()): Promise<T> {
    this.counted(1, 0)
    void change.then(end).then(noMatter, noMatter).then(() => {
      this.counted(-1, 0)
    })
    return change
  }

  /** Waits until no program writes into this folder. */
  async settled(folder: string) {
    await Promise.all([...(this.writing.get(resolve(folder)) ?? [])].map((w) => w.done))
  }

  /**
   * Reading and changing one project happen one after another, so that no view is made between the two files of an
   * edit, and no older view comes after a newer one. A program that outlived its time limit is not waited for: then
   * the call is refused, also a reading one, because it could see one file from before the change and one from after it.
   */
  reading<T>(folder: string, work: () => Promise<T>): Promise<T> {
    const at = resolve(folder)
    const turn = this.turns.get(at) ?? { last: Promise.resolve(), count: 0 }
    if (turn.count > MOST_TURNS) return Promise.reject(new Error(`This was not done, because ${MOST_TURNS} other things are waiting already for this project.`))
    const next = turn.last.then(() => {
      const [writer] = this.writing.get(at) ?? []
      if (writer) throw new Error(`The mechmesh program is still working on the last change of this project. Try again when it has ended. ${endIt(writer.process)}`)
      return work()
    })
    turn.count++
    turn.last = next.then(noMatter, noMatter).then(() => {
      if (--turn.count === 0) this.turns.delete(at)
    })
    this.turns.set(at, turn)
    return next
  }

  state(): EditState {
    const { number } = this.shown
    const why = this.whyNot()
    if (why !== null) return { project: number, editable: false, why, forgotten: null, values: null, question: null, undo: null, redo: null }
    const project = this.project()
    this.sync(project)
    return { project: number, editable: true, why: null, forgotten: this.takeForgotten(), values: project.values, question: this.listed.about === key(project) ? this.listed.number : null, ...this.history.titles() }
  }

  /** `request` is what the page sent: `{ops}` or `{ops, answers}`. It never names a folder, `made_for` or `take_back`. */
  apply(request: unknown, number: unknown): Promise<Outcome> {
    const only = typeof request === 'object' && request !== null && ['ops', 'ops,answers'].includes(Object.keys(request).join())
    const { ops, answers } = (only ? request : {}) as { ops?: unknown; answers?: unknown }
    // The names of the operations are not looked at: the program checks them.
    if (!Array.isArray(ops) || ops.length === 0 || (answers !== undefined && typeof answers !== 'number')) return Promise.reject(new Error(NOT_ALLOWED))
    let plain: unknown[]
    try {
      plain = JSON.parse(JSON.stringify(ops)) as unknown[]
    } catch {
      return Promise.reject(new Error(NOT_ALLOWED)) // a circle, or a value that JSON does not have
    }
    if (broken(plain)) return Promise.reject(new Error('This text holds a character that is broken in half, so it cannot be saved. Type it again.'))
    return this.change({ ops: plain, ...(answers === undefined ? {} : { answers }) }, number)
  }

  undo(number: unknown): Promise<Outcome> {
    return this.change('undo', number)
  }

  redo(number: unknown): Promise<Outcome> {
    return this.change('redo', number)
  }

  private change(what: What, number: unknown): Promise<Outcome> {
    if (!this.is(number)) return Promise.resolve(STALE)
    let folder: string
    try {
      folder = this.project().folder
    } catch (e) {
      return Promise.reject(e as Error)
    }
    return this.saved(
      this.reading(folder, () => this.changeNow(folder, what, number)),
      (outcome) => (outcome.kind === 'working' ? this.late(number) : Promise.resolve()),
    )
  }

  private async changeNow(folder: string, what: What, number: unknown): Promise<Outcome> {
    if (!this.is(number)) return STALE // it waited for its turn, and another project was opened meanwhile
    this.lates.delete(number)
    const project = this.project()
    this.sync(project)
    // The step is taken here and not when the call came: what had its turn before this may have changed the history.
    const step = typeof what === 'string' ? this.history.peek(what) : null
    if (step === undefined) return { kind: 'nothing', forgotten: this.takeForgotten(), ...this.titles() }
    const { ops, answers } = typeof what === 'string' ? {} : what
    // The files of the question are the ones of the project, or nothing is done: so `made_for` names what was shown.
    if (answers !== undefined && (answers !== this.listed.number || this.listed.about !== key(project))) throw new Error(ASK_AGAIN)
    const request = { form: 'edit-1', made_for: project.files.files, ...(step === null ? { ops } : { take_back: step.patch }) }
    const running = this.start(['edit'], [folder, '--request', '-'], { input: JSON.stringify(request), writes: true })
    const free = this.hold(folder, running.process)
    const end = (ran: Ran | null) => this.end(ran, folder, number, what, step).finally(free)
    let ran: Ran
    try {
      ran = await running.answer
    } catch (e) {
      if (e instanceof OverTime) {
        // Nobody waits any more, but the answer is still taken when it comes. The folder stays held until then.
        this.counted(0, 1)
        const late = running.ended.then(end).finally(() => {
          this.counted(0, -1)
        })
        late.catch(noMatter)
        this.lates.set(number, late)
        return { kind: 'working', message: e.message, ...this.history.titles() }
      }
      free() // it was never started, so nothing was written
      throw e
    }
    return end(ran)
  }

  /** A program that changes the project has ended: what did it do? */
  private async end(ran: Ran | null, folder: string, number: unknown, what: What, step: Step | null): Promise<Outcome> {
    const got = this.usable(ran, checks.edit_Answer)
    // Only the last answer counts: a lock that was there earlier may be another one now.
    this.lockedSeen = 'answer' in got && 'error' in got.answer && got.answer.error.code === 'busy' ? folder : null
    if (!('answer' in got)) {
      if (!this.is(number)) return { ...STALE, made: null }
      const { read, unread, changed } = await this.readAgain(folder, number, false)
      if (!this.is(number)) return { ...STALE, made: null }
      const message = changed
        ? `The change may have been made, but the program’s answer could not be read. It cannot be undone here, and neither can earlier steps. ${got.why}`
        : `The change was not made. ${got.why}`
      return { kind: 'unknown', message, ...(got.details ? { details: got.details } : {}), changed, reread: read, unread, ...this.titles() }
    }
    const { answer } = got
    if (!this.is(number)) return { ...STALE, made: 'ok' in answer }
    if ('error' in answer) {
      const { code } = answer.error
      const asks = code === 'has-uses' || code === 'busy'
      if (asks) this.listed = { number: this.listed.number + 1, about: key(this.project()) }
      if (code !== 'changed-since') return { kind: 'refused', refusal: answer.error, reread: null, unread: null, ...(asks ? { question: this.listed.number } : {}), ...this.titles() }
      const { read, unread } = await this.readAgain(folder, number, true)
      return this.is(number) ? { kind: 'refused', refusal: answer.error, reread: read, unread, ...this.titles() } : STALE
    }
    const { title, names, gone, notes, patch, result } = answer.ok
    this.tools.program.update(result)
    if (step !== null) {
      if (!this.history.moved(what as Direction, step, patch)) this.forget(NO_MORE)
    } else if (!this.history.push(title, patch)) this.forget(`This step is too large to keep, so it cannot be undone. ${NO_MORE}`)
    const dropped = this.history.takeDropped()
    if (dropped !== null && !this.saidLimit) {
      this.saidLimit = true
      this.forgotten = LIMIT[dropped](this.history.most)
    }
    this.fitsTo = key(this.project())
    return { kind: 'done', done: { title, names, notes, gone, result }, forgotten: this.takeForgotten(), ...this.titles() }
  }

  /** What became of the change whose program was over its time limit, however long that takes. */
  late(number: unknown): Promise<Outcome> {
    return this.lates.get(number) ?? Promise.reject(new Error('No change is waited for.'))
  }

  /** While what is open can only be looked at, nothing can be undone. */
  private titles() {
    return this.whyNot() === null ? this.history.titles() : { undo: null, redo: null }
  }

  /** Looks whether somebody else changed the files. null: nobody did, or a program of ours is writing them now. */
  async outside(number: unknown): Promise<Outside | null> {
    const { what, folder } = this.shown
    if (!this.is(number) || what !== 'project' || folder === null || this.writing.has(folder)) return null
    return this.reading(folder, () => this.outsideNow(folder, number))
  }

  private async outsideNow(folder: string, number: unknown): Promise<Outside | null> {
    const project = this.tools.program.project()
    if (!this.is(number) || !project?.files) return null
    const before = this.shown.unread
    if (before === null) {
      const now = await Promise.all(Object.entries(project.files.files).map(async ([name, was]) => (await fingerprint(join(folder, name))) === was))
      if (now.every(Boolean) || !this.is(number)) return null
    }
    const { read, unread, changed } = await this.readAgain(folder, number, before === null)
    if (!this.is(number) || (unread !== null && before !== null)) return null // it was said already
    if (unread !== null) return { result: null, ...unread, ...this.titles() }
    if (read === null) return null
    return { result: read, message: changed ? CHANGED : 'The project can be read again.', ...this.titles() }
  }

  async breakLock(number: unknown): Promise<string> {
    if (!this.is(number)) throw new Error(OTHER)
    const { folder } = this.project()
    return this.saved(this.reading(folder, async () => {
      if (!this.is(number)) throw new Error(OTHER)
      if (this.lockedSeen !== folder) throw new Error('A lock can only be removed after a change was refused because of it.')
      const ran = await this.write(folder, ['edit'], [folder, '--break-lock'])
      if (ran.code !== 0) throw new Fault(COULD_NOT, ran.stderr)
      this.lockedSeen = null
      return ran.stdout.toString('utf8').trim().slice(0, 600)
    }))
  }

  async library(number: unknown): Promise<Library> {
    if (!this.is(number)) throw new Error(OTHER)
    const ran = this.shown.what === 'example' ? { code: 0, stdout: await this.tools.examples.library(), stderr: '', tooLarge: false } : await this.ask('library', [this.folder()])
    return this.answer(ran, checks.library)
  }

  async fits(port: unknown, without: unknown, number: unknown): Promise<Fits> {
    if (!this.is(number)) throw new Error(OTHER)
    // A word that begins with a minus would be read as an option.
    const word = (x: unknown) => {
      if (typeof x !== 'string' || x === '' || x.startsWith('-')) throw new Error('This is no name of a thing.')
      return x
    }
    const words = [word(port), ...(without === undefined ? [] : ['--without', word(without)])]
    return this.answer(await this.ask('fits', [this.folder(), ...words]), checks.fits)
  }

  /** `mechmesh new` in a folder that the person chose in the system's dialog. */
  create(folder: string): Promise<Created> {
    const target = resolve(folder)
    return this.saved(this.reading(target, async () => {
      const ran = await this.write(target, ['new', '--json'], [target], false)
      const got = this.usable(ran, checks.edit_NewAnswer)
      if (!('answer' in got)) throw new Fault(`${got.why} The project may have been made in the folder “${target}”.`, got.details)
      return 'error' in got.answer ? { refused: got.answer.error.text } : { folder: target, notes: got.answer.ok.notes }
    }))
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

  /** Why what is open can only be looked at. null: it can be changed. */
  private whyNot(): string | null {
    const { what, lookOnly, unread } = this.shown
    if (what === 'nothing') return 'No project is open.'
    if (what === 'example') return LOOK_ONLY
    return lookOnly ?? unread ?? (this.shown.readable ? null : UNREADABLE) ?? (this.tools.program.project()?.files ? null : 'This mechmesh program cannot change projects.')
  }

  /** The history fits one state of one project. After another one was read, it is gone. */
  private sync(project: OpenProject) {
    if (key(project) === this.fitsTo) return
    const { undo, redo } = this.history.titles()
    const gone = undo !== null || redo !== null || this.forgotten !== null
    this.forget(gone && this.fitsFolder === project.folder ? CHANGED : null)
    this.fitsTo = key(project)
    this.fitsFolder = project.folder
  }

  /** The only place that clears the history. `why` goes to the person with the next answer. null: there was none of this project. */
  private forget(why: string | null) {
    this.history.clear()
    this.saidLimit = false
    this.forgotten = why
  }

  private takeForgotten() {
    const { forgotten } = this
    this.forgotten = null
    return forgotten
  }

  /**
   * Reads the open project again, inside a turn. The history goes if the files are not the ones it fits, or if
   * `forget` says so. When the project cannot be read, it can only be looked at from now on, until it can.
   */
  private async readAgain(folder: string, number: unknown, forget: boolean): Promise<{ read: Result | null; unread: Unread | null; changed: boolean }> {
    const before = this.tools.program.project()
    let read: Read
    try {
      read = await this.tools.program.read(folder, 'again')
    } catch (e) {
      if (!this.is(number)) return { read: null, unread: null, changed: true }
      this.shown = { ...this.shown, unread: UNREAD }
      return { read: null, unread: { message: UNREAD, details: e instanceof Error ? e.message.slice(0, 600) : '' }, changed: true }
    }
    const changed = before === null || key(before) !== key(read)
    if (!this.is(number)) return { read: null, unread: null, changed }
    this.shown = { ...this.shown, readable: read.view.readable, unread: null }
    this.tools.program.take(read)
    if (forget) this.forget(CHANGED)
    this.sync(read)
    this.forgotten = null // who asked for this reading says it in the same breath
    const { view, findings, values, files } = read
    return { read: files && { view, findings, values: values ?? { form: 'values-1', complete: false, things: [] }, files }, unread: null, changed }
  }

  private start(command: string[], rest: string[], options: { input?: string; writes: boolean; core?: boolean }): Running {
    const { where, appFolder } = this.tools
    const found = findProgram(where)
    if ('problem' in found) throw new Error(found.problem)
    const core = options.core === false ? null : findCore(where, found.program, appFolder)
    const args = [...command, ...(core === null ? [] : ['--core', core]), ...rest]
    return start({ program: found.program, args, env: where.env, input: options.input, ...this.limits, writes: options.writes })
  }

  /** Marks a folder as being written. The function that comes back ends that. */
  private hold(folder: string, process: number | undefined): () => void {
    let done: () => void = () => undefined
    const writer: Writer = { process, done: new Promise((d) => (done = d)) }
    const all = this.writing.get(folder) ?? new Set()
    this.writing.set(folder, all.add(writer))
    return () => {
      all.delete(writer)
      if (all.size === 0) this.writing.delete(folder)
      done()
    }
  }

  /** A program that writes and gives no patch. The folder stays held until it is gone, also after the time limit. */
  private write(folder: string, command: string[], rest: string[], core = true): Promise<Ran> {
    const running = this.start(command, rest, { writes: true, core })
    void running.ended.then(this.hold(folder, running.process))
    return running.answer
  }

  /** A question that writes nothing. A new one ends the old one of the same kind, whose answer nobody needs. */
  private async ask(command: string, rest: string[]): Promise<Ran> {
    this.asked.get(command)?.stop()
    const running = this.start([command], rest, { writes: false })
    this.asked.set(command, running)
    try {
      return await running.answer
    } finally {
      if (this.asked.get(command) === running) this.asked.delete(command)
    }
  }

  /** Reads the answer to a question. */
  private answer<T>(ran: Ran, check: checks.Check<{ ok: T } | { error: { text: string } }>): T {
    const got = this.usable(ran, check)
    if (!('answer' in got)) throw new Fault(got.why, got.details)
    if ('error' in got.answer) throw new Error(got.answer.error.text)
    return got.answer.ok
  }

  /**
   * Reads an answer and checks its form. It must also fit the way in which the program ended: 0 with `ok`, 1 with
   * `error`. Nothing of the answer goes into a sentence: it holds the text of the user.
   */
  private usable<T extends object>(ran: Ran | null, check: checks.Check<T>): { answer: T } | { why: string; details?: string } {
    if (ran === null) return { why: 'The mechmesh program ended without an answer.' }
    const { code, stderr: details } = ran
    if (ran.tooLarge) return { why: tooLarge(this.limits.bytes), details }
    const stopped = { why: details ? COULD_NOT : 'The mechmesh program stopped unexpectedly and said nothing.', details }
    if (code !== 0 && code !== 1) return stopped
    let data: unknown
    try {
      data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(ran.stdout))
    } catch {
      return code === 0 ? { why: 'The answer of the mechmesh program cannot be used: it is not JSON text in UTF-8.', details } : stopped
    }
    if (!check(data)) return { why: 'The answer of the mechmesh program cannot be used: it does not have the form that this app reads.', details }
    if ('ok' in data !== (code === 0)) return { why: 'The answer of the mechmesh program cannot be used: it does not fit the way in which the program ended.', details }
    return { answer: data }
  }
}

const STALE: Extract<Outcome, { kind: 'stale' }> = { kind: 'stale', made: false, undo: null, redo: null }

const noMatter = () => undefined

const LIMIT = {
  steps: ({ steps }: typeof MOST) => `Undo keeps the last ${steps} changes. Older ones can no longer be undone.`,
  size: ({ bytes }: typeof MOST) => `Undo and Redo keep at most ${bytes / 1024 / 1024} MB of changes. Some can no longer be taken back or done again.`,
}

/** Half of a character that needs two: no file can hold it. */
const broken = (x: unknown): boolean => (typeof x === 'string' ? /\p{Surrogate}/u.test(x) : typeof x === 'object' && x !== null && Object.entries(x).some((e) => e.some(broken)))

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
  answer('edit-late', (_sender, project) => edits.late(project))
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
