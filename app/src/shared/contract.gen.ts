/* Made by scripts/make-types.mjs from proto/contract.schema.json. Do not edit. */

/**
 * The messages between the engine and a part in another process, contract 1. On a pipe each message stands in an envelope with its number, ToPartLine and FromPartLine, and each envelope is 4 bytes of length (lowest first) and that many bytes of JSON, at most 16 MiB. One message of the engine gets exactly one answer. What this schema cannot say: a name may not be given twice in one object, and a whole number is written with digits only (5, not 5.0 or 5e0). Texts come from parts and may come from strangers: show them as text, never as HTML.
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
 * Whole nanoseconds, at most 2^53. A moment counts from the start of the run.
 */
export type Ns = number
export type Count = number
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
export type Line =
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
/**
 * The speed of a serial line in bits a second. The upper limit is a choice of MechMesh, not a fact about devices.
 */
export type Baud = number
/**
 * Bits in one second.
 */
export type BitRate = number
export type Address = number
/**
 * What the user loaded into the part.
 */
export type Payload =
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
export type When =
  | {
      every: {
        period_ns: Ns
        from_ns: Ns
        until_ns?: Ns
      }
    }
  | {
      at_ns: Ns[]
    }
export type StandInDoes =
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
        address: Address
        write: Data
        read: ReadLength
      }
    }
  | {
      level: Level
    }
/**
 * Bytes, two digits for each.
 */
export type Hex = string
/**
 * 11 bits, or 29 bits with extended. A larger one is refused by the bus.
 */
export type CanId = number
/**
 * How many bytes the sender wants to read. 0: it only writes.
 */
export type ReadLength = number
/**
 * What a pin drives, or what a wire has. open: nothing drives it.
 */
export type Level = 'high' | 'low' | 'open'
/**
 * next: the address goes on by itself. one: it stays.
 */
export type RegisterStep = 'next' | 'one'
export type Small = number
/**
 * Something about the part itself has changed.
 */
export type Change =
  | {
      part: PartChange
    }
  | {
      port: {
        /**
         * Its own name: can, not left.can.
         */
        port: string
        change: PortChange
      }
    }
export type PartChange =
  | {
      setting: KeyValue
    }
  | {
      fault: KeyValue
    }
export type PortChange =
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
/**
 * One thing as a link carries it, or, in an arrival only, what the link says to a port by itself.
 */
export type Item =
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
      level: Level
    }
  | {
      request: Request
    }
  | {
      response: Response
    }
  | {
      report: What
    }
/**
 * How a request ended. no_address: no device answered to the address. device_silent: it stopped in the middle. refused_byte: it did not take a byte. bus_stuck: a line of the bus is held. queue_full: too many requests of this port wait already, and this one never went out.
 */
export type Status = 'ok' | 'no_address' | 'device_silent' | 'refused_byte' | 'bus_stuck' | 'queue_full'
/**
 * What a link says to one port by itself. No part has sent it.
 */
export type What =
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
        count: Count
      }
    }
  | {
      /**
       * The level of the wire at this port has become this, and no part sent it: a cable was cut, or the run begins.
       */
      level: Level
    }
  | {
      /**
       * A request of this port has ended without an answer of a device.
       */
      response: {
        id: Count
        status: Status
      }
    }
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
 * One thing that a part sends. It holds no time: the link gives the times. The link says what it carries, and also whether an id, a length or an address fits: a part that sends what its link does not carry is stopped with broke-contract.
 */
export type Offer =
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
      level: Level
    }
  | {
      request: OfferedRequest
    }
  | {
      response: OfferedResponse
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
 * panic: a built-in part stopped itself. ended: the process of the part ended. broke-contract: it sent something that is not allowed. Another word: the type of a Python exception, ValueError. It is the class's own short name (type(e).__name__ in Python), not the qualified one. Each character that is not a letter (A-Z, a-z), a digit or _ becomes _; then the name is cut at 64 characters; then panic becomes panic_ and ended becomes ended_, because these two words mean the other cases.
 */
export type CrashKind = string

/**
 * The part begins, at at_ns, and what it sends in its answer has that time. This is 0, or later if the part was started again: then it knows nothing of its earlier life.
 */
export interface Start {
  /**
   * The number of this contract: 1. A part that knows another number refuses.
   */
  contract: number
  part: PartId
  at_ns: Ns
  /**
   * How often this part has begun before in this run: 0 the first time. The luck of a part depends on it.
   */
  life: Count
  /**
   * The full name: robot3/gps
   */
  name: string
  /**
   * The name of the behaviour in its library.
   */
  behaviour: string
  seed: SeedText
  /**
   * As at the beginning of the run. What has changed since stands in changes.
   */
  settings: Values
  ports: Ports
  messages: Messages
  /**
   * The part's rhythm starts this long after at_ns.
   */
  start_offset_ns: Ns
  /**
   * As in advance.
   */
  until_ns: Ns
  echo: Echo
  payload?: Payload
  /**
   * Everything that was changed before and still counts. Apply it before anything else. Missing: nothing.
   */
  changes?: Change[]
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
   * The kind of port in the project file: uart, can.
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
export interface CanLine {
  bitrate: BitRate
  /**
   * So many frames can wait at this port.
   */
  longest_queue: Count
}
export interface EthernetLine {
  rate: BitRate
  /**
   * So many bytes of frames can wait at this port, the one on the wire included. Missing: no limit.
   */
  queue_bytes?: Count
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
  address?: Address
  /**
   * Of a controller: the speed of the bus.
   */
  clock?: BitRate
  answer_delay_ns: Count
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
export interface StandInEntry {
  port: string
  /**
   * Missing: this entry sends nothing by itself.
   */
  when?: When
  does: StandInDoes
}
export interface Data {
  data: Hex
}
export interface OfferedCan {
  id: CanId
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
  reads: RegisterStep
  writes: RegisterStep
  bytes_per_address: Small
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
  size: Small
  signed: boolean
  access: 'read' | 'write' | 'read-write'
  /**
   * The value after power on.
   */
  reset?: Count
  scale?: DecimalText
  /**
   * Where its value comes from. code: the behaviour of the device writes it.
   */
  from?:
    | 'code'
    | {
        setting: string
      }
}
export interface KeyValue {
  key: string
  value: Value
}
/**
 * It is now this time.
 */
export interface Advance {
  part: PartId
  time_ns: Ns
  /**
   * What was changed now, in order. Apply it before the arrivals. Missing: nothing.
   */
  changes?: Change[]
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
export interface Can {
  id: CanId
  extended: boolean
  remote: boolean
  data: Data
  /**
   * First bit on the wire. In an arrival the times are those at the receiver, in a tx record those at the sender.
   */
  starts_ns: Ns
  ends_ns: Ns
}
export interface Ethernet {
  frame: Data
  starts_ns: Ns
  ends_ns: Ns
}
export interface Request {
  id: Count
  address: Address
  write: Data
  read: ReadLength
  starts_ns: Ns
  ends_ns: Ns
}
export interface Response {
  id: Count
  status: Status
  data: Data
  starts_ns: Ns
  ends_ns: Ns
}
/**
 * The run is over.
 */
export interface Stop {
  part: PartId
  reason: 'finished' | 'stopped' | 'failed'
}
/**
 * The answer to start and advance. In contract 1 every at_ns is the time of this turn.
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
export interface OfferedRequest {
  /**
   * Chosen by the part that asks. The response, or the report about it, has the same.
   */
  id: Count
  address: Address
  write: Data
  read: ReadLength
}
/**
 * The answer to a request that has arrived. A device gives it in the same turn.
 */
export interface OfferedResponse {
  id: Count
  status: Status
  data: Data
  /**
   * How long the device holds the bus before it answers.
   */
  hold_ns: Count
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
