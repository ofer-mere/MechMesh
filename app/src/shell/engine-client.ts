import { spawn, type ChildProcess } from 'node:child_process'
import { dirname } from 'node:path'
import type { Acted, Actions, Answer, Call, Event, HelloAnswer, Nothing, Report, Started, State, Watched } from '../shared/control.gen'
import type { Check } from './answer-check.cjs'
import * as made from './answer-check.cjs'
import { findCore, type Program, type Where } from './find-program'

/** The check of one form of proto/, by the name that make-validators.mjs gives it: control_State. */
export function form(name: string): Check {
  const check = (made as unknown as Record<string, Check | undefined>)[name]
  if (!check) throw new Error(`There is no form ${name} in proto/.`)
  return check
}
const call_ = form('control_Call')
const answer_ = form('control_Answer')
const event_ = form('control_Event')
const state_ = form('control_State')
const nothing_ = form('control_Nothing')

/** An answer that has one of two forms. */
function either(a: Check, b: Check): Check {
  const check: Check = (data): data is unknown => {
    const ok = a(data) || b(data)
    check.errors = ok ? null : (b.errors ?? null)
    return ok
  }
  return check
}

type Union<T> = T extends unknown ? keyof T : never
type CallName = Union<Call['call']>
type Parameters<K extends CallName> = Extract<Call['call'], Record<K, unknown>>[K]

/** What each call is answered with. The schema of an answer alone allows any of them. */
interface Answers {
  hello: HelloAnswer
  trust: Nothing
  /** With places only if a body follows a written path. */
  start: Nothing | Started
  pause: State
  resume: State
  stop: State
  step: State
  speed: State
  state: State
  watch_link: Watched
  unwatch_link: Nothing
  act: Acted
  actions: Actions
  report: Report
}
const FORMS: Record<CallName, Check> = {
  hello: form('control_HelloAnswer'),
  trust: nothing_,
  start: either(nothing_, form('control_Started')),
  pause: state_,
  resume: state_,
  stop: state_,
  step: state_,
  speed: state_,
  state: state_,
  watch_link: form('control_Watched'),
  unwatch_link: nothing_,
  act: form('control_Acted'),
  actions: form('actions'),
  report: form('report'),
}

export interface EngineLimits {
  /** How long the engine may take to say hello. */
  hello: number
  /** How long it may take for any other answer. A part of the project may keep it waiting for up to a minute. */
  answer: number
  /** How long it may live after its input was closed. */
  end: number
  /** The longest line, in bytes. */
  line: number
}
export const ENGINE_LIMITS: EngineLimits = { hello: 30_000, answer: 120_000, end: 2_000, line: 16 * 1024 * 1024 }
const MOST_OPEN_CALLS = 100

export interface EngineListener {
  /** News of the engine, in its order. A state that answers a call comes here too. */
  event(event: Event['event']): void
  /** The engine is gone, and nobody asked it to go. Called once, with a sentence for people. */
  gone(why: string): void
}

/** How to start `mechmesh engine` for a folder, or a sentence that says why it is not possible. */
export function engineCommand(program: Program, where: Where, appFolder: string, folder: string): { file: string; args: string[]; cwd: string; env: NodeJS.ProcessEnv } {
  // An engine may start code of the core library. So the library comes from beside the program or from the repository
  // of the app, and never from an environment variable or the current folder.
  const core = findCore({ env: {}, beside: [] }, program, appFolder)
  if (core === null) throw new Error('The core library was not found beside the mechmesh program, so nothing can run.')
  const env: NodeJS.ProcessEnv = { ...where.env, ...program.env }
  for (const name of Object.keys(env)) if (name.toUpperCase() === 'MECHMESH_CORE') Reflect.deleteProperty(env, name)
  return { file: program.file, args: [...program.args, 'engine', '--core', core, folder], cwd: dirname(program.args[0] ?? program.file), env }
}

interface Waiting {
  name: CallName
  done: (ok: unknown) => void
  fail: (e: Error) => void
  timer: NodeJS.Timeout
}

/**
 * One running engine: a program that speaks the control interface, version 0, in the forms of contract number 1: one JSON
 * object on each line.
 * It is started without a shell. Nothing that it says is used before its form was checked.
 */
export class EngineClient {
  private readonly child: ChildProcess
  private readonly waiting = new Map<number, Waiting>()
  private readonly ended: Promise<void>
  private pieces: Buffer[] = []
  private length = 0
  private said = ''
  private last = 0
  /** Why nothing more is sent or read. */
  private over: string | null = null

  constructor(
    command: ReturnType<typeof engineCommand>,
    private readonly listener: EngineListener,
    private readonly limits: EngineLimits = ENGINE_LIMITS,
  ) {
    try {
      this.child = spawn(command.file, command.args, { cwd: command.cwd, env: command.env, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true })
    } catch (e) {
      throw new Error(`The mechmesh program cannot be started (${(e as NodeJS.ErrnoException).code ?? 'unknown reason'}).`)
    }
    const { child } = this
    this.ended = new Promise((done) => {
      child.once('error', (e: NodeJS.ErrnoException) => {
        this.fail(`The mechmesh program cannot be started (${e.code ?? 'unknown reason'}).`)
        if (child.pid === undefined) done()
      })
      child.once('exit', () => {
        done()
      })
    })
    // 'close' comes after the last word of the program was read, so its own reason is known then.
    child.once('close', (code) => {
      const words = this.said.trim().slice(-600)
      if (words.includes("unrecognized subcommand 'engine'")) this.fail('This mechmesh program is older than the app. It can check projects, but it cannot run them for the app.')
      this.fail(`The engine stopped unexpectedly${code === null ? '' : ` (exit code ${code})`}. ${words ? `It said: ${words}` : 'It said nothing.'}`)
    })
    child.stdin?.on('error', () => undefined) // it has ended; 'close' tells why
    child.stdout?.on('data', (piece: Buffer) => {
      this.read(piece)
    })
    child.stderr?.on('data', (piece: Buffer) => {
      this.said = (this.said + piece.toString('utf8')).slice(-4096)
    })
  }

  call<K extends CallName>(name: K, parameters: Parameters<K>): Promise<Answers[K]> {
    if (this.over !== null) return Promise.reject(new Error(this.over))
    if (this.waiting.size >= MOST_OPEN_CALLS) return Promise.reject(new Error('The engine has not answered the last calls yet.'))
    const id = ++this.last
    const line = { id, call: { [name]: parameters } }
    if (!call_(line)) return Promise.reject(new Error(`The app wanted to send a call that has not the right form (${name}).`))
    return new Promise((done, fail) => {
      const wait = name === 'hello' ? this.limits.hello : this.limits.answer
      const timer = setTimeout(() => {
        this.fail(`The engine did not answer within ${Math.round(wait / 1000)} seconds, so the app stopped it.`)
      }, wait)
      this.waiting.set(id, { name, done: done as (ok: unknown) => void, fail, timer })
      this.child.stdin?.write(JSON.stringify(line) + '\n')
    })
  }

  /** Ends the engine: closes its input, and stops the process if it is still there after a while. */
  close(): Promise<void> {
    if (this.over === null) this.finish('The run was ended.')
    return this.ended
  }

  private read(piece: Buffer) {
    let rest = piece
    for (let end; this.over === null && (end = rest.indexOf(10)) >= 0; rest = rest.subarray(end + 1)) {
      if (this.length + end > this.limits.line) break
      const line = Buffer.concat([...this.pieces, rest.subarray(0, end)])
      this.pieces = []
      this.length = 0
      this.line(line)
    }
    if (this.over !== null) return
    this.pieces.push(rest)
    this.length += rest.length
    if (this.length > this.limits.line) this.fail(`The engine sent a line of more than ${Math.round(this.limits.line / 1024 / 1024)} MB, so the app stopped it.`)
  }

  private line(bytes: Buffer) {
    let data: unknown
    try {
      data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes))
    } catch {
      this.fail('The engine said something that is not JSON text, so the app stopped it.')
      return
    }
    const isEvent = typeof data === 'object' && data !== null && 'event' in data
    const check = isEvent ? event_ : answer_
    if (!check(data)) {
      this.wrong(check)
      return
    }
    if (isEvent) {
      this.listener.event((data as Event).event)
      return
    }
    const answer = data as Answer
    if (answer.id === null) {
      // No answer to one of our calls, and it can come before older answers: the engine could not read a line of ours.
      this.fail(`The engine could not read what the app sent${'error' in answer ? ` (${answer.error.text})` : ''}. The app and the program may not have the same version.`)
      return
    }
    const one = this.waiting.get(answer.id)
    if (!one) {
      this.fail('The engine answered a call that nobody made. The app and the program may not have the same version.')
      return
    }
    if ('ok' in answer && !FORMS[one.name](answer.ok)) {
      this.wrong(FORMS[one.name])
      return
    }
    // At once, and not when the promise is looked at: an event behind this line is newer than this answer.
    if ('ok' in answer && FORMS[one.name] === state_) this.listener.event({ state: answer.ok as State })
    this.waiting.delete(answer.id)
    clearTimeout(one.timer)
    if ('ok' in answer) one.done(answer.ok)
    else one.fail(new Error(answer.error.text))
  }

  private wrong(check: Check) {
    const first = check.errors?.[0]
    this.fail(`The engine said something in a form that this app does not know (at “${first?.instancePath.slice(0, 120) || '/'}”: ${first?.message ?? 'not as it should be'}). The app and the program may not have the same version.`)
  }

  private fail(why: string) {
    if (this.over !== null) return
    this.finish(why)
    this.listener.gone(why)
  }

  private finish(why: string) {
    this.over = why
    this.pieces = []
    for (const w of this.waiting.values()) {
      clearTimeout(w.timer)
      w.fail(new Error(why))
    }
    this.waiting.clear()
    this.child.stdin?.end()
    const timer = setTimeout(() => {
      this.child.kill('SIGKILL')
    }, this.limits.end)
    void this.ended.then(() => {
      clearTimeout(timer)
    })
  }
}
