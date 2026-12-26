/* Made by scripts/make-types.mjs from proto/recording.schema.json. Do not edit. */

/**
 * One line of a recording, form 0. The file is recording.jsonl: one record on each line, run first, end last. Without an end the run did not finish. Inside one instant the order is: step, then name of the link or part, then the order inside it; no_link comes before every tx. A recording holds simulated time only, and nothing about the PC.
 */
export type RecordLine =
  | {
      run: Run
    }
  | LinkRecord
  | {
      tie: Tie
    }
  | {
      part: Part
    }
  | {
      life: Life
    }
  | {
      no_link: NoLink
    }
  | {
      end: End
    }
/**
 * What happened on a link.
 */
export type LinkRecord =
  | {
      tx: Tx
    }
  | {
      rx: Rx
    }
export type LifeKind = 'crashed' | 'refused' | 'no-answer'
/**
 * stopped: the user stopped the run before its end, and until then nothing had failed.
 */
export type Verdict = 'passed' | 'failed' | 'stopped'
/**
 * crashed: a part crashed that expect_crash does not name.
 */
export type EndReason = 'crashed' | 'refused' | 'no-answer' | 'link-failed'

export interface Run {
  /**
   * The number of this form: 0.
   */
  recording: number
  /**
   * The version of MechMesh.
   */
  program: string
  /**
   * The number of the contract between engine and part.
   */
  contract: number
  system: System
}
/**
 * The project as it ran.
 */
export interface System {
  /**
   * The last moment, in ns. It is worked through completely.
   */
  end: number
  /**
   * Full names of the parts that may crash without making the run fail. Sorted.
   */
  expect_crash: string[]
  /**
   * A choice of this version, not a fact about devices.
   */
  largest_start_offset_ns: number
  /**
   * Sorted by name.
   */
  links: SystemLink[]
  /**
   * Sorted by name.
   */
  parts: SystemPart[]
  project: string
  scenario?: string
  /**
   * The seed of the project: a whole number of any length.
   */
  seed: string
}
export interface SystemLink {
  behaviour: string
  conditions: Values
  /**
   * Items: The full name of a port: robot3/gps.uart
   */
  ends: string[]
  /**
   * Its type: core/serial-cable
   */
  kind: string
  name: string
  settings: Values
  /**
   * The delay of the link type, before the condition delay.
   */
  smallest_delay_ns: number
}
/**
 * Name to value.
 */
export interface Values {
  /**
   * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
   */
  [k: string]:
    | {
        whole: number
      }
    | {
        /**
         * The exact number of the project file.
         */
        decimal: string
      }
    | {
        /**
         * A finite 64-bit floating number that a part computed. The recording holds the shortest text that reads back to the same number, in the form of Rust's {:?}: 1e-7, 1e22, 1.0, -0.0.
         */
        number: string
      }
    | {
        text: string
      }
    | {
        switch: boolean
      }
}
export interface SystemPart {
  /**
   * Missing: the part has only ports, and is silent.
   */
  behaviour?: Behaviour
  /**
   * Its type: core/line-sensor
   */
  kind: string
  messages: Messages
  /**
   * The full name.
   */
  name: string
  ports: Ports
  settings: Values
  /**
   * Its rhythm starts this many ns after 0.
   */
  start_offset: number
}
export interface Behaviour {
  /**
   * built_in: compiled into the program. files: the fingerprint of all files in the folder of the behaviour.
   */
  code:
    | 'built_in'
    | {
        files: {
          sha256: string
        }
      }
  library: string
  name: string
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
    /**
     * An exact decimal with at most 28 digits. The engine writes it without an exponent and without zeros at the end.
     */
    [k: string]: string
  }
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
  /**
   * What only this kind of port has.
   */
  line?: {
    serial: SerialLine
  }
}
export interface SerialLine {
  /**
   * The speed of a serial line in bits a second. The upper limit is a choice of MechMesh, not a fact about devices.
   */
  baud: number
  data_bits: number
  parity: 'none' | 'even' | 'odd'
  /**
   * 2, 3 or 4: one, one and a half, or two stop bits.
   */
  half_stop_bits: number
  /**
   * This port's own limit. On a cable the smaller one of the two ends counts.
   */
  longest_piece_ns: number
}
/**
 * Step 4: an item is closed and on its way.
 */
export interface Tx {
  /**
   * The end of the item on the wire.
   */
  time_ns: number
  link: string
  /**
   * The number of the item on this link, from 0.
   */
  n: number
  /**
   * The full name of a port: robot3/gps.uart
   */
  from: string
  /**
   * With the times at the sender.
   */
  item: {
    bytes: Bytes
  }
  legs: {
    /**
     * The full name of a port: robot3/gps.uart
     */
    to: string
    /**
     * What the link expects now. What really happened stands in rx.
     */
    planned_ns: number
  }[]
}
/**
 * A piece of a stream of bytes, cut by the link.
 */
export interface Bytes {
  /**
   * Bytes, two digits for each.
   */
  data: string
  timing?: Timing
  /**
   * The latest moment at which the next piece can arrive. Given exactly when more bytes wait behind this piece without a pause.
   */
  next_by_ns?: number
}
/**
 * Byte i of the piece starts at run_ns + floor((first + i) * half_bits * 10^9 / (2 * baud)). In an arrival the times are those at the receiver, in a tx record those at the sender.
 */
export interface Timing {
  /**
   * When the first byte of the unbroken run starts.
   */
  run_ns: number
  /**
   * The number of the first byte of this piece in its run, from 0.
   */
  first: number
  /**
   * The length of one byte on the wire, in half bits.
   */
  half_bits: number
  /**
   * The speed of a serial line in bits a second. The upper limit is a choice of MechMesh, not a fact about devices.
   */
  baud: number
}
/**
 * Step 2: an item arrived, or would have arrived.
 */
export interface Rx {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  link: string
  /**
   * That of its tx. The bytes are not written again.
   */
  n: number
  /**
   * The full name of a port: robot3/gps.uart
   */
  to: string
  /**
   * Positions of the lost bytes in the piece, from 0.
   */
  lost: number[]
}
/**
 * Step 2: arrivals at one part were simultaneous, and a name decided their order.
 */
export interface Tie {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  part: string
  /**
   * In the order in which the part got them.
   */
  order: {
    /**
     * The full name of a port: robot3/gps.uart
     */
    to: string
    /**
     * The full name of a port: robot3/gps.uart
     */
    from: string
  }[]
}
/**
 * Step 3: what a part put out, printed or noted. What is empty is left out.
 */
export interface Part {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  name: string
  outputs?: Values
  text?: string[]
  notes?: string[]
}
/**
 * Step 3: a part is gone. The text of the error is in the report, because it can hold folders of the user.
 */
export interface Life {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  name: string
  what: LifeKind
  /**
   * Given exactly when the part crashed.
   */
  kind?: string
}
/**
 * Step 4: a part sent something on a port that is not connected. It is lost at once. This is no error.
 */
export interface NoLink {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  /**
   * The full name of a port: robot3/gps.uart
   */
  from: string
  /**
   * One thing that a part sends. Today only bytes. It holds no time: the link gives the times.
   */
  item: {
    bytes: Data
  }
}
export interface Data {
  /**
   * Bytes, two digits for each.
   */
  data: string
}
export interface End {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  verdict: Verdict
  /**
   * Given exactly when the verdict is failed.
   */
  reason?: EndReason
  links: Links
  /**
   * How much was lost at ports that are not connected: full name of the port to bytes. Left out if there are none.
   */
  no_link?: {
    [k: string]: number
  }
}
/**
 * Name of a link to its counters.
 */
export interface Links {
  [k: string]: Counters
}
/**
 * sent = delivered + in_flight + lost. Bytes on a serial cable.
 */
export interface Counters {
  delivered: number
  in_flight: number
  lost: number
  sent: number
}
