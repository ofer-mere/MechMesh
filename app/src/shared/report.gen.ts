/* Made by scripts/make-types.mjs from proto/report.schema.json. Do not edit. */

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
    [k: string]: LinkState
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
