//! The walk of the design, from an empty folder to a repaired speed, with the real program. Every file between two steps
//! was written by hand before the commands existed. These tests never write them.

mod edit_help;

use edit_help::{edit, request, run, said, walk_file, work};
use std::fs;
use std::path::Path;

fn is(folder: &Path, step: &str) {
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file(&format!("{step}.yaml")), "{step}");
}

fn drawing_is(folder: &Path, step: &str) {
    assert_eq!(fs::read_to_string(folder.join("project.layout.yaml")).unwrap(), walk_file(&format!("{step}.layout.yaml")), "{step}");
}

#[test]
fn the_walk() {
    let above = work("walk");
    let folder = above.join("my-robot");
    let made = run(&above, &["new", "my-robot"]);
    assert_eq!(made.status.code(), Some(0), "{}", said(&made));
    is(&folder, "01-new");
    assert_eq!(walk_file("01-new.yaml").len(), 192);

    // A part and its place are one request, as the app sends it.
    for (type_, name, at) in [("linux-computer", "computer", "360, 120"), ("gps-receiver", "gps", "0, 120"), ("battery", "battery", "360, 380")] {
        let ops = format!(
            r#"[{{"add-part":{{"type":"lib/{type_}","name":"{name}"}}}},{{"place":{{"places":[{{"on":{{"kind":"part","path":"{name}"}},"at":[{at}]}}]}}}}]"#
        );
        let (code, answer) = request(&folder, ".", &format!(r#"{{"form":"edit-1","ops":{ops}}}"#));
        assert_eq!(code, Some(0), "{answer}");
        assert_eq!(answer["ok"]["title"], format!("Add {name}"));
    }
    is(&folder, "02-parts");
    drawing_is(&folder, "02-parts");

    edit(&folder, "add-body --name robot");
    for part in ["computer", "gps", "battery"] {
        edit(&folder, &format!("set {part} body robot"));
    }
    is(&folder, "03-on-a-body");

    let place = |key: &str, typed: &str| format!(r#"{{"set":{{"on":{{"kind":"project","path":""}},"key":["world","origin","{key}"],"typed":"{typed}"}}}}"#);
    let (code, answer) = request(&folder, ".", &format!(r#"{{"form":"edit-1","ops":[{},{}]}}"#, place("latitude", "52deg"), place("longitude", "5deg")));
    assert_eq!(code, Some(0), "{answer}");
    is(&folder, "04-on-earth");

    edit(&folder, "connect gps.uart computer.uart0");
    edit(&folder, "connect battery.regulated computer.power --name power");
    is(&folder, "05-connected");
    edit(&folder, "set gps.uart baud 9600");
    is(&folder, "06-wrong-speed");
    let wrong = run(&folder, &["check", "."]);
    assert!(said(&wrong).contains("must-match"), "{}", said(&wrong));
    edit(&folder, "set gps.uart baud 115200");
    is(&folder, "07-repaired");
    let right = run(&folder, &["check", "."]);
    assert_eq!(right.status.code(), Some(0), "{}", said(&right));

    edit(&folder, "replug gps_computer computer.uart0 computer.uart1");
    is(&folder, "08-replugged");
    edit(&folder, "rename gps gps_front");
    is(&folder, "09-renamed");
    drawing_is(&folder, "09-renamed");
    edit(&folder, "remove gps_front --with-uses");
    is(&folder, "10-removed");
    drawing_is(&folder, "10-removed");
}

#[test]
fn a_replug_keeps_everything_else() {
    let folder = work("walk-replug");
    fs::write(folder.join("project.yaml"), walk_file("replug/before.yaml")).unwrap();
    let output = run(&folder, &["edit", ".", "replug", "line", "computer.uart0", "computer.uart1"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(said(&output).contains("unplug computer.uart0. It was not changed"), "{}", said(&output));
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file("replug/after.yaml"));
    edit(&folder, "replug line computer.uart1 computer.uart0");
    assert_eq!(fs::read_to_string(folder.join("project.yaml")).unwrap(), walk_file("replug/before.yaml"));
}
