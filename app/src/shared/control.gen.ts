/* Made by scripts/make-types.mjs from proto/control.schema.json. Do not edit. */

/**
 * One line between a client (the app, a script) and the process mechmesh engine, control interface version 0. One JSON object on each line, UTF-8. A client sends calls. The engine side sends one answer for each call, and events. Only the call act can change a recording. Texts may come from strangers: show them as text, never as HTML.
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
       * HelloAnswer for hello. State for pause, resume, stop, step, speed and state. Watched for watch_link. Nothing for trust and unwatch_link, and for start if no body moves; else Started. Acted for act. The form actions-1 for actions, and report-1 for report, which is an error before a run has ended.
       */
      ok: HelloAnswer | State | Watched | Nothing | Started | Acted | Actions | Report
    }
  | {
      /**
       * null: the line could not be read, so its id is not known.
       */
      id: Id | null
      error: Error
    }
/**
 * East, north and up in metres, and the direction (yaw) in degrees. Rounded, for drawing only.
 *
 * @minItems 4
 * @maxItems 4
 */
export type Place = [number, number, number, number]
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
    | {
        act: WrittenEvent
      }
    | {
        actions: Nothing
      }
    | {
        report: Nothing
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
/**
 * One event as it stands in a scenario of the project file, without at: {"cut": "can", "for": "2s"}. Each value is the text that a person would write there. The checker reads it, as it reads the project file. It takes effect as soon as possible; the answer is that moment, or one sentence that says why not, and then nothing has happened.
 */
export interface WrittenEvent {
  [k: string]: string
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
  /**
   * Name of a link to its state.
   */
  links: {
    [k: string]: LinkState
  }
  /**
   * Full name of a part to its state. A part that does not stand here has power and is not gone. Missing: this holds for all.
   */
  parts?: {
    [k: string]: PartState
  }
  /**
   * The ports whose plug is out now, in the order of their names. Missing: none. The up of a link says nothing about a plug.
   *
   * @minItems 1
   *
   * Items: The full name of a port: robot3/gps.uart
   */
  unplugged?: [string, ...string[]]
  /**
   * Name of a body to its place at time_ns. Missing: the project has no bodies, or the run has not started.
   */
  bodies?: {
    [k: string]: Place
  }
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
     * crashed: a part crashed that expect_crash does not name. The two about tests count only if nothing else failed.
     */
    | ('crashed' | 'refused' | 'no-answer' | 'message-too-long' | 'link-failed' | 'test-failed' | 'test-invalid')
    | 'cannot-record'
    | 'internal-fault'
  /**
   * The same as a sentence for the user. Only with the verdict failed.
   */
  text?: string
}
/**
 * The counters of a link as in the recording, and how it is now.
 */
export interface LinkState {
  delivered: number
  in_flight: number
  lost: number
  sent: number
  /**
   * false: the link says that it does not work now, for example because it is cut. Missing: true. A kind of link that can be cut or stuck says it.
   */
  up?: boolean
  /**
   * What this type of link measures: the load of a bus, the level of a wire, the mean delay. Missing: nothing.
   */
  outputs?: Values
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
export interface PartState {
  /**
   * false: it was switched off, and is silent.
   */
  powered: boolean
  gone?: Gone
}
/**
 * The part is gone: it crashed, refused or gave no answer. It stays so until it is started again or loses its power. Missing: it runs, or it has no power, or nothing of it runs at all. The text of its error is in life and in the report.
 */
export interface Gone {
  /**
   * no-answer: nothing came within the limit in real time. message-too-long: what the engine had to tell the part is longer than a message may be. Neither is a crash of the part.
   */
  what: 'crashed' | 'refused' | 'no-answer' | 'message-too-long'
  /**
   * The moment of its life record.
   */
  time_ns: number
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
  item:
    | {
        bytes: Bytes
      }
    | {
        can: Can
      }
    | {
        ethernet: Ethernet
      }
    | {
        /**
         * What a pin drives, or what a wire has. open: nothing drives it.
         */
        level: 'high' | 'low' | 'open'
      }
    | {
        request: Request
      }
    | {
        response: Response
      }
    | {
        /**
         * What a link says to one port by itself. No part has sent it.
         */
        report:
          | {
              /**
               * The device sees that its cable works, or that it does not.
               */
              up: boolean
            }
          | {
              queue_full: {
                /**
                 * So many frames of this port were thrown away now, because its queue was full.
                 */
                count: number
              }
            }
          | {
              /**
               * The level of the wire at this port has become this, and no part sent it: a cable was cut, or the run begins.
               */
              level:
                /**
                 * What a pin drives, or what a wire has. open: nothing drives it.
                 */
                'high' | 'low' | 'open'
            }
          | {
              /**
               * A request of this port has ended without an answer of a device.
               */
              response: {
                id: number
                /**
                 * How a request ended. no_address: no device answered to the address. device_silent: it stopped in the middle. refused_byte: it did not take a byte. bus_stuck: a line of the bus is held. queue_full: too many requests of this port wait already, and this one never went out.
                 */
                status: 'ok' | 'no_address' | 'device_silent' | 'refused_byte' | 'bus_stuck' | 'queue_full'
              }
            }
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
  /**
   * How often this item was on the wire before. Missing: never.
   */
  attempt?: number
  /**
   * Ports that wanted the link at the same moment with an equal right. A name decided. Missing: none.
   *
   * Items: The full name of a port: robot3/gps.uart
   */
  tied_with?: string[]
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
export interface Can {
  /**
   * 11 bits, or 29 bits with extended. A larger one is refused by the bus.
   */
  id: number
  extended: boolean
  remote: boolean
  data: Data
  /**
   * First bit on the wire. In an arrival the times are those at the receiver, in a tx record those at the sender.
   */
  starts_ns: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  ends_ns: number
}
export interface Data {
  /**
   * Bytes, two digits for each.
   */
  data: string
}
export interface Ethernet {
  frame: Data
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  starts_ns: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  ends_ns: number
}
export interface Request {
  id: number
  address: number
  write: Data
  /**
   * How many bytes the sender wants to read. 0: it only writes.
   */
  read: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  starts_ns: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  ends_ns: number
}
export interface Response {
  id: number
  /**
   * How a request ended. no_address: no device answered to the address. device_silent: it stopped in the middle. refused_byte: it did not take a byte. bus_stuck: a line of the bus is held. queue_full: too many requests of this port wait already, and this one never went out.
   */
  status: 'ok' | 'no_address' | 'device_silent' | 'refused_byte' | 'bus_stuck' | 'queue_full'
  data: Data
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  starts_ns: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  ends_ns: number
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
   * Positions of the lost bytes in the piece, from 0. For everything that is not bytes: [0] if it was lost.
   */
  lost: number[]
}
export interface Started {
  /**
   * For drawing: name of a body to the points of its path. A long path has fewer points here than in the project.
   */
  paths: {
    /**
     * @minItems 1
     * @maxItems 1000
     */
    [k: string]: [Place, ...Place[]]
  }
  /**
   * A sentence that must stay visible while the run is shown: the bodies follow written paths, and do not react to the drives.
   */
  about_paths: string
}
export interface Acted {
  /**
   * The moment at which the event takes effect.
   */
  at_ns: number
}
/**
 * What a person can do to each thing while a run goes on. A program that shows buttons has no list of its own: a new kind of fault in a definition appears here by itself. An action is done with the call act. Texts may come from strangers: show them as text, never as HTML.
 */
export interface Actions {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'actions-1'
  /**
   * In the order of the system view. A thing to which nothing can be done is not here.
   */
  things: ThingActions[]
}
export interface ThingActions {
  on: {
    kind: 'part' | 'port' | 'link'
    /**
     * The full name, as in the system view: robot1/gps, robot1/gps.uart.
     */
    path: string
  }
  /**
   * @minItems 1
   */
  actions: [Action, ...Action[]]
}
/**
 * The call act gets the event, with the text for `to` if there is a value, and with `for` if the person wants it.
 */
export interface Action {
  /**
   * Verb and thing, ready to send: {"cut": "can"} or {"set": "can.delay"}.
   */
  event: WrittenEvent1
  /**
   * The sentence for the button: Cut the link.
   */
  label: string
  /**
   * true: `for` and a time may be added, and the action is undone after that time.
   */
  can_last: boolean
  /**
   * Given exactly when the event is a set: what the person must type for `to`.
   */
  value?: Field
}
/**
 * One event as it stands in a scenario of the project file, without at: {"cut": "can", "for": "2s"}. Each value is the text that a person would write there. The checker reads it, as it reads the project file. It takes effect as soon as possible; the answer is that moment, or one sentence that says why not, and then nothing has happened.
 */
export interface WrittenEvent1 {
  [k: string]: string
}
export interface Field {
  /**
   * The kind of quantity or the word of the vocabulary: time, share, frequency, switch, text, choice.
   */
  kind: string
  /**
   * As a person writes it, with its unit: 0ms
   */
  least?: string
  most?: string
  /**
   * Only one of these.
   *
   * @minItems 1
   */
  choices?: [string, ...string[]]
  /**
   * The value at the beginning of the run.
   */
  usual?: string
}
/**
 * What came of one run: everything that a page needs to show it. The page computes nothing. It holds what the recording does not: texts of errors, folders, and facts about the PC. Texts may come from strangers: show them as text, never as HTML.
 */
export interface Report {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'report-1'
  /**
   * The version of MechMesh.
   */
  program: string
  project: {
    name: string
    /**
     * The files of the project as they were read.
     */
    files: FileMap
    /**
     * The seed of the project: a whole number of any length.
     */
    seed: string
  }
  /**
   * Missing: the project ran without one.
   */
  scenario?: string
  /**
   * Missing: the recording has no last line. Such a run never counts as passed.
   */
  verdict?:
    /**
     * stopped: the user stopped the run before its end, and until then nothing had failed.
     */
    'passed' | 'failed' | 'stopped'
  /**
   * Why the run failed, in one fixed word.
   */
  reason?:
    /**
     * crashed: a part crashed that expect_crash does not name. The two about tests count only if nothing else failed.
     */
    | ('crashed' | 'refused' | 'no-answer' | 'message-too-long' | 'link-failed' | 'test-failed' | 'test-invalid')
    | 'cannot-record'
    | 'internal-fault'
  /**
   * The same as a sentence.
   */
  text?: string
  /**
   * The last instant that was worked through. Missing: not one was.
   */
  time_ns?: number
  /**
   * How far it should have gone.
   */
  end_ns: number
  /**
   * How true to life each part and each link is. One without a label is not here.
   */
  realism: {
    parts: {
      [k: string]: Realism
    }
    links: {
      [k: string]: Realism
    }
  }
  /**
   * Full names of the computers that did not run the user's programs, but a written list.
   */
  stand_ins: string[]
  /**
   * Given exactly when a body follows a written path: the sentence that says that bodies do not react to the drives.
   */
  about_paths?: string
  /**
   * In the order in which they were judged.
   */
  tests: Test[]
  /**
   * Every event that began, in order.
   */
  events: Asked[]
  /**
   * The events that a person asked for, each as one line for `events` of a scenario: with them in the project file, the run comes out the same.
   */
  by_hand: string[]
  /**
   * The events of the file whose moment lies after the end. They did nothing. Missing: there is none.
   */
  too_late?: AskedInFile[]
  /**
   * Given exactly when MechMesh made this scenario itself, to break every link.
   */
  generated?: {
    /**
     * By moment.
     *
     * Items: One link in one state for some time.
     */
    stretches: {
      link: string
      kind: 'slow' | 'normal' | 'cut' | 'repaired'
      /**
       * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
       */
      from_ns: number
      /**
       * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
       */
      to_ns: number
    }[]
  }
  /**
   * The links that the generated scenario cannot break. Missing: there is none.
   */
  not_broken?: {
    link: string
    /**
     * One sentence.
     */
    why: string
  }[]
  /**
   * How each link was at the end.
   */
  links: {
    [k: string]: LinkState1
  }
  /**
   * The parts that are gone, with the full texts.
   */
  lives: LifeEvent[]
  /**
   * What the user should know: what was not simulated, what was sent to a port without a link, what was left over at the end.
   */
  notes: string[]
  /**
   * What the checker said about the project.
   */
  findings: string[]
  /**
   * How the run was done. It changes no recording.
   */
  hosting: {
    processes: 'one' | 'each'
    /**
     * by-name, reversed, or shuffled: and a number
     */
    order: string
    /**
     * The speed that was asked for. Missing: as the project says.
     */
    speed?: number | 'max'
  }
  pc: {
    system: string
    processor: string
    processors?: number
    python?: {
      program: string
      version: string
    }
  }
  /**
   * How long it took on this PC.
   */
  real_time_ms: number
}
/**
 * The name of each project file, without a folder: project.yaml, project.layout.yaml.
 */
export interface FileMap {
  /**
   * sha256 over the bytes of the file. null: there is no such file.
   */
  [k: string]: string | null
}
export interface Realism {
  /**
   * In one word of the vocabulary, or each side of its behaviour with its word.
   */
  modelled:
    | string
    | {
        [k: string]: string
      }
  /**
   * Against what it was compared.
   */
  checked?: string
  /**
   * What a real one does and this one does not.
   */
  not_modelled: string[]
}
export interface Test {
  name: string
  result: 'passed' | 'failed' | 'invalid'
  /**
   * One sentence: what was wanted and what was seen.
   */
  text: string
  looks: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  first_ns?: number
  /**
   * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
   */
  value?:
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
  /**
   * The tests that had to pass for this one to count.
   */
  needs: string[]
}
/**
 * Step 1: an event begins, from the project file, a script or a hand alike.
 */
export interface Asked {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  /**
   * Who asked. generated: the scenario that MechMesh makes by itself for each link.
   */
  by: 'scenario' | 'script' | 'hand' | 'generated'
  /**
   * Counted as they come up, from 0. Its event lines have the same.
   */
  number: number
  /**
   * An event in the words of the project file, with full names.
   */
  verb:
    | {
        set: {
          /**
           * What a set works on.
           */
          on:
            | {
                link: {
                  link: string
                  key: string
                  /**
                   * Only what this sender sends. side: a name that the link knows, for a link without an own port for each sender.
                   */
                  from?:
                    | {
                        /**
                         * The full name of a port: robot3/gps.uart
                         */
                        port: string
                      }
                    | {
                        side: string
                      }
                }
              }
            | {
                setting: PartKey
              }
            | {
                fault: PartKey
              }
            | {
                port: {
                  /**
                   * The full name of a port: robot3/gps.uart
                   */
                  port: string
                  key: string
                }
              }
          /**
           * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
           */
          to:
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
      }
    | {
        cut: OfLink
      }
    | {
        restore: OfLink
      }
    | {
        power_off: OfPart
      }
    | {
        power_on: OfPart
      }
    | {
        restart: OfPart
      }
    | {
        unplug: OfPort
      }
    | {
        plug_in: OfPort
      }
    | {
        note: NoteText
      }
  written: Words
  /**
   * It is undone after this time. Missing: it stays.
   */
  for_ns?: number
  /**
   * The value moves there in 100 steps in this time. Missing: at once.
   */
  over_ns?: number
}
export interface PartKey {
  /**
   * The full name of a part: robot3/gps
   */
  part: string
  key: string
}
export interface OfLink {
  link: string
}
export interface OfPart {
  /**
   * The full name of a part: robot3/gps
   */
  part: string
}
export interface OfPort {
  /**
   * The full name of a port: robot3/gps.uart
   */
  port: string
}
export interface NoteText {
  text: string
}
/**
 * The event as a person writes it in the project file, without at: {"set": "can.disturbed", "to": "5%", "for": "10s"}. With at in front it is a line for `events` of a scenario that does the same.
 */
export interface Words {
  at?: never
  [k: string]: string | undefined
}
/**
 * An event of the project file, known before the run.
 */
export interface AskedInFile {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  at_ns?: number
  /**
   * Who asked. generated: the scenario that MechMesh makes by itself for each link.
   */
  by: 'scenario' | 'script' | 'hand' | 'generated'
  /**
   * An event in the words of the project file, with full names.
   */
  verb:
    | {
        set: {
          /**
           * What a set works on.
           */
          on:
            | {
                link: {
                  link: string
                  key: string
                  /**
                   * Only what this sender sends. side: a name that the link knows, for a link without an own port for each sender.
                   */
                  from?:
                    | {
                        /**
                         * The full name of a port: robot3/gps.uart
                         */
                        port: string
                      }
                    | {
                        side: string
                      }
                }
              }
            | {
                setting: PartKey
              }
            | {
                fault: PartKey
              }
            | {
                port: {
                  /**
                   * The full name of a port: robot3/gps.uart
                   */
                  port: string
                  key: string
                }
              }
          /**
           * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
           */
          to:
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
      }
    | {
        cut: OfLink
      }
    | {
        restore: OfLink
      }
    | {
        power_off: OfPart
      }
    | {
        power_on: OfPart
      }
    | {
        restart: OfPart
      }
    | {
        unplug: OfPort
      }
    | {
        plug_in: OfPort
      }
    | {
        note: NoteText
      }
  written: Words
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  for_ns?: number
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  over_ns?: number
}
/**
 * The counters of a link as in the recording, and how it is now.
 */
export interface LinkState1 {
  delivered: number
  in_flight: number
  lost: number
  sent: number
  /**
   * false: the link says that it does not work now, for example because it is cut. Missing: true. A kind of link that can be cut or stuck says it.
   */
  up?: boolean
  /**
   * What this type of link measures: the load of a bus, the level of a wire, the mean delay. Missing: nothing.
   */
  outputs?: Values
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
  /**
   * no-answer: nothing came within the limit in real time. message-too-long: what the engine had to tell the part is longer than a message may be. Neither is a crash of the part.
   */
  what: 'crashed' | 'refused' | 'no-answer' | 'message-too-long'
  /**
   * Given exactly when the part crashed.
   */
  kind?: string
  /**
   * The full text, which the recording does not hold. For no-answer: the end of what the part wrote to standard error, or empty.
   */
  text: string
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
        life: LifeEvent1
      }
    | {
        text: TextEvent
      }
    | {
        happened: Happened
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
export interface LifeEvent1 {
  part: string
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  /**
   * no-answer: nothing came within the limit in real time. message-too-long: what the engine had to tell the part is longer than a message may be. Neither is a crash of the part.
   */
  what: 'crashed' | 'refused' | 'no-answer' | 'message-too-long'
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
/**
 * Something was changed in the run, by the scenario, a script or a hand.
 */
export interface Happened {
  events: HappenedEvent[]
  skipped: Skipped
}
/**
 * Step 1: something was changed, after the asked line that it belongs to.
 */
export interface HappenedEvent {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  /**
   * Who asked. generated: the scenario that MechMesh makes by itself for each link.
   */
  by: 'scenario' | 'script' | 'hand' | 'generated'
  number: number
  /**
   * do: at its moment. step: one of the 100 steps of over. undo: at the end of for.
   */
  phase:
    | 'do'
    | 'undo'
    | {
        step: number
      }
  /**
   * What the engine changed.
   */
  does:
    | {
        link: {
          link: string
          change:
            | 'cut'
            | 'restore'
            | {
                set: {
                  key: string
                  /**
                   * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
                   */
                  value:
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
                  /**
                   * Only what this sender sends. side: a name that the link knows, for a link without an own port for each sender.
                   */
                  from?:
                    | {
                        /**
                         * The full name of a port: robot3/gps.uart
                         */
                        port: string
                      }
                    | {
                        side: string
                      }
                }
              }
            | {
                plug: {
                  /**
                   * The full name of a port: robot3/gps.uart
                   */
                  port: string
                  inside: boolean
                }
              }
            | {
                power: {
                  /**
                   * The full name of a port: robot3/gps.uart
                   */
                  port: string
                  on: boolean
                }
              }
            | {
                port_value: {
                  /**
                   * The full name of a port: robot3/gps.uart
                   */
                  port: string
                  key: string
                  /**
                   * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
                   */
                  value:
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
              }
        }
      }
    | {
        part: {
          /**
           * The full name of a part: robot3/gps
           */
          part: string
          change:
            | {
                setting: KeyValue
              }
            | {
                fault: KeyValue
              }
        }
      }
    | {
        port: {
          /**
           * The full name of a port: robot3/gps.uart
           */
          port: string
          change:
            | {
                /**
                 * The plug was pulled out or put in. A real device does not notice this by itself: what it can notice comes as a report of the link.
                 */
                plug: {
                  inside: boolean
                }
              }
            | {
                /**
                 * A value of the port.
                 */
                value: KeyValue
              }
        }
      }
    | {
        power: {
          /**
           * The full name of a part: robot3/gps
           */
          part: string
          on: boolean
        }
      }
    | {
        restart: OfPart
      }
    | {
        note: NoteText
      }
}
export interface KeyValue {
  key: string
  /**
   * The value of a setting or an output. A time is a whole number of ns, a share a fraction from 0 to 1, all other quantities are in the base unit of format/vocabulary/units.yaml.
   */
  value:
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
