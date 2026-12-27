import { spawn } from 'node:child_process'
import { dirname } from 'node:path'
import type { Program } from './find-program'

export interface Ran {
  code: number | null
  stdout: Buffer
  stderr: string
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
   * true: the program changes files. It is then never ended, also not after the time limit, and it goes on when the
   * app is closed. To end it in the middle would leave its lock, or one of two files written.
   */
  writes: boolean
}

export interface Running {
  /** Fails after the time limit, also when the program still runs. */
  answer: Promise<Ran>
  /** The program is gone. Never fails. */
  ended: Promise<void>
}

/** Starts the program without a command shell. */
export function start({ program, args, env, input, milliseconds, bytes, writes }: Call): Running {
  let ended: () => void = () => undefined
  const gone = new Promise<void>((done) => (ended = done))
  const answer = new Promise<Ran>((done, fail) => {
    let child: ReturnType<typeof spawn>
    try {
      child = spawn(program.file, [...program.args, ...args], {
        cwd: dirname(program.args[0] ?? program.file), // never the project folder
        env: { ...env, ...program.env },
        windowsHide: true,
        detached: writes,
        stdio: ['pipe', 'pipe', 'pipe'],
      })
    } catch (e) {
      ended()
      fail(new Error(`The mechmesh program cannot be started (${(e as NodeJS.ErrnoException).code ?? 'unknown reason'}).`))
      return
    }
    const out: Buffer[] = []
    let size = 0
    let said = ''
    const giveUp = (words: string) => {
      if (!writes) child.kill('SIGKILL')
      fail(new Error(words))
    }
    const timer = setTimeout(() => {
      giveUp(
        writes
          ? `The mechmesh program did not answer within ${Math.round(milliseconds / 1000)} seconds. It is left to finish; until then the project cannot be changed.`
          : `The mechmesh program did not answer within ${Math.round(milliseconds / 1000)} seconds, so the app stopped it.`,
      )
    }, milliseconds)
    child.stdout?.on('data', (piece: Buffer) => {
      size += piece.length
      if (size <= bytes) out.push(piece)
      else {
        out.length = 0
        giveUp(`The answer of the mechmesh program is larger than ${Math.round(bytes / 1024 / 1024)} MB.`)
      }
    })
    child.stderr?.on('data', (piece: Buffer) => {
      if (said.length < 600) said += piece.toString('utf8')
    })
    child.stdin?.on('error', () => undefined) // a program that ends without reading: its exit code says enough
    child.on('error', (e: NodeJS.ErrnoException) => {
      clearTimeout(timer)
      ended()
      fail(new Error(`The mechmesh program cannot be started (${e.code ?? 'unknown reason'}).`))
    })
    child.on('close', (code) => {
      clearTimeout(timer)
      ended()
      done({ code, stdout: Buffer.concat(out), stderr: said.trim().slice(0, 600) })
    })
    child.stdin?.end(input ?? '')
  })
  return { answer, ended: gone }
}
