/* Made by scripts/make-types.mjs from proto/recording.schema.json. Do not edit. */

/**
 * One line of a recording, form 1. The file is recording.jsonl: one record on each line, run first, end last. Without an end the run did not finish. Inside one instant the order is: step, then kind (step 1: asked, event, drop; step 2: rx, report, tie, drop; step 3: part, life; step 4: no_link, life, tx, drop), then name of the link or part, then the order inside it. All test lines stand just before the end. A recording holds simulated time only, and nothing about the PC.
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
      asked: Asked
    }
  | {
      event: HappenedEvent
    }
  | {
      report: LinkReport
    }
  | {
      drop: Drop
    }
  | {
      test: Test
    }
  | {
      end: End
    }
export type Whole = number
/**
 * Who asked. generated: the scenario that MechMesh makes by itself for each link.
 */
export type By = 'scenario' | 'script' | 'hand' | 'generated'
/**
 * An event in the words of the project file, with full names.
 */
export type Verb =
  | {
      set: {
        on: Target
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
/**
 * What a set works on.
 */
export type Target =
  | {
      link: {
        link: string
        key: string
        from?: Sender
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
 * Only what this sender sends. side: a name that the link knows, for a link without an own port for each sender.
 */
export type Sender =
  | {
      /**
       * The full name of a port: robot3/gps.uart
       */
      port: string
    }
  | {
      side: string
    }
/**
 * The full name of a part: robot3/gps
 */
export type PartName = string
/**
 * The same value as the definition writes it, with its unit: 5%
 */
export type Written = string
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
/**
 * no-answer: nothing came within the limit in real time. message-too-long: what the engine had to tell the part is longer than a message may be. Neither is a crash of the part.
 */
export type LifeKind = 'crashed' | 'refused' | 'no-answer' | 'message-too-long'
/**
 * do: at its moment. step: one of the 100 steps of over. undo: at the end of for.
 */
export type Phase =
  | 'do'
  | 'undo'
  | {
      step: number
    }
/**
 * What the engine changed.
 */
export type Does =
  | {
      link: {
        link: string
        change: LinkChange
      }
    }
  | {
      part: {
        part: PartName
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
        part: PartName
        on: boolean
      }
    }
  | {
      restart: OfPart
    }
  | {
      note: NoteText
    }
export type LinkChange =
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
        from?: Sender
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
/**
 * stopped: the user stopped the run before its end, and until then nothing had failed.
 */
export type Verdict = 'passed' | 'failed' | 'stopped'
/**
 * crashed: a part crashed that expect_crash does not name. The two about tests count only if nothing else failed.
 */
export type EndReason =
  'crashed' | 'refused' | 'no-answer' | 'message-too-long' | 'link-failed' | 'test-failed' | 'test-invalid'

export interface Run {
  /**
   * The number of this form: 1.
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
   * Sorted by name. Missing: none.
   */
  bodies?: SystemBody[]
  /**
   * The events of the scenario that are known before the run. Missing: none.
   */
  events?: AskedInFile[]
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
   * What a script asks for takes effect this long after the instant of which it was told (time.script_reaction of the project). Missing: 1000000, which is 1 ms.
   */
  script_reaction_ns?: number
  /**
   * The seed of the project: a whole number of any length.
   */
  seed: string
}
export interface SystemBody {
  name: string
  /**
   * The body that carries it. Its place counts from there.
   */
  attached_to?: string
  place: Pose
  moves:
    | 'fixed'
    | {
        /**
         * It follows a written path, straight from point to point.
         */
        path: {
          /**
           * The part that brings the path.
           */
          by: string
          points: {
            /**
             * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
             */
            at_ns: number
            pose: Pose
          }[]
        }
      }
}
/**
 * A place and a direction, in whole nanometres and whole billionths of a degree.
 */
export interface Pose {
  east_nm: Whole
  north_nm: Whole
  up_nm: Whole
  yaw_ndeg: Whole
  pitch_ndeg: Whole
  roll_ndeg: Whole
}
/**
 * An event of the project file, known before the run.
 */
export interface AskedInFile {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  at_ns?: number
  by: By
  verb: Verb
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
export interface PartKey {
  part: PartName
  key: string
}
export interface OfLink {
  link: string
}
export interface OfPart {
  part: PartName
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
export interface SystemLink {
  behaviour: string
  break_test?: BreakTest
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
  /**
   * Its ports send again by themselves what was lost by a cut. Missing: false.
   */
  sends_again?: boolean
  settings: Values
  /**
   * The delay of the link type, before the condition delay.
   */
  smallest_delay_ns: number
}
/**
 * How the generated scenario breaks a link of this type and sees that it works.
 */
export interface BreakTest {
  /**
   * Missing: this type cannot be slowed.
   */
  slow?:
    | {
        set: KeyTo
      }
    | {
        each_port: {
          key: string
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
          written: Written
          /**
           * Every port of this link that can have the value, sorted.
           *
           * Items: The full name of a port: robot3/gps.uart
           */
          ports: string[]
        }
      }
  /**
   * The value of the link that shows life: delivered
   */
  shows: string
  rises: 'while_working' | 'at_cut_and_repair'
}
export interface KeyTo {
  key: string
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
  written: Written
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
  /**
   * Settings that a link hears too, with the ports whose links hear them. Missing: none.
   */
  link_settings?: {
    /**
     * Items: The full name of a port: robot3/gps.uart
     */
    [k: string]: string[]
  }
  /**
   * What the user loaded into the part.
   */
  payload?:
    | {
        /**
         * What a stand-in computer does in place of the user's programs.
         */
        stand_in: {
          entries: {
            [k: string]: StandInEntry
          }
        }
      }
    | {
        registers: Registers
      }
  /**
   * Missing: true.
   */
  powered?: boolean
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
export interface StandInEntry {
  port: string
  /**
   * Missing: this entry sends nothing by itself.
   */
  when?:
    | {
        every: {
          /**
           * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
           */
          period_ns: number
          /**
           * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
           */
          from_ns: number
          /**
           * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
           */
          until_ns?: number
        }
      }
    | {
        /**
         * Items: Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
         */
        at_ns: number[]
      }
  does:
    | {
        bytes: Data
      }
    | {
        can: OfferedCan
      }
    | {
        ethernet: OfferedEthernet
      }
    | {
        request: {
          address: number
          write: Data
          /**
           * How many bytes the sender wants to read. 0: it only writes.
           */
          read: number
        }
      }
    | {
        /**
         * What a pin drives, or what a wire has. open: nothing drives it.
         */
        level: 'high' | 'low' | 'open'
      }
}
export interface Data {
  /**
   * Bytes, two digits for each.
   */
  data: string
}
export interface OfferedCan {
  /**
   * 11 bits, or 29 bits with extended. A larger one is refused by the bus.
   */
  id: number
  extended: boolean
  /**
   * A remote frame carries no data.
   */
  remote: boolean
  /**
   * 0 to 8 bytes.
   */
  data: Data
  /**
   * true: take the place of a frame of this port with the same id that still waits.
   */
  replace: boolean
}
export interface OfferedEthernet {
  /**
   * From the destination address to the end of the content, without the checksum: 14 to 1514 bytes.
   */
  frame: Data
}
/**
 * The registers of a device, from the definition of its type.
 */
export interface Registers {
  /**
   * The ports over which they can be reached.
   */
  over: string[]
  byte_order: 'low-byte-first' | 'high-byte-first'
  /**
   * next: the address goes on by itself. one: it stays.
   */
  reads: 'next' | 'one'
  /**
   * next: the address goes on by itself. one: it stays.
   */
  writes: 'next' | 'one'
  bytes_per_address: number
  /**
   * What a read of an address without a register gives.
   */
  unmapped: 'zero' | 'refuse'
  map: {
    [k: string]: Register
  }
}
export interface Register {
  address: number
  /**
   * In bytes.
   */
  size: number
  signed: boolean
  access: 'read' | 'write' | 'read-write'
  /**
   * The value after power on.
   */
  reset?: number
  /**
   * An exact decimal with at most 28 digits. The engine writes it without an exponent and without zeros at the end.
   */
  scale?: string
  /**
   * Where its value comes from. code: the behaviour of the device writes it.
   */
  from?:
    | 'code'
    | {
        setting: string
      }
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
   * The kind of port in the project file: uart, can.
   */
  class: string
  protocol?: string
  connected: boolean
  /**
   * What only this kind of port has.
   */
  line?:
    | {
        serial: SerialLine
      }
    | {
        can: CanLine
      }
    | {
        ethernet: EthernetLine
      }
    | {
        i2c: I2CLine
      }
    | {
        signal: SignalLine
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
export interface CanLine {
  /**
   * Bits in one second.
   */
  bitrate: number
  /**
   * So many frames can wait at this port.
   */
  longest_queue: number
}
export interface EthernetLine {
  /**
   * Bits in one second.
   */
  rate: number
  /**
   * So many bytes of frames can wait at this port, the one on the wire included. Missing: no limit.
   */
  queue_bytes?: number
  /**
   * The hardware address: 02:00:00:00:00:01
   */
  mac: string
  /**
   * The IP address, if the project gives one.
   */
  address?: string
  prefix?: number
  gateway?: string
}
export interface I2CLine {
  /**
   * controller: it asks. target: it answers.
   */
  role: 'controller' | 'target'
  /**
   * Of a target.
   */
  address?: number
  /**
   * Of a controller: the speed of the bus.
   */
  clock?: number
  answer_delay_ns: number
}
export interface SignalLine {
  role: 'output' | 'input'
  /**
   * What this port makes of a wire that nothing drives. Missing: nothing.
   */
  pull?: 'up' | 'down'
  /**
   * This level at this input stops the device.
   */
  stops_at?: 'high' | 'low'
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
 * Step 4: a part sent something on a port that no link joins. It is lost at once. This is no error. What is sent on a port whose plug is out is recorded by its link: as a drop, or for bytes as a tx and an rx in which all are lost.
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
   * One thing that a part sends. It holds no time: the link gives the times. The link says what it carries, and also whether an id, a length or an address fits: a part that sends what its link does not carry is stopped with broke-contract.
   */
  item:
    | {
        bytes: Data
      }
    | {
        can: OfferedCan
      }
    | {
        ethernet: OfferedEthernet
      }
    | {
        /**
         * What a pin drives, or what a wire has. open: nothing drives it.
         */
        level: 'high' | 'low' | 'open'
      }
    | {
        request: OfferedRequest
      }
    | {
        response: OfferedResponse
      }
}
export interface OfferedRequest {
  /**
   * Chosen by the part that asks. The response, or the report about it, has the same.
   */
  id: number
  address: number
  write: Data
  /**
   * How many bytes the sender wants to read. 0: it only writes.
   */
  read: number
}
/**
 * The answer to a request that has arrived. A device gives it in the same turn.
 */
export interface OfferedResponse {
  id: number
  /**
   * How a request ended. no_address: no device answered to the address. device_silent: it stopped in the middle. refused_byte: it did not take a byte. bus_stuck: a line of the bus is held. queue_full: too many requests of this port wait already, and this one never went out.
   */
  status: 'ok' | 'no_address' | 'device_silent' | 'refused_byte' | 'bus_stuck' | 'queue_full'
  data: Data
  /**
   * How long the device holds the bus before it answers.
   */
  hold_ns: number
}
/**
 * Step 1: an event begins, from the project file, a script or a hand alike.
 */
export interface Asked {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  by: By
  /**
   * Counted as they come up, from 0. Its event lines have the same.
   */
  number: number
  verb: Verb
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
/**
 * Step 1: something was changed, after the asked line that it belongs to.
 */
export interface HappenedEvent {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  by: By
  number: number
  phase: Phase
  does: Does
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
/**
 * Step 2: a link told a port something by itself.
 */
export interface LinkReport {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  link: string
  /**
   * The full name of a port: robot3/gps.uart
   */
  to: string
  /**
   * What a link says to one port by itself. No part has sent it.
   */
  what:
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
/**
 * An item that a link gave up. It counts as lost. It has no tx, or it is one that went back into its port after an attempt that failed, or a request that was broken off on the bus because its asker was unplugged (cut) or lost its power (no_power): these have a tx with the same n. It can stand in step 1, 2 or 4.
 */
export interface Drop {
  /**
   * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
   */
  time_ns: number
  link: string
  n: number
  /**
   * The full name of a port: robot3/gps.uart
   */
  from: string
  why: 'queue_full' | 'replaced' | 'cut' | 'no_power' | 'loss'
}
/**
 * Just before the end: what came of one test of the scenario.
 */
export interface Test {
  name: string
  /**
   * invalid: the test could not be judged. That is not passed.
   */
  result: 'passed' | 'failed' | 'invalid'
  /**
   * How often it was looked at. A test sees nothing between two looks.
   */
  looks: number
  /**
   * The first moment that decided it. Missing: there was none, also for a test that had to hold once and never did.
   */
  first_ns?: number
  /**
   * The value at that moment. Without first_ns the value at the last look.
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
 * sent = delivered + in_flight + lost. Bytes on a serial cable, else frames, levels or requests.
 */
export interface Counters {
  delivered: number
  in_flight: number
  lost: number
  sent: number
}
