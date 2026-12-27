//! Helpers for the unit tests of this crate.

use crate::checker::{Checker, Places};
use crate::library::Library;
use crate::report::Report;
use mm_types::Value;
use std::path::PathBuf;
use std::sync::Arc;

/// A checker with the built-in vocabulary and no library.
pub fn checker() -> Checker {
    let nowhere = PathBuf::from("/nowhere");
    Checker::new(Places { root: nowhere.clone(), core: nowhere.join("library"), sources: None })
}

/// The data of a piece of a MechMesh file.
pub fn data(text: &str) -> Value {
    mm_format::load(text).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message)).0
}

/// The findings, one text for each.
pub fn lines(report: &Report) -> Vec<String> {
    report.items().iter().map(ToString::to_string).collect()
}

/// An empty folder for the files of one test, in the temporary folder of this PC.
pub fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("mm-check-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("the temporary folder can be written");
    crate::checker::resolve(&folder)
}

/// Small definitions for tests of whole systems. They hold only what the rules look at.
const PARTS_AND_LINKS: &str = "
wire: { kind: link, id: wire, name: Wire, shape: cable, joins: [uart, signal], placeholder_values: false, conditions: { loss: { help: x }, rate_limit: { help: x } } }
patch: { kind: link, id: patch, name: Patch cable, shape: cable, joins: [ethernet], placeholder_values: false }
rs485: { kind: link, id: rs485, name: RS-485 bus, shape: bus, joins: [rs485], placeholder_values: false }
can: { kind: link, id: can, name: CAN bus, shape: bus, joins: [can], placeholder_values: false }
power: { kind: link, id: power, name: Power, shape: bus, joins: [power], placeholder_values: false }
air: { kind: link, id: air, name: Air, shape: air, joins: [rf], placeholder_values: false, settings: { path_loss_exponent: { type: number, default: 2.0 } } }
service: { kind: link, id: service, name: Service, shape: service, sides: { left: { joins: [ethernet] }, right: { joins: [ethernet] } }, placeholder_values: false }
drive:
  kind: component
  id: drive
  ports: { can: { type: can } }
  settings: { node_id: { type: whole, min: 1, max: 9, must_differ_on: [any-can] }, speed: { type: number, default: 1.0 } }
  starts: [cold, hot]
  default_way: model
  ways: { model: { kind: model } }
switch: { kind: component, id: switch, ports: { p: { type: 100base-tx, count: 3 } }, one_network: [p], default_way: model, ways: { model: { kind: model } } }
radio:
  kind: component
  id: radio
  ports: { rf: { type: rf-antenna, protocols: [x-radio], channels: { setting: channel, first: 410MHz, step: 1MHz, first_channel: 1 } } }
  settings: { channel: { type: whole, default: 1 } }
  default_way: model
  ways: { model: { kind: model } }
board:
  kind: component
  id: board
  ports: { usb: { type: usb-device } }
  pin_pool: { pins: 3, types: { uart: 2, gpio: 2 }, level: 3.3V }
  payload: { image: required, programs: true, files: { params: { needed_by: [linux], help: The settings } } }
  versions: { a: { help: The old one }, b: { help: The new one, settings: { memory: { type: whole, default: 8 } } } }
  default_way: linux
  ways: { linux: { kind: program, runs_on: own-kernel, can_use: [uart] }, bench: { kind: real } }
physics: { kind: component, id: physics, reads: [thrust], default_way: model, ways: { model: { kind: model, moves: many-bodies } } }
motor: { kind: component, id: motor, writes: [joint_torque], default_way: model, ways: { model: { kind: model } } }
gps: { kind: component, id: gps, reads: [satellites], default_way: model, ways: { model: { kind: model } } }
survey: { kind: component, id: survey, reads: [place, altitude, magnetic_field], default_way: model, ways: { model: { kind: model } } }
compass: { kind: component, id: compass, reads: [magnetic_field], default_way: model, ways: { model: { kind: model } } }
robot:
  kind: assembly
  id: robot
  settings: { number: { type: whole, default: 1 } }
  ports: { net: computer.eth }
  bodies: { base: { motion: free, mass: 1kg } }
  components:
    computer: { type: unknown, has_ports: { eth: { type: 100base-tx, address: 10.0.0.$(number)/24 } } }
    wheel: { type: this/drive, count: 2, settings: { node_id: $(index) } }
  links: { bus: { bus: this/can, ports: [wheel.can] } }
endless: { kind: assembly, id: endless, components: { inside: { type: this/endless } } }
";

/// The library with the definitions above.
pub fn parts_and_links() -> Arc<Library> {
    let mut library = Library::empty(&PathBuf::from("/nowhere/library"));
    library.defs = data(PARTS_AND_LINKS).as_map().expect("a map").iter().map(|(id, d)| (id.clone(), Arc::new(d.clone()))).collect();
    Arc::new(library)
}

/// The findings for a project that uses the definitions above as `lib/...`. The place starts with `p`.
/// Remarks about parts without a way to run are left out, because most parts of a test have none.
pub fn project(text: &str) -> Vec<String> {
    let libraries = [("lib".to_string(), parts_and_links())].into_iter().collect();
    let mut report = Report::new();
    let checker = checker();
    checker.check_variants("p", &data(text), &libraries, &checker.protocols, false, &mut report);

    report.items().iter().filter(|i| i.rule != "silent").map(ToString::to_string).collect()
}
