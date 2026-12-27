import { spawn } from 'node:child_process'
import { dirname } from 'node:path'
import { Fault } from './answer-of'
import type { Program } from './find-program'

export interface Ran {
  code: number | null
  stdout: Buffer
  stderr: string
  /** The answer was larger than the limit, so `stdout` is empty. */
  tooLarge: boolean
}

export interface Call {
  program: Program
  args: string[]
  env: NodeJS.ProcessEnv
  /** What goes to the standard input. */
  input?: string
  milliseconds: number
  bytes: number
  /**
   * true: the program changes files. It is then never ended, also not after a limit, and it goes on when the app is
   * closed. To end it in the middle would leave its lock, or one of two files written.
   */
  writes: boolean
}

export interface Running {
  process: number | undefined
  /** Fails when the program cannot be started, and after a limit. A writing program fails only with OverTime then. */
  answer: Promise<Ran>
  /** The program is gone, and this is what it said, also after the time limit. null: it never ran. Never fails. */
  ended: Promise<Ran | null>
  /** Ends the program, unless it writes. */
  stop: () => void
}

/** A writing program did not answer in time. It still runs, and nobody but the person may end it. */
export class OverTime extends Fault {}

/** Starts the program without a command shell. */
export function start({ program, args, env, input, milliseconds, bytes, writes }: Call): Running {
  let ended: (ran: Ran | null) => void = () => undefined
  const gone = new Promise<Ran | null>((done) => (ended = done))
  let child: ReturnType<typeof spawn> | undefined
  let stop: () => void = () => undefined
  const answer = new Promise<Ran>((done, fail) => {
    const cannotStart = (e: unknown) => {
      ended(null)
      fail(new Error(`The mechmesh program cannot be started (${(e as NodeJS.ErrnoException).code ?? 'unknown reason'}).`))
    }
    try {
      child = spawn(program.file, [...program.args, ...args], {
        cwd: dirname(program.args[0] ?? program.file), // never the project folder
        env: { ...env, ...program.env },
        windowsHide: true,
        detached: writes,
        stdio: ['pipe', 'pipe', 'pipe'],
      })
    } catch (e) {
      cannotStart(e)
      return
    }
    const running = child
    const out: Buffer[] = []
    let size = 0
    let said = ''
    const giveUp = (words: string) => {
      running.kill('SIGKILL')
      fail(new Error(words))
    }
    const seconds = Math.round(milliseconds / 1000)
    const timer = setTimeout(() => {
      if (!writes) giveUp(`The mechmesh program did not answer within ${seconds} seconds, so the app stopped it.`)
      else fail(new OverTime(`The mechmesh program did not answer within ${seconds} seconds. It is left to finish; until then the project cannot be changed. ${endIt(running.pid)}`))
    }, milliseconds)
    stop = () => {
      if (!writes) giveUp('A newer question took the place of this one.')
    }
    running.stdout?.on('data', (piece: Buffer) => {
      size += piece.length
      if (size <= bytes) out.push(piece)
      else {
        out.length = 0
        if (!writes) giveUp(tooLarge(bytes))
      }
    })
    running.stderr?.on('data', (piece: Buffer) => {
      if (said.length < 600) said += piece.toString('utf8')
    })
    running.stdin?.on('error', () => undefined) // a program that ends without reading: its exit code says enough
    running.on('error', (e) => {
      clearTimeout(timer)
      cannotStart(e)
    })
    running.on('close', (code) => {
      clearTimeout(timer)
      const ran = { code, stdout: Buffer.concat(out), stderr: said.trim().slice(0, 600), tooLarge: size > bytes }
      ended(ran)
      done(ran)
    })
    running.stdin?.end(input ?? '')
  })
  return { process: child?.pid, answer, ended: gone, stop }
}

export const tooLarge = (bytes: number) => `The answer of the mechmesh program is larger than ${Math.round(bytes / 1024 / 1024)} MB.`

/** What a person can do about a writing program that never ends. The app does not do it: it could cut a file in half. */
export const endIt = (process: number | undefined) =>
  `If it never ends, end the process ${process ?? 'mechmesh'} in the list of running programs of your system.`
