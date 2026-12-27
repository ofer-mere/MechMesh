//! Whole runs: the same project gives the same recording, however it is run.

mod run_support;

use run_support::*;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Every way to run a project that must change nothing.
const WAYS: [&[&str]; 6] = [
    &["--processes", "one"],
    &["--processes", "each"],
    &["--order", "reversed"],
    &["--order", "shuffled:7"],
    &["--processes", "each", "--order", "reversed"],
    &["--processes", "each", "--order", "shuffled:11"],
];

#[test]
fn one_recording_however_it_is_run() {
    for project in projects() {
        let name = project.file_name().unwrap().to_str().unwrap().to_string();
        let place = Place::new(&format!("ways-{name}"));
        place.trust_known(&project);
        let outs: Vec<_> = WAYS.iter().enumerate().map(|(n, way)| place.recorded(&project, &n.to_string(), way, 0)).collect();
        let first = bytes(&outs[0]);
        for (out, way) in outs.iter().zip(WAYS) {
            let said = place.compare(&outs[0], out);
            assert_eq!(said.status.code(), Some(0), "{name} {way:?}: {}", words(&said));
            assert!(bytes(out) == first, "{name} {way:?}: equal as data, but not byte for byte");
        }
        // The six were really run in six ways
        let hosting: Vec<Json> = outs.iter().map(|out| report(out)["hosting"].clone()).collect();
        assert!((1..6).all(|n| !hosting[..n].contains(&hosting[n])), "{hosting:?}");
        let records = records(&outs[0]);
        assert!(of_kind(&records, "rx").count() > 20 && of_kind(&records, "end").all(|e| e["verdict"] == "passed"), "{name}");
    }
}

/// Fixed numbers, worked out by hand. The draw for the start of the sensor comes from `sha256sum`: 343,711 ns. One byte at 9600 bit/s with
/// 10 bits needs 1,041,666 ns and two thirds, and the cable adds 1 us. This joins the engine with the real cable and the real block.
#[test]
fn the_first_run_has_the_right_times() {
    let place = Place::new("times");
    let records = records(&place.recorded(&projects()[0], "a", &[], 0));
    let times = |kind: &str| -> Vec<u64> { of_kind(&records, kind).map(|r| r["time_ns"].as_u64().unwrap()).collect() };
    let start = 343_711;
    let byte = |n: u64| start + n * 10 * 1_000_000_000 / 9600;
    let (tx, rx) = (times("tx"), times("rx"));
    assert_eq!(tx[..6], [byte(1), byte(2), byte(3), byte(4), byte(5), byte(6)]);
    assert_eq!(tx[6], 500_000_000 + byte(1), "the second line starts half a second later");
    assert_eq!((tx.len(), rx.len()), (120, 120), "20 lines of 6 bytes");
    assert!(tx.iter().zip(&rx).all(|(tx, rx)| tx + 1000 == *rx));
    let data: String = of_kind(&records, "tx").take(6).map(|r| r["item"]["bytes"]["data"].as_str().unwrap()).collect();
    assert_eq!(data, "68656c6c6f0a", "hello and a line feed");
    let end = of_kind(&records, "end").next().unwrap();
    assert_eq!(*end, json!({ "time_ns": 10_000_000_000u64, "verdict": "passed", "links": { "cable": { "delivered": 120, "in_flight": 0, "lost": 0, "sent": 120 } } }));
}

/// Two arrivals in one instant at two ports: by the name of the receiving port, whatever the cables and the senders are called.
#[test]
#[cfg(target_os = "linux")]
fn a_tie_is_decided_by_the_receiving_port() {
    let project = projects().pop().unwrap();
    let place = Place::new("tie");
    place.trust_known(&project);
    for (n, way) in WAYS.iter().enumerate() {
        let records = records(&place.recorded(&project, &n.to_string(), way, 0));
        let judge = |output: &'static str| of_kind(&records, "part").filter(|r| r["name"] == "judge").filter_map(move |r| r["outputs"].get(output));
        assert!(judge("order").count() >= 1 && judge("order").all(|o| *o == json!({ "text": "a b" })), "{way:?}");
        assert!(judge("other_orders").count() >= 1 && judge("other_orders").all(|o| *o == json!({ "whole": 0 })), "{way:?}");
        // 2 s at 2 lines a second, 6 bytes a line, one byte a piece: the lines at 0, 0.5, 1 and 1.5 s
        assert_eq!(judge("instants").last(), Some(&json!({ "whole": 24 })), "{way:?}");
        assert_eq!(of_kind(&records, "tie").count(), 24, "{way:?}");
    }
}

/// The places of the lost bytes in the stream of each sender, counted from 0.
fn lost(out: &Path) -> BTreeMap<String, Vec<u64>> {
    let records = records(out);
    let (mut sent, mut first_of) = (BTreeMap::<String, u64>::new(), BTreeMap::new());
    let mut lost = BTreeMap::<String, Vec<u64>>::new();
    for (kind, r) in &records {
        if kind == "tx" {
            let (from, length) = (r["from"].as_str().unwrap().to_string(), r["item"]["bytes"]["data"].as_str().unwrap().len() as u64 / 2);
            let count = sent.entry(from.clone()).or_default();
            first_of.insert(r["n"].as_u64().unwrap(), (from, *count));
            *count += length;
        } else if kind == "rx" {
            let (from, first) = &first_of[&r["n"].as_u64().unwrap()];
            lost.entry(from.clone()).or_default().extend(r["lost"].as_array().unwrap().iter().map(|at| first + at.as_u64().unwrap()));
        }
    }
    lost
}

#[test]
fn another_seed_loses_other_bytes() {
    let place = Place::new("seed");
    let project = &projects()[1];
    let text = std::fs::read_to_string(project.join("project.yaml")).unwrap();
    assert!(text.contains("seed: 1"));
    let other = place.write("other/project.yaml", &text.replace("seed: 1", "seed: 2"));
    // The same bytes in both, so only the luck differs: both parts start at 0
    let (one, again, two) = (place.recorded(project, "1", &[], 0), place.recorded(project, "again", &[], 0), place.recorded(&other, "2", &[], 0));
    let (a, b) = (lost(&one), lost(&two));
    assert_eq!(a, lost(&again));
    for sender in ["left.uart", "right.uart"] {
        assert_ne!(a[sender], b[sender], "{sender}");
        // 5 % of 200 lines with 10 and 11 bytes: 100 and 110 on average
        assert!([&a, &b].iter().all(|l| (50..200).contains(&l[sender].len())), "{sender}: {} and {}", a[sender].len(), b[sender].len());
    }
    assert_ne!(a["left.uart"], a["right.uart"], "each direction has its own luck");
}

/// The same four numbers as in `crates/mm-session/tests/floats.rs`, from a part in Python.
#[test]
#[cfg(target_os = "linux")]
fn numbers_from_python() {
    let place = Place::new("numbers");
    let code = "    for name, value in dict(a=0.1 + 0.2, b=1e-7, c=1e22, d=-0.0).items():\n        part.output(name, value)";
    let project = place.python_part("numbers", code, "scenarios: { s: { duration: 1s } }");
    let records = records(&place.recorded(&project, "out", &[], 0));
    let outputs = &of_kind(&records, "part").next().unwrap()["outputs"];
    assert_eq!(*outputs, json!({ "a": { "number": "0.30000000000000004" }, "b": { "number": "1e-7" }, "c": { "number": "1e22" }, "d": { "number": "-0.0" } }));
}

/// The order of a Python set of texts changes from process to process if nobody holds it still.
#[test]
#[cfg(target_os = "linux")]
fn a_set_in_python_has_one_order() {
    // The control: without the package, Python does give several orders
    let plain = || std::process::Command::new("python3").args(["-c", "print({str(n) for n in range(50)})"]).env_remove("PYTHONHASHSEED").output().unwrap().stdout;
    let one = plain();
    assert!(one.len() > 100 && (0..5).any(|_| plain() != one));
    let place = Place::new("set");
    let project = place.python_part("set", "    part.note(' '.join({str(n) for n in range(50)}))", "scenarios: { s: { duration: 1s } }");
    let first = bytes(&place.recorded(&project, "0", &[], 0));
    assert!(String::from_utf8_lossy(&first).contains("49"));
    for n in 1..6 {
        assert!(bytes(&place.recorded(&project, &n.to_string(), &[], 0)) == first, "run {n}");
    }
}
