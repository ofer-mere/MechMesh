/* Made by scripts/make-types.mjs from proto/edit.schema.json. Do not edit. */

/**
 * How a program changes a project: the request, and the answer. A new project has an answer too. The client names things and gives texts that a person typed; it never says how the file stores them. Texts may come from strangers: show them as text, never as HTML.
 */
export type Edit = Request | Answer | NewAnswer | Result
/**
 * Either operations, or a patch to take back. All of it is done, or nothing.
 */
export type Request =
  | {
      /**
       * Name and version of this form.
       */
      form: 'edit-1'
      /**
       * The files as the client last saw them. If one is different now, nothing is written. Missing: any state will do, as for a person at the command line.
       */
      made_for?: FileMap
      /**
       * Done in this order. Each one sees the project as the one before left it.
       *
       * @minItems 1
       */
      ops: [Operation, ...Operation[]]
    }
  | {
      form: 'edit-1'
      made_for?: FileMap
      /**
       * The patch of an earlier answer: undo. The answer to it has the patch for redo.
       */
      take_back: Patch
    }
/**
 * sha256 over the bytes of the file. null: there is no such file.
 */
export type Fingerprint = string | null
export type Operation =
  | {
      'add-part': AddPart
    }
  | {
      'add-body': AddBody
    }
  | {
      connect: Connect
    }
  | {
      replug: Replug
    }
  | {
      disconnect: Disconnect
    }
  | {
      remove: Remove
    }
  | {
      rename: Rename
    }
  | {
      set: Set1
    }
  | {
      unset: Unset
    }
  | {
      place: PlaceBoxes
    }
/**
 * A new name for a thing. The program refuses one that the file format does not allow.
 */
export type Name = string
/**
 * A new link between ports. Or one more port for a bus, an air or a service that is there.
 */
export type Connect =
  | {
      /**
       * @minItems 2
       */
      ports: [Thing, Thing, ...Thing[]]
      /**
       * Missing: the first type that the fits answer names.
       */
      type?: string
      name?: Name
      /**
       * Only for a service: the side of each port, in the order of 'ports'. Missing: the program finds the side that joins the port.
       *
       * @minItems 2
       */
      sides?: [string, string, ...string[]]
    }
  | {
      port: Thing
      link: Thing
      /**
       * Only for a service.
       */
      side?: string
    }
/**
 * One thing of a project. The kind is needed beside the path, because a body and a part may have the same name.
 */
export type Thing =
  | {
      kind: 'project'
      /**
       * The project itself has no path.
       */
      path: ''
    }
  | {
      kind: 'part' | 'port' | 'link' | 'body'
      /**
       * As in the system view. port: the path of its part, a dot, and the name of the port: robot1/gps.uart. A counted name (joint, joint.can) means all copies.
       */
      path: string
    }
/**
 * Which value of a thing, as a list of names: ["settings", "rate"]. Never one text with dots, because a name can hold a dot itself.
 *
 * @minItems 1
 */
export type Key = [string, ...string[]]
/**
 * Where boxes sit in the drawing.
 */
export type PlaceBoxes =
  | {
      /**
       * @minItems 1
       */
      places: [
        {
          on: Thing
          /**
           * x and y, as in the layout of the system view.
           *
           * @minItems 2
           * @maxItems 2
           */
          at: [number, number]
        },
        ...{
          on: Thing
          /**
           * x and y, as in the layout of the system view.
           *
           * @minItems 2
           * @maxItems 2
           */
          at: [number, number]
        }[]
      ]
    }
  | {
      /**
       * Forget all places, so that the drawing arranges itself.
       */
      forget: true
    }
export type Answer =
  | {
      ok: Done
    }
  | {
      error: Refusal
    }
/**
 * The full name of a part, link or body, as in the project file format. '/' goes into an assembly: robot1/gps.
 */
export type Path = string
/**
 * The chosen way to run. null: the type has no way to run, so it is silent in a run.
 */
export type Way = null | {
  /**
   * The name of the way in the definition.
   */
  name: string
  /**
   * model: our own model. program: real Linux programs. stepped: an outside simulator. replay: a recording. real: the real device. left-out: the project says 'none', so it takes no part in the run. not-found: the type has no way with this name; a finding says so.
   */
  kind: 'model' | 'program' | 'stepped' | 'replay' | 'real' | 'left-out' | 'not-found'
}
/**
 * The two realism labels. null: the chosen way has none, because it is a recording, a real device, left out, or silent.
 */
export type Realism = null | {
  lowest: Level
  highest: Level
  /**
   * How much is modelled for each aspect, if the definition says it one by one. Empty: one level for everything, and lowest and highest are equal.
   */
  aspects: {
    /**
     * The aspect: format/vocabulary/realism.yaml.
     */
    name: 'timing' | 'content' | 'conversation' | 'sharing' | 'faults'
    level: Level
  }[]
  /**
   * How that was checked.
   */
  checked: 'not-checked' | 'documentation' | 'recordings' | 'real-device'
  /**
   * What the definition says is left out, in its words.
   */
  not_modelled: string[]
}
/**
 * From low to high: format/vocabulary/realism.yaml.
 */
export type Level = 'none' | 'placeholder' | 'traffic' | 'behaviour'
/**
 * What travels, from the vocabulary of port types. null: the type is not known, or it can be more than one.
 */
export type Class = 'bytes' | 'frames' | 'transaction' | 'signal' | 'air' | 'power' | null
/**
 * Who says the value. project: the project file, at this thing. all-copies: the project file, at the counted name. assembly: the definition of the assembly around the thing. type: the definition of the part or link, as its usual value. setting: it follows from another setting, such as a frequency from a channel number. nobody: there is no value. The system view uses four of these words with the same meaning; it says project for all-copies.
 */
export type From = 'project' | 'all-copies' | 'assembly' | 'type' | 'setting' | 'nobody'
/**
 * Nothing was written. A program can act on three codes: has-uses, busy, and changed-since (the files are not those of made_for: read the project again). It shows the text of every other one.
 */
export type Refusal =
  | {
      code: 'has-uses'
      text: string
      /**
       * @minItems 1
       */
      uses: [
        {
          file: string
          line: number
          text: string
          /**
           * true: it goes too, with with_uses. false: the user must change it, because the file belongs to one PC.
           */
          goes: boolean
        },
        ...{
          file: string
          line: number
          text: string
          /**
           * true: it goes too, with with_uses. false: the user must change it, because the file belongs to one PC.
           */
          goes: boolean
        }[]
      ]
    }
  | {
      code: 'busy'
      text: string
      /**
       * The lock file that is there. Another program may be editing this project. If none is running, the user can have the lock removed.
       */
      lock: string
    }
  | {
      /**
       * A fixed word for programs: name-taken.
       */
      code: string
      /**
       * A sentence for the user.
       */
      text: string
    }
export type NewAnswer =
  | {
      ok: {
        /**
         * Name and version of this form.
         */
        form: 'new-answer-1'
        /**
         * The name of the project. It can differ from the name of the folder.
         */
        name: string
        notes: string[]
        files: Files
      }
    }
  | {
      error: Refusal
    }

/**
 * The name of each project file, without a folder: project.yaml, project.layout.yaml.
 */
export interface FileMap {
  [k: string]: Fingerprint
}
export interface AddPart {
  /**
   * As it is written in this project: lib/gps-receiver. The word in front is the name that the project gives the library, so it differs from project to project.
   */
  type: string
  /**
   * Missing: the program makes one, and the answer says which.
   */
  name?: Name
  /**
   * The name of the body that carries the part.
   */
  body?: string
}
export interface AddBody {
  name?: Name
}
/**
 * One end of a link moves to another port. The link keeps everything else.
 */
export interface Replug {
  link: Thing
  from: Thing
  to: Thing
}
export interface Disconnect {
  port: Thing
  link: Thing
}
export interface Remove {
  /**
   * @minItems 1
   */
  things: [Thing, ...Thing[]]
  /**
   * true: also remove what names these things. false or missing: if something names them, nothing is done, and the error has-uses lists it.
   */
  with_uses?: boolean
}
export interface Rename {
  on: Thing
  name: Name
}
export interface Set1 {
  on: Thing
  key: Key
  /**
   * Exactly what the person typed. Always text: the program knows whether 115200 is a number here.
   */
  typed: string
}
/**
 * Takes the value out of the project file, so that the usual one counts again.
 */
export interface Unset {
  on: Thing
  key: Key
}
/**
 * The bytes that an edit changed, to take it back. It is a right to write bytes: a program keeps it to itself, and never writes it into a log.
 */
export interface Patch {
  /**
   * Name and version of this form.
   */
  form: 'patch-1'
  /**
   * @minItems 1
   */
  files: [
    {
      /**
       * The project file or its layout file. The program refuses any other.
       */
      file: string
      before: Fingerprint
      after: Fingerprint
      splices: {
        /**
         * A place in the text after the splice before, in bytes of UTF-8.
         */
        at: number
        old: string
        new: string
      }[]
    },
    ...{
      /**
       * The project file or its layout file. The program refuses any other.
       */
      file: string
      before: Fingerprint
      after: Fingerprint
      splices: {
        /**
         * A place in the text after the splice before, in bytes of UTF-8.
         */
        at: number
        old: string
        new: string
      }[]
    }[]
  ]
}
export interface Done {
  /**
   * Name and version of this form.
   */
  form: 'edit-answer-1'
  /**
   * A few words for the undo menu: Add gps.
   */
  title: string
  /**
   * The names that new things got, in the order of the operations.
   */
  names: string[]
  /**
   * Sentences for the user: what the edit does that is easy to miss.
   */
  notes: string[]
  /**
   * What was removed, beside the things that the request names.
   */
  gone: Line[]
  patch: Patch
  result: Result | PlacedResult
}
export interface Line {
  /**
   * The name of the project file.
   */
  file: string
  /**
   * Its line before the edit.
   */
  line: number
  /**
   * One sentence for the user: the cable gps_computer ends at gps.uart
   */
  text: string
}
/**
 * The whole project after the edit. The command view prints the same.
 */
export interface Result {
  view: SystemView
  findings: Findings
  values: Values
  files: Files
}
/**
 * A project written out, so that a program can draw it without knowing the file format. Every assembly and every counted part is written out. It describes the project as it is written, without any variant. Texts come from project files and may come from strangers: show them as text, never as HTML.
 */
export interface SystemView {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'system-view-1'
  /**
   * false: the project file could not be read, so nothing can be drawn. All lists are then empty and the findings say why.
   */
  readable: boolean
  /**
   * Its name, description and file.
   */
  project: Project
  /**
   * In the order of the project file. An assembly stands before the parts inside it.
   */
  parts: Part[]
  /**
   * In the order of the project file, with the links inside assemblies.
   */
  links: Link[]
  /**
   * The things that stand or move in the world and carry the parts, with the bodies inside assemblies.
   */
  bodies: Body[]
  /**
   * Names only.
   */
  variants: string[]
  /**
   * Names only.
   */
  scenarios: string[]
  layout: Layout
}
export interface Project {
  /**
   * null if the file could not be read.
   */
  name: string | null
  /**
   * What the project file says about the project. null: nothing.
   */
  description: string | null
  /**
   * The project file as the checker names it in its findings, with '/' between folders.
   */
  file: string
}
export interface Part {
  path: Path
  /**
   * The label that the project gives. null: show the last word of the path.
   */
  label: string | null
  /**
   * component: an ordinary part. assembly: a group with parts inside; its ports are the ones it hands on. unknown: the project says that nobody has described this part yet. not-found: the checker could not write this part out, for example because its type does not exist; a finding says why. Its ports are then not known.
   */
  kind: 'component' | 'assembly' | 'unknown' | 'not-found'
  /**
   * The type as written: lib/gps-receiver, or unknown.
   */
  type: string
  /**
   * The name of the type for people: GPS receiver. null if the type is unknown or was not found.
   */
  type_name: string | null
  /**
   * One sentence from the definition.
   */
  summary: string | null
  /**
   * Path of the assembly that holds it. null: the project itself.
   */
  inside: string | null
  /**
   * Path of the body that it sits on, as written. The body may be missing, if a finding says so.
   */
  body: string | null
  /**
   * Set for a copy of a counted part. null: the part is written once.
   */
  copy_of: null | {
    /**
     * The counted name in the file, for example joint for joint1 to joint6.
     */
    path: Path
    /**
     * Which copy it is, counted from 1.
     */
    number: number
  }
  way: Way
  realism: Realism
  /**
   * true: the definition says that all its values are invented. A real part with single invented values has false here; see 'invented' of each value.
   */
  invented: boolean
  /**
   * Every setting of the part itself, also those that nobody changed. The values of ports stand at the ports.
   */
  settings: Value[]
  /**
   * All of them, in the order of the definition, also those that no link uses.
   */
  ports: Port[]
}
export interface Value {
  /**
   * For example baud. For one direction of a link: from.space.loss. What the user meant for a bus: intended.bitrate.
   */
  name: string
  /**
   * The value as it would stand in the file: 5Hz, 115200, true, [4.7V, 5.5V]. Always text, so that a reader does not need to know units.
   */
  text: string
  /**
   * Who says it. project: the project file. assembly: the definition of the assembly around the part. type: the definition of the part or link (its factory value). setting: it follows from another setting, such as a frequency from a channel number.
   */
  from: 'project' | 'assembly' | 'type' | 'setting'
  /**
   * true: nobody measured this value and no document says it.
   */
  invented: boolean
}
export interface Port {
  /**
   * Its name in the definition, for example uart0. The full name is the path of the part, a dot, and this name.
   */
  name: string
  /**
   * The text printed on the case.
   */
  label: string | null
  /**
   * A port type of the vocabulary, for example uart.
   */
  type: string
  class: Class
  /**
   * What the signal physically is. Link types join media. null if the type is not in the vocabulary.
   */
  medium: string | null
  /**
   * controller, target, source, sink, output, input or both.
   */
  role: string | null
  /**
   * Every value that the port has: baud, address, level, protocols and so on.
   */
  values: Value[]
  /**
   * Facts that somebody looked for and did not find.
   */
  not_known: string[]
  /**
   * Only for a port of an assembly: the port of the part inside that it hands on, followed to the end if assemblies are nested. Links name that port. null for all other parts, and if the port inside does not exist.
   */
  stands_for: null | PortRef
}
export interface PortRef {
  part: Path
  /**
   * Name of the port on that part.
   */
  port: string
}
export interface Link {
  path: Path
  /**
   * The label that the project gives. null: show the last word of the path.
   */
  label: string | null
  /**
   * cable: joins two ports. bus: many ports on the same wires. air: radios that share a channel. service: a network that somebody else runs.
   */
  shape: 'cable' | 'bus' | 'air' | 'service'
  class: Class
  /**
   * The type as written, for example lib/can-bus.
   */
  type: string
  /**
   * The name of the type for people: CAN bus. null if the type was not found.
   */
  type_name: string | null
  /**
   * One sentence from the definition.
   */
  summary: string | null
  /**
   * Path of the assembly that holds it. null: the project itself.
   */
  inside: string | null
  way: Way
  realism: Realism
  /**
   * true: the definition says that all its values are invented.
   */
  invented: boolean
  /**
   * Settings and conditions (delay, loss and so on) together.
   */
  settings: Value[]
  /**
   * Every port that it joins, with counted names written out. Always the port of the part inside, never the port that an assembly hands on.
   */
  ends: {
    part: Path
    /**
     * Name of the port on that part.
     */
    port: string
    /**
     * Only for a service link: the name of the side, for example ground.
     */
    side: string | null
    /**
     * false: this type of link cannot join this port. It must still be drawn; a finding says why.
     */
    fits: boolean
  }[]
  /**
   * Ends as written that lead to nothing, because the part or the port does not exist. They cannot be drawn; a finding says why.
   */
  lost_ends: string[]
}
export interface Body {
  /**
   * Without the word 'bodies'. Bodies have names of their own: a body and a part may have the same path.
   */
  path: Path
  /**
   * Path of the assembly that holds it. null: the project itself.
   */
  inside: string | null
  /**
   * fixed: it stands still, or rides along with the body it is attached to. moved: the part in 'moved_by' moves it. not-said: nobody says what moves it.
   */
  motion: 'fixed' | 'moved' | 'not-said'
  /**
   * Path of the part that moves it. The part may be missing, if a finding says so.
   */
  moved_by: string | null
  /**
   * Path of the body that carries it.
   */
  attached_to: string | null
}
/**
 * Places from project.layout.yaml, in units of the drawing: x to the right, y down, the upper left corner of the box. Things without a place are not listed; the reader places them.
 */
export interface Layout {
  /**
   * Only parts directly in the project, not those inside an assembly.
   */
  parts: Place[]
  /**
   * Only for a bus, an air or a service, which are drawn as a node.
   */
  links: Place[]
}
export interface Place {
  path: Path
  /**
   * Left side of the box.
   */
  x: number
  /**
   * Upper side of the box.
   */
  y: number
}
/**
 * What the checker found in one project, for the project as written and for each of its variants. The command line prints each finding as level[rule] FILE:LINE [VARIANT] PLACE: TEXT, and leaves out what is null or empty.
 */
export interface Findings {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'findings-1'
  /**
   * The project file that was checked, as in SystemView.project.file.
   */
  file: string
  /**
   * How many findings of each level. The same numbers as in the last line of the command line. That line does not name the accepted ones.
   */
  counts: {
    /**
     * Something does not fit, or a file cannot be understood.
     */
    error: number
    /**
     * Probably a mistake, but the file can be used.
     */
    warning: number
    /**
     * A fact is missing, so nobody knows. This never counts as passed.
     */
    'not-checked': number
    /**
     * Invented values stand in the place of real ones.
     */
    placeholder: number
    /**
     * Nothing is wrong, but people should know it.
     */
    notice: number
    /**
     * The project accepted the finding and says why.
     */
    accepted: number
  }
  /**
   * In the order of the command line.
   */
  findings: Finding[]
}
export interface Finding {
  /**
   * See docs/checker/README.md.
   */
  level: 'error' | 'warning' | 'not-checked' | 'placeholder' | 'notice' | 'accepted'
  /**
   * The name of the rule, for example must-match.
   */
  rule: string
  /**
   * One sentence for people. It may hold text from the project file: show it as text, never as HTML.
   */
  text: string
  /**
   * The file with the mistake. It can be another file than the project, such as a definition or the layout file. null: the checker names only a definition; 'place' then holds its name.
   */
  file: string | null
  /**
   * null if the checker does not know it. Today only the first two steps, reading and shape, know it.
   */
  line: number | null
  /**
   * null: the project as written. Else the finding was made with this variant.
   */
  variant: string | null
  /**
   * The exact place, in the words of the command line: gps.uart.baud, or scenarios.one.events[1]. Empty: the whole file.
   */
  place: string
  /**
   * The thing on the map that this finding is about, or that holds the exact place. It always exists in the system view.
   */
  on: {
    /**
     * Needed beside the path, because a body and a part may have the same name. project: about no single thing on the map (a scenario, the world, a file).
     */
    kind: 'project' | 'part' | 'port' | 'link' | 'body'
    /**
     * project: empty. port: the path of its part, a dot, and the name of the port: robot1/gps.uart. Port names hold no dot. Else the path as in the system view.
     */
    path: string
  }
}
/**
 * What a panel shows about each thing: every value that the thing can have, who says it, and whether an edit can change it. It describes the project as it is written, without any variant. Texts may come from strangers: show them as text, never as HTML.
 */
export interface Values {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'values-1'
  /**
   * false: the project could not be read, or its values are too many to send. 'things' is then empty, and nothing can be changed in a panel.
   */
  complete: boolean
  /**
   * One entry for each thing of the system view, and one for each counted name, which stands for all its copies. A port that an assembly hands on has the values of the port inside, and they are set there.
   */
  things: ThingValues[]
}
export interface ThingValues {
  on: Thing
  /**
   * Which entry of the library answer has the fields of this thing; for a port, the entry of its part. Inside an assembly it can differ from the type in the system view, which is written as in the file of the assembly. null: only the general fields count.
   */
  type: string | null
  /**
   * Each key at most once. For each key the library answer has a field that says what can be typed.
   */
  values: Value1[]
}
export interface Value1 {
  key: Key
  /**
   * The value as a person would type it: 5Hz, 115200, true. A list has a comma between its values, and no brackets: 0.2m, 0m, 0.35m. At a counted name a text such as j$(index) stands as it is written, and at each copy it is worked out. null: no value.
   */
  text: string | null
  from: From
  can_set: boolean
  /**
   * One sentence, exactly when can_set is false.
   */
  why_not: string | null
  /**
   * The variants that set this value, and to what. An edit changes the project as written, so they still win in their variant.
   */
  variants: {
    variant: string
    text: string
  }[]
}
/**
 * Which bytes of a project an answer was made from. Two equal maps mean the same project files. A client sends the map back with an edit, so that nobody writes over a file that has changed since.
 */
export interface Files {
  /**
   * Name and version of this form. A reader refuses any other value.
   */
  form: 'files-1'
  files: FileMap
}
/**
 * For a request that only places boxes. Nothing else can have changed.
 */
export interface PlacedResult {
  layout: Layout
  files: Files
}
