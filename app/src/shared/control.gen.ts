/* Made by scripts/make-types.mjs from proto/control.schema.json. Do not edit. */

/**
 * One line between a client (the app, a script) and the process mechmesh engine, control interface version 0. One JSON object on each line, UTF-8. A client sends calls. The engine side sends one answer for each call, and events. None of the calls can change a recording. Texts may come from strangers: show them as text, never as HTML.
 */
export type ControlLine = Call | Answer | Event
/**
 * Chosen by the client. The answer has the same.
 */
export type Id = number
/**
 * Either a scenario or a duration.
 */
export type StartCall = {
  scenario?: string
  /**
   * The last moment of a run, or its length, in whole nanoseconds: at most 104 days. It is less than the largest moment, so that what is still on its way at the end has a time too.
   */
  duration_ns?: number
  speed: Speed
  /**
   * true: wait before the first instant.
   */
  paused: boolean
  /**
   * A folder for the recording and the report, empty or new. Missing: nothing is stored.
   */
  out?: string
} & StartCall1
/**
 * Simulated seconds in one real second. 1 is real time. max: as fast as possible.
 */
export type Speed = number | 'max'
export type StartCall1 =
  | {
      scenario: string
      [k: string]: unknown
    }
  | {
      duration_ns: number
      [k: string]: unknown
    }
/**
 * Only while paused.
 */
export type StepCall =
  | {
      /**
       * Work through the next instant.
       */
      instant: true
    }
  | {
      /**
       * Work through all instants up to and with this moment.
       */
      to_ns: number
    }
export type Answer =
  | {
      id: Id
      /**
       * HelloAnswer for hello. State for pause, resume, stop, step, speed and state. Watched for watch_link. Nothing for trust, start and unwatch_link.
       */
      ok: HelloAnswer | State | Watched | Nothing
    }
  | {
      /**
       * null: the line could not be read, so its id is not known.
       */
      id: Id | null
      error: Error
    }
/**
 * How many were left out since the last event of this kind. A view must show this number.
 */
export type Skipped = number

export interface Call {
  id: Id
  call:
    | {
        hello: Hello
      }
    | {
        trust: TrustCall
      }
    | {
        start: StartCall
      }
    | {
        pause: Nothing
      }
    | {
        resume: Nothing
      }
    | {
        stop: Nothing
      }
    | {
        step: StepCall
      }
    | {
        speed: SpeedCall
      }
    | {
        state: Nothing
      }
    | {
        watch_link: WatchLinkCall
      }
    | {
        unwatch_link: UnwatchLinkCall
      }
}
export interface Hello {
  /**
   * The version of this interface that the client speaks: 0. Another one gets an error.
   */
  version: number
}
/**
 * The user says yes to what hello listed. Only the user's own client sends this, never the page of the app.
 */
export interface TrustCall {
  /**
   * The text from hello. If what would start has changed since, the answer is an error.
   */
  ask: string
}
export interface Nothing {
  [k: string]: never
}
export interface SpeedCall {
  speed: Speed
}
export interface WatchLinkCall {
  link: string
  /**
   * At most this many records in one real second. The others are counted in skipped.
   */
  limit: number
}
export interface UnwatchLinkCall {
  link: string
}
export interface HelloAnswer {
  /**
   * The version of MechMesh.
   */
  program: string
  /**
   * The version of this interface: 0.
   */
  control: number
  /**
   * The name of the project.
   */
  project: string
  /**
   * In the order of the project file.
   */
  scenarios: {
    name: string
    /**
     * As the project says it. If it is longer than 104 days, start answers with an error.
     */
    duration_ns: number
  }[]
  trust: Trust
}
export interface Trust {
  /**
   * not-needed: a run starts only code that is compiled into the program.
   */
  state: 'not-needed' | 'needed' | 'given'
  /**
   * Given exactly when the state is needed. The call trust sends it back.
   */
  ask?: string
  /**
   * The real path of the project folder.
   */
  folder: string
  /**
   * All code that a run would start. The user must see this list before saying yes.
   */
  starts: TrustStart[]
}
export interface TrustStart {
  /**
   * The real path of the library folder.
   */
  folder: string
  /**
   * The launch line as the library writes it: python3 parts/reader.py
   */
  launch: string
  /**
   * The full path of the program that will really start.
   */
  interpreter: string
}
export interface State {
  /**
   * The files of the project as they were read: name to fingerprint. null: there is no such file. The same map as in files-1.
   */
  project: {
    [k: string]: string | null
  }
  phase: 'ready' | 'running' | 'paused' | 'ended'
  /**
   * The last instant that was worked through. 0 before the start.
   */
  time_ns: number
  /**
   * Missing before the start.
   */
  end_ns?: number
  /**
   * The wanted speed.
   */
  speed: Speed
  /**
   * The measured speed, in the same unit. 0 while nothing moves.
   */
  real_speed: number
  links: Links
  /**
   * Full name of a part to its outputs.
   */
  outputs: {
    [k: string]: Values
  }
  /**
   * Given exactly when the phase is ended.
   */
  verdict?:
    /**
     * stopped: the user stopped the run before its end, and until then nothing had failed.
     */
    'passed' | 'failed' | 'stopped'
  /**
   * Why the run failed, in one fixed word. Only with the verdict failed. cannot-record: the recording cannot be written. internal-fault: a fault in MechMesh. After these two the recording has no last line.
   */
  reason?:
    /**
     * crashed: a part crashed that expect_crash does not name.
     */
    ('crashed' | 'refused' | 'no-answer' | 'link-failed') | 'cannot-record' | 'internal-fault'
  /**
   * The same as a sentence for the user. Only with the verdict failed.
   */
  text?: string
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
export interface Watched {
  /**
   * The last records of the link, the oldest first.
   *
   * @maxItems 200
   *
   * Items: What happened on a link.
   */
  records: (
    | {
        tx: Tx
      }
    | {
        rx: Rx
      }
  )[]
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
export interface Error {
  /**
   * A fixed word for programs: not-trusted
   */
  code: string
  /**
   * A sentence for the user.
   */
  text: string
}
export interface Event {
  event:
    | {
        /**
         * At most 10 in a second, and only the newest.
         */
        state: State
      }
    | {
        traffic: Traffic
      }
    | {
        life: LifeEvent
      }
    | {
        text: TextEvent
      }
}
/**
 * Only for a link that is watched.
 */
export interface Traffic {
  link: string
  /**
   * Items: What happened on a link.
   */
  records: (
    | {
        tx: Tx
      }
    | {
        rx: Rx
      }
  )[]
  skipped: Skipped
}
/**
 * A part is gone.
 */
export interface LifeEvent {
  part: string
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  what: 'crashed' | 'refused' | 'no-answer'
  /**
   * Given exactly when the part crashed.
   */
  kind?: string
  /**
   * The full text, which the recording does not hold. For no-answer: the end of what the part wrote to standard error, or empty.
   */
  text: string
}
/**
 * A part printed something.
 */
export interface TextEvent {
  part: string
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  text: string
  skipped: Skipped
}
