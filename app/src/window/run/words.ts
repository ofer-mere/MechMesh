import { visible, type Visible } from '../../map/visible'
import type { LifeEvent, Speed, State } from '../../shared/run'

/** 1041666 -> "0.001 041 666 s". All nine places, so that no two moments look the same. */
export function moment(ns: number): Visible {
  const whole = Math.floor(ns / 1e9)
  const rest = String(ns - whole * 1e9).padStart(9, '0')
  return visible(`${whole}.${rest.slice(0, 3)}\u202f${rest.slice(3, 6)}\u202f${rest.slice(6)} s`)
}

/** A length of time without needless places: 10000000000 -> "10 s". */
export const duration = (ns: number) => visible(`${ns / 1e9} s`)

/** The places of the speed control: 0.0001, 0.0002, 0.0005, 0.001 ... 1000. Each has its exact number. */
export const SPEEDS: readonly number[] = [...[-4, -3, -2, -1, 0, 1, 2].flatMap((e) => [1, 2, 5].map((n) => Number(`${n}e${e}`))), 1000]
export const REAL_TIME = SPEEDS.indexOf(1)

export function speedWords(speed: Speed): string {
  if (speed === 'max') return 'as fast as possible'
  if (speed === 1) return 'real time'
  return speed < 1 ? `${Number((1 / speed).toPrecision(3))} times slower than real time` : `${Number(speed.toPrecision(3))} times faster than real time`
}

/** The measured speed, which is never a round number. */
export const measured = (speed: number) => (speed === 0 ? '' : `measured ${speed < 0.001 ? speed.toExponential(1) : Number(speed.toPrecision(2)).toString()} ×`)

export const PHASE: Record<State['phase'], string> = { ready: 'Ready', running: 'Running', paused: 'Paused', ended: 'Ended' }

export function verdictWords({ verdict, text, reason }: State): string {
  if (verdict === 'passed') return 'Passed'
  if (verdict === 'stopped') return 'Stopped by you'
  return `Failed: ${text ?? reason ?? 'the engine gave no reason'}`
}

export const LIFE = {
  crashed: 'crashed',
  refused: 'cannot run like this',
  'no-answer': 'gave no answer',
  'message-too-long': 'had to be told more than one message can hold',
} as const satisfies Record<LifeEvent['what'], string>

/** A value of an output, as text. */
export const valueText = (value: State['outputs'][string][string]): string => {
  const [x] = Object.values(value) as (string | number | boolean | undefined)[]
  const text = x === true ? 'on' : x === false ? 'off' : String(x)
  return text.length > 200 ? `${text.slice(0, 200)}…` : text
}

const SIGNS: Record<number, string> = { 0: '␀', 9: '␉', 10: '␊', 13: '␍', 27: '␛' }
/** One byte as a sign: letters as they are, a few control signs by their picture, everything else as a dot. */
export const sign = (byte: number) => SIGNS[byte] ?? (byte >= 32 && byte < 127 ? String.fromCharCode(byte) : '·')
