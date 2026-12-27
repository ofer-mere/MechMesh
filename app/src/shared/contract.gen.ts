/* Made by scripts/make-types.mjs from proto/contract.schema.json. Do not edit. */

/**
 * The messages between the engine and a part in another process, contract 0. On a pipe each message is 4 bytes of length (lowest first) and that many bytes of JSON, at most 16 MiB. One message of the engine gets exactly one answer. What this schema cannot say: a name may not be given twice in one object, and a whole number is written with digits only (5, not 5.0 or 5e0). Texts come from parts and may come from strangers: show them as text, never as HTML.
 */
export type ContractMessage = ToPart | FromPart
/**
 * Engine to part.
 */
export type ToPart =
  | {
      start: Start
    }
  | {
      advance: Advance
    }
  | {
      stop: Stop
    }
/**
 * The number of a part in this run.
 */
export type PartId = number
/**
 * The seed of the project: a whole number of any length.
 */
export type SeedText = string
/**
 * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
 */
export type Value =
  | {
      whole: number
    }
  | {
      /**
       * The exact number of the project file.
       */
      decimal: DecimalText
    }
  | {
      /**
       * A finite 64-bit floating number that a part computed. The recording holds the shortest text that reads back to the same number, in the form of Rust's {:?}: 1e-7, 1e22, 1.0, -0.0.
       */
      number: NumberText
    }
  | {
      text: string
    }
  | {
      switch: boolean
    }
/**
 * An exact decimal with at most 28 digits. The engine writes it without an exponent and without zeros at the end.
 */
export type DecimalText = NumberText
/**
 * A number that is not whole, as text, so that no JSON library rounds it.
 */
export type NumberText = string
/**
 * What only this kind of port has.
 */
export type Line = {
  serial: SerialLine
}
/**
 * The speed of a serial line in bits a second. The upper limit is a choice of MechMesh, not a fact about devices.
 */
export type Baud = number
/**
 * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
 */
export type Ns = number
/**
 * One thing as a link carries it. Today only bytes.
 */
export type Item = {
  bytes: Bytes
}
/**
 * Bytes, two digits for each.
 */
export type Hex = string
export type Count = number
/**
 * Part to engine.
 */
export type FromPart =
  | {
      done: Done
    }
  | {
      refuse: Refuse
    }
  | {
      stopped: Stopped
    }
/**
 * One thing that a part sends. Today only bytes. It holds no time: the link gives the times.
 */
export type Offer = {
  bytes: Data
}
/**
 * When the part wants its next turn. An arrival always gives it one.
 */
export type Next =
  | 'only_on_arrival'
  | {
      /**
       * Later than now.
       */
      wake_ns: Ns
    }
/**
 * panic: a built-in part stopped itself. ended: the process of the part ended. broke-contract: it sent something that is not allowed. Another word: the type of a Python exception, ValueError. It is the class's own short name (type(e).__name__ in Python), not the qualified one. Each character that is not a letter (A-Z, a-z), a digit or _ becomes _; then the name is cut at 64 characters.
 */
export type CrashKind = string

/**
 * The run begins. It is time 0, and what the part sends in its answer has the time 0.
 */
export interface Start {
  /**
   * The number of this contract: 0. A part that knows another number refuses.
   */
  contract: number
  part: PartId
  /**
   * The full name: robot3/gps
   */
  name: string
  /**
   * The name of the behaviour in its library.
   */
  behaviour: string
  seed: SeedText
  settings: Values
  ports: Ports
  messages: Messages
  /**
   * The part's rhythm starts this long after 0.
   */
  start_offset_ns: Ns
  /**
   * As in advance.
   */
  until_ns: Ns
  echo: Echo
}
/**
 * Name to value.
 */
export interface Values {
  [k: string]: Value
}
/**
 * Name of a port to its facts.
 */
export interface Ports {
  [k: string]: Port
}
/**
 * The facts of one port.
 */
export interface Port {
  /**
   * The kind of port in the project file: uart.
   */
  class: string
  protocol?: string
  connected: boolean
  line?: Line
}
export interface SerialLine {
  baud: Baud
  data_bits: number
  parity: 'none' | 'even' | 'odd'
  /**
   * 2, 3 or 4: one, one and a half, or two stop bits.
   */
  half_stop_bits: number
  /**
   * This port's own limit. On a cable the smaller one of the two ends counts.
   */
  longest_piece_ns: Ns
}
export interface Messages {
  [k: string]: Message
}
/**
 * What the part says over a port.
 */
export interface Message {
  port: string
  protocol: string
  /**
   * Name of a message to its rate, in messages a second.
   */
  sends: {
    [k: string]: DecimalText
  }
}
/**
 * Name of a port to ns. After a send at s on that port, no later entry may have an at_ns of s + echo or more.
 */
export interface Echo {
  [k: string]: Ns
}
/**
 * It is now this time.
 */
export interface Advance {
  part: PartId
  time_ns: Ns
  /**
   * What reached a port now, in the order in which it counts.
   */
  arrivals: Arrival[]
  /**
   * The first moment that the part may not reach: every at_ns of the answer lies before it.
   */
  until_ns: Ns
  echo: Echo
}
export interface Arrival {
  port: string
  item: Item
}
/**
 * A piece of a stream of bytes, cut by the link.
 */
export interface Bytes {
  data: Hex
  timing?: Timing
  /**
   * The latest moment at which the next piece can arrive. Given exactly when more bytes wait behind this piece without a pause.
   */
  next_by_ns?: Ns
}
/**
 * Byte i of the piece starts at run_ns + floor((first + i) * half_bits * 10^9 / (2 * baud)). In an arrival the times are those at the receiver, in a tx record those at the sender.
 */
export interface Timing {
  /**
   * When the first byte of the unbroken run starts.
   */
  run_ns: Ns
  /**
   * The number of the first byte of this piece in its run, from 0.
   */
  first: Count
  /**
   * The length of one byte on the wire, in half bits.
   */
  half_bits: number
  baud: Baud
}
/**
 * The run is over.
 */
export interface Stop {
  part: PartId
  reason: 'finished' | 'stopped' | 'failed'
}
/**
 * The answer to start and advance. In contract 0 every at_ns is the time of this turn.
 */
export interface Done {
  part: PartId
  /**
   * In sending order.
   */
  sent: Sending[]
  next: Next
  /**
   * Only those that changed.
   */
  outputs: Output[]
  /**
   * What the part printed.
   */
  text: TimedText[]
  /**
   * Lines for the recording.
   */
  notes: TimedText[]
  error?: PartError
}
/**
 * One item that a part sends, on a port that it has. If that port is not connected, the item is lost, and this is no error.
 */
export interface Sending {
  port: string
  at_ns: Ns
  item: Offer
}
export interface Data {
  data: Hex
}
export interface Output {
  at_ns: Ns
  name: string
  value: Value
}
export interface TimedText {
  at_ns: Ns
  text: string
}
/**
 * The part has crashed and is not called again. An answer with an error carries nothing else.
 */
export interface PartError {
  at_ns: Ns
  kind: CrashKind
  /**
   * The full text, and what the part printed in this turn. It goes to the report and not into the recording.
   */
  text: string
}
/**
 * Only as the answer to start: this part cannot run like this.
 */
export interface Refuse {
  part: PartId
  /**
   * A sentence for the user.
   */
  reason: string
}
/**
 * The answer to stop.
 */
export interface Stopped {
  part: PartId
}
