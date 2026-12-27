//! What the answers say beside the change, and the cases in which one operation touches several places. The wanted
//! files are written here by hand.

mod edit_help;

use edit_help::{Files, ask, ops, work};
use mm_check::Checker;
use serde_json::{Value as Json, json};
use std::fs;
use std::path::PathBuf;

const HEAD: &str = "format: 1\nkind: project\nname: x\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";

struct Work {
    checker: Checker,
    file: PathBuf,
}

impl Work {
    fn new(name: &str, body: &str) -> Work {
        let folder = work(name);
        let file = folder.join("project.yaml");
        fs::write(&file, format!("{HEAD}{body}")).unwrap();
        Work { checker: edit_help::checker(&folder), file }
    }

    /// Do it, and compare the file without its head.
    fn is(&mut self, op: Json, wanted: &str) -> Json {
        let answer = ask(&mut self.checker, &self.file, &ops(json!([op]))).unwrap_or_else(|error| panic!("{op}: {error}"));
        let text = Files::read(&self.file).project;
        assert_eq!(text.strip_prefix(HEAD).unwrap(), wanted, "{op}");
        answer
    }

    fn refuses(&mut self, op: Json, code: &str) -> String {
        let before = Files::read(&self.file);
        let error = ask(&mut self.checker, &self.file, &ops(json!([op]))).unwrap_err();
        assert_eq!(error["code"], code, "{op}: {error}");
        assert_eq!(Files::read(&self.file), before);
        error["text"].as_str().unwrap().to_string()
    }
}

fn thing(kind: &str, path: &str) -> Json {
    json!({ "kind": kind, "path": path })
}

fn set(kind: &str, path: &str, key: &[&str], typed: &str) -> Json {
    json!({ "set": { "on": thing(kind, path), "key": key, "typed": typed } })
}

#[test]
fn a_value_that_somebody_else_sets_too() {
    let text = "components:\n  gps: { type: lib/gps-receiver }\n  wheel: { type: lib/can-motor-drive, count: 2, settings: { max_torque: 5Nm }, copies: { wheel2: { settings: { max_torque: 3Nm } } } }\nvariants:\n  bad_gps: { gps.uart.baud: 9600 }\n";
    let mut work = Work::new("meaning-set", text);
    let one = text.replace("lib/gps-receiver }", "lib/gps-receiver, ports: { uart: { baud: 115200 } } }");
    let answer = work.is(set("port", "gps.uart", &["baud"], "115200"), &one);
    assert_eq!(answer["notes"], json!(["The variant bad_gps still sets it to 9600."]));
    let two = one.replace("5Nm", "7Nm");
    let answer = work.is(set("part", "wheel", &["settings", "max_torque"], "7Nm"), &two);
    assert_eq!(answer["notes"], json!(["wheel2 has a value of its own and keeps it."]));
    let three =
        two.replace("copies: { wheel2: { settings: { max_torque: 3Nm } } }", "copies: { wheel2: { settings: { max_torque: 3Nm } }, wheel1: { settings: { max_torque: 1Nm } } }");
    work.is(set("part", "wheel1", &["settings", "max_torque"], "1Nm"), &three);
    // The last value of a copy takes the copy with it, and the last copy the whole list.
    let unset = |copy: &str| json!({ "unset": { "on": thing("part", copy), "key": ["settings", "max_torque"] } });
    work.is(unset("wheel1"), &two);
    let answer = work.is(unset("wheel2"), &two.replace(", copies: { wheel2: { settings: { max_torque: 3Nm } } }", ""));
    assert_eq!(answer["gone"].as_array().unwrap().len(), 1, "{answer}");
}

#[test]
fn another_type_for_a_link() {
    let text = "components:\n  a: { type: lib/linux-computer }\n  b: { type: lib/can-motor-drive }\nlinks:\n  l: { bus: lib/can-bus, ports: [a.can0, b.can] }  # mine\n";
    let mut work = Work::new("meaning-type", text);
    let cable = text.replace("bus: lib/can-bus", "cable: lib/serial-cable");
    work.is(set("link", "l", &["type"], "lib/serial-cable"), &cable);
    work.is(set("link", "l", &["type"], "lib/can-bus"), text);
    assert!(work.refuses(set("link", "l", &["type"], "lib/satellite-broadband"), "cannot-set").contains("service"));
    work.refuses(set("link", "l", &["type"], "lib/linux-computer"), "no-such-thing");
    work.refuses(json!({ "unset": { "on": thing("link", "l"), "key": ["type"] } }), "cannot-set");
    // A bus of this type has no loss. A serial cable has it, and for each direction.
    work.refuses(set("link", "l", &["loss"], "5%"), "cannot-set");
    let text = "components:\n  a: { type: lib/linux-computer }\n  b: { type: lib/gps-receiver }\nlinks:\n  l: { cable: lib/serial-cable, ports: [a.uart0, b.uart], loss: 1% }\n";
    let mut work = Work::new("meaning-direction", text);
    work.is(set("link", "l", &["from", "a.uart0", "loss"], "5%"), &text.replace("loss: 1% }", "loss: 1%, from: { a.uart0: { loss: 5% } } }"));
    work.is(json!({ "unset": { "on": thing("link", "l"), "key": ["from", "a.uart0", "loss"] } }), text);
}

#[test]
fn a_body_that_goes() {
    let text = "bodies:\n  arm: { motion: fixed, joints: [j1], frames: [tip] }\n  mast: { attached_to: arm, at: [0m, 0m, 1m], motion: fixed }\ncomponents:\n  drive: { type: lib/can-motor-drive, body: arm, joint: j1, at: [1m, 0m, 0m] }\n  camera: { type: lib/usb-camera, body: arm, frame: tip }\n";
    let mut work = Work::new("meaning-body", text);
    fs::write(work.file.with_file_name("project.local.yaml"), "format: 1\nkind: local\nreal_ports:\n  camera.usb: /dev/x\n").unwrap();
    let wanted =
        "bodies:\n  mast: { at: [0m, 0m, 1m], motion: fixed }\ncomponents:\n  drive: { type: lib/can-motor-drive, at: [1m, 0m, 0m] }\n  camera: { type: lib/usb-camera }\n";
    let answer = work.is(json!({ "remove": { "things": [thing("body", "arm")], "with_uses": true } }), wanted);
    let notes = answer["notes"].to_string();
    assert!(
        notes.contains("The place of drive counts from the world now.") && notes.contains("The place of mast counts from the world now.") && !notes.contains("camera"),
        "{notes}"
    );
    let error = ask(&mut work.checker, &work.file, &ops(json!([{ "remove": { "things": [thing("part", "camera")] } }]))).unwrap_err();
    assert_eq!(error["uses"], json!([{ "file": "project.local.yaml", "line": 4, "text": "camera.usb is joined to a real device on this PC", "goes": false }]));
    let answer = work.is(json!({ "remove": { "things": [thing("part", "camera")], "with_uses": true } }), &wanted.replace("  camera: { type: lib/usb-camera }\n", ""));
    assert!(answer["notes"].to_string().contains("project.local.yaml still names camera.usb"), "{answer}");
}

#[test]
fn who_moves_something_goes() {
    let text = "bodies:\n  a: { motion: { by: engine } }\n  b:\n    motion: { by: engine }\n    mass: 1kg\ncomponents:\n  engine: { type: lib/scripted-motion }\n  robot: { type: lib/field-robot, motion: { by: engine }, settings: { number: 1, code: ./agent } }\n";
    let mut work = Work::new("meaning-motion", text);
    let wanted =
        "bodies:\n  a: { motion: fixed }\n  b:\n    motion: fixed\n    mass: 1kg\ncomponents:\n  robot: { type: lib/field-robot, settings: { number: 1, code: ./agent } }\n";
    work.is(json!({ "remove": { "things": [thing("part", "engine")], "with_uses": true } }), wanted);
    // The same over two lines. The text layer does not replace that, and the answer says what to write.
    let mut work = Work::new("meaning-motion-block", &text.replace("motion: { by: engine }\n    mass", "motion:\n      by: engine\n    mass"));
    let said = work.refuses(json!({ "remove": { "things": [thing("part", "engine")], "with_uses": true } }), "cannot-edit-here");
    assert!(said.contains("line 10") && said.contains("write fixed at bodies.b.motion"), "{said}");
}

/// Events 2 and 3 go, and never 2 and 4. A bus stays while one port is left.
#[test]
fn several_items_of_one_list() {
    let text = "components:\n  a: { type: lib/linux-computer }\n  b: { type: lib/can-motor-drive }\n  c: { type: lib/can-motor-drive }\nlinks:\n  bus: { bus: lib/can-bus, ports: [a.can0, b.can, c.can] }\nscenarios:\n  s:\n    duration: 10s\n    events:\n      - { at: 1s, power_off: a }\n      - { at: 2s, power_off: b }\n      - { at: 3s, power_on: b }\n      - { at: 4s, power_off: c }\n";
    let mut work = Work::new("meaning-list", text);
    let one = text.replace("  b: { type: lib/can-motor-drive }\n", "").replace("b.can, ", "").replace("      - { at: 2s, power_off: b }\n      - { at: 3s, power_on: b }\n", "");
    let remove = |name: &str| json!({ "remove": { "things": [thing("part", name)], "with_uses": true } });
    work.is(remove("b"), &one);
    let two = one.replace("  c: { type: lib/can-motor-drive }\n", "").replace(", c.can", "").replace("      - { at: 4s, power_off: c }\n", "");
    work.is(remove("c"), &two);
    work.refuses(json!({ "disconnect": { "port": thing("port", "a.can0"), "link": thing("link", "bus") } }), "would-be-unreadable");
}

#[test]
fn the_sides_of_a_service() {
    let text =
        "bodies:\n  ground: { motion: fixed }\ncomponents:\n  dish: { type: lib/satellite-terminal, body: ground }\n  gateway: { type: lib/satellite-gateway, body: ground }\n";
    let mut work = Work::new("meaning-sides", text);
    let (dish, gateway) = (thing("port", "dish.antenna"), thing("port", "gateway.feed"));
    let answer = ask(&mut work.checker, &work.file, &ops(json!([{ "connect": { "ports": [gateway, dish] } }]))).unwrap();
    let text = Files::read(&work.file).project;
    let one = answer["result"]["view"]["links"][0].clone();
    assert_eq!(one["shape"], "service", "{text}");
    assert_eq!(
        answer["result"]["findings"]["counts"]["error"].as_u64().unwrap_or(0),
        answer["result"]["findings"]["findings"].as_array().unwrap().iter().filter(|f| f["level"] == "error" && f["rule"] != "service-side").count() as u64,
        "{text}"
    );
}

/// Anchors are no part of the format: the project cannot be read, and an edit leaves it alone.
#[test]
fn anchors_are_refused() {
    let text = "components:\n  gps: &one { type: lib/gps-receiver }\n  other: *one\n";
    let mut work = Work::new("meaning-anchors", text);
    let said = work.refuses(set("part", "gps", &["label"], "Front"), "unreadable");
    assert!(said.contains("anchors (&one) are not allowed"), "{said}");
}

/// A person may choose the side of a service. A side that the port cannot take is refused.
#[test]
fn a_side_that_is_chosen() {
    let text = "components:\n  dish: { type: lib/satellite-terminal }\n  dish2: { type: lib/satellite-terminal }\n  gateway: { type: lib/satellite-gateway }\n";
    let mut work = Work::new("meaning-side", text);
    let ports = json!([thing("port", "dish.antenna"), thing("port", "gateway.feed")]);
    work.refuses(json!({ "connect": { "ports": ports, "sides": ["ground", "space"] } }), "no-link-fits");
    work.refuses(json!({ "connect": { "ports": ports, "sides": ["space", "sea"] } }), "no-link-fits");
    let link = "links:\n  dish_gateway: { service: lib/satellite-broadband, ports: { space: [dish.antenna], ground: [gateway.feed] } }\n";
    work.is(json!({ "connect": { "ports": ports, "sides": ["space", "ground"] } }), &format!("{text}{link}"));
    let more = |side: &str| json!({ "connect": { "port": thing("port", "dish2.antenna"), "link": thing("link", "dish_gateway"), "side": side } });
    work.refuses(more("ground"), "no-link-fits");
    work.is(more("space"), &format!("{text}{}", link.replace("[dish.antenna]", "[dish.antenna, dish2.antenna]")));
}
