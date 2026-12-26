/* Made by scripts/make-types.mjs from proto/system-view.schema.json. Do not edit. */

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
