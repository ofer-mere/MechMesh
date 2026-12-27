//! `mechmesh fits`: where a link from one port may end. That its findings are those of `mechmesh check` is tested in `mm-check`.

use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fits(arguments: &[&str]) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_mechmesh"));
    program.current_dir(repository()).env_remove("MECHMESH_CORE").env_remove("MECHMESH_SOURCES");
    program.arg("fits").args(arguments).output().unwrap()
}

fn answer(arguments: &[&str]) -> Json {
    let output = fits(arguments);
    assert_eq!(output.status.code(), Some(0), "{arguments:?}: {}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice::<Json>(&output.stdout).unwrap()["ok"].take()
}

/// `verdict types text` for one end.
fn end(answer: &Json, kind: &str, path: &str) -> String {
    let end = answer["ends"].as_array().unwrap().iter().find(|end| end["on"]["kind"] == kind && end["on"]["path"] == path);
    let end = end.unwrap_or_else(|| panic!("no {kind} {path}"));
    let types: Vec<&str> = end["types"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
    format!("{} {} {}", end["verdict"].as_str().unwrap(), types.join(","), end["text"].as_str().unwrap_or("-"))
}

#[test]
fn the_three_verdicts() {
    let is = answer(&["examples/ground-robot", "computer.uart1"]);
    // Every other port of the view is there, and every link that takes one port more.
    let view = Command::new(env!("CARGO_BIN_EXE_mechmesh")).current_dir(repository()).args(["view", "examples/ground-robot"]).output().unwrap();
    let view: Json = serde_json::from_slice(&view.stdout).unwrap();
    let ports: usize = view["view"]["parts"].as_array().unwrap().iter().map(|part| part["ports"].as_array().unwrap().len()).sum();
    let links = view["view"]["links"].as_array().unwrap().iter().filter(|link| link["shape"] != "cable").count();
    assert_eq!(is["ends"].as_array().unwrap().len(), ports - 1 + links);

    assert_eq!(end(&is, "port", "laptop.uart1"), "fits lib/serial-cable -");
    assert_eq!(end(&is, "port", "gps.uart"), "no  gps.uart is already on gps_cable");
    assert_eq!(end(&is, "port", "computer.eth0"), "no  computer.uart1 is uart, computer.eth0 is 1000base-t. No link joins both");
    let other_speed = end(&is, "port", "safety_board.uart0");
    assert!(other_speed.starts_with("fits") || other_speed.starts_with("mistake lib/serial-cable baud"), "{other_speed}");
    assert!(end(&is, "link", "drive_can").starts_with("no  computer.uart1 is uart. CAN bus joins"), "{}", end(&is, "link", "drive_can"));
}

#[test]
fn a_port_that_is_taken_goes_nowhere_until_its_link_is_away() {
    let taken = answer(&["examples/ground-robot", "gps.uart"]);
    assert!(taken["ends"].as_array().unwrap().iter().all(|end| end["verdict"] == "no"));
    let free = answer(&["examples/ground-robot", "gps.uart", "--without", "gps_cable"]);
    assert_eq!(end(&free, "port", "gps_bridge.serial"), "fits lib/serial-cable -");
}

/// The usual type first, the one for a tight chain last.
#[test]
fn the_order_of_the_types() {
    let is = answer(&["examples/ground-robot", "switch.p5"]);
    let first = end(&is, "port", "laptop.eth0");
    assert!(first.contains("lib/ethernet-cable"), "{first}");
    let types = first.split(' ').nth(1).unwrap();
    assert!(types.starts_with("lib/ethernet-cable"), "{first}");
    assert!(!types.contains("lib/ethercat-cable") || types.ends_with("lib/ethercat-cable"), "{first}");
}

/// A port inside an assembly is reached by the name under which the assembly hands it on.
#[test]
fn ports_of_an_assembly() {
    let is = answer(&["examples/team", "robot1.radio"]);
    assert!(end(&is, "port", "robot2.radio").starts_with("fits"), "{}", end(&is, "port", "robot2.radio"));
    assert_eq!(end(&is, "port", "robot2/radio.antenna"), end(&is, "port", "robot2.radio"));
    assert_eq!(end(&is, "port", "robot1/radio.antenna"), "no  robot1/radio.antenna and robot1.radio are the same port");
    assert_eq!(end(&is, "port", "robot2/gps.uart"), "no  robot2/gps.uart is inside robot2, which does not hand it on");
    assert_eq!(end(&is, "link", "shared_air"), "no  robot1.radio is already on shared_air");
}

#[test]
fn what_is_no_question() {
    let output = fits(&["examples/no-such-folder", "a.b"]);
    assert_eq!((output.status.code(), output.stdout.len()), (Some(2), 0));
    for (arguments, code) in [
        (&["examples/team", "robot1/gps.uart"][..], "inside-an-assembly"),
        (&["examples/team", "robot1"][..], "no-such-thing"),
        (&["examples/team", "robot1.radio", "--without", "robot1/gps_cable"][..], "inside-an-assembly"),
    ] {
        let output = fits(arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(serde_json::from_slice::<Json>(&output.stdout).unwrap()["error"]["code"], code);
    }
}
