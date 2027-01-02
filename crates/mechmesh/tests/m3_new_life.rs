//! What a recording shows of the outputs when a life of a part begins. The rule and its tests for each built-in part stand in
//! `crates/mm-parts/tests/m3_new_life.rs`; here it is the whole program.

mod run_support;

use run_support::*;
use serde_json::{Value as Json, json};
use std::path::Path;

const MS: u64 = 1_000_000;

/// The outputs of a part as somebody sees them at the end of this instant who keeps the last value of each.
fn seen(records: &[(String, Json)], part: &str, at: u64) -> Json {
    let mut all = serde_json::Map::new();
    for record in of_kind(records, "part").filter(|r| r["name"] == part && r["time_ns"].as_u64().unwrap() <= at) {
        all.extend(record["outputs"].as_object().into_iter().flatten().map(|(name, value)| (name.clone(), value.clone())));
    }
    Json::Object(all)
}

fn show(bytes: u64, lines: u64, last: &str) -> Json {
    json!({ "bytes_received": { "whole": bytes }, "lines_received": { "whole": lines }, "last_line": { "text": last } })
}

fn is_right(records: &[(String, Json)], part: &str, table: &[(u64, Json)]) {
    for (at, expected) in table {
        assert_eq!(&seen(records, part, *at), expected, "{part} at {at} ns");
    }
}

/// Both parts of the first example are there at 0, also the sensor, to which nobody ever sends anything.
#[test]
#[ignore = "waits for the start values of serial-stream"]
fn a_part_shows_its_start_values_at_0() {
    let place = Place::new("m3-life-first");
    let records = records(&place.recorded(&repository().join("examples/first-run"), "out", &[], 0));
    is_right(&records, "reader", &[(0, show(0, 0, ""))]);
    is_right(&records, "sensor", &[(0, show(0, 0, "")), (10_000 * MS, show(0, 0, ""))]);
    assert!(seen(&records, "reader", 10_000 * MS)["lines_received"]["whole"].as_u64().unwrap() > 0);
}

/// `hello` and a line feed once a second from 0.5 s on, 6 bytes at 9600 bit/s: each line has arrived 7 ms after it began, and nothing of it before.
fn run(place: &Place, name: &str, event: &str) -> Vec<(String, Json)> {
    place.write(
        &format!("{name}/project.yaml"),
        &format!(
            "{HEAD}libraries: {{ lib: core }}
components:
  sensor: {{ type: lib/line-sensor, start_offset: 500ms, settings: {{ rate: 1Hz }} }}
  reader: {{ type: lib/line-reader }}
links: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }} }}
scenarios:
  s:
    duration: 4s
    events:
      - {{ {event} }}
"
        ),
    );
    let project: &Path = &place.0.join(name);
    records(&place.recorded(project, &format!("{name}-out"), &[], 0))
}

/// In the instant of the restart, or of the power that comes back, the counters of the life before are gone. While there is no power nobody looks.
#[test]
#[ignore = "waits for events in a run and for the start values of serial-stream"]
fn a_later_life_shows_them_in_its_first_instant() {
    let place = Place::new("m3-life-later");
    let first = [(0, show(0, 0, "")), (499 * MS, show(0, 0, "")), (507 * MS, show(6, 1, "hello")), (1507 * MS, show(12, 2, "hello"))];
    for (name, event, begin) in [("restart", "at: 2s, restart: reader", 2000 * MS), ("power", "at: 2s, power_off: reader, for: 250ms", 2250 * MS)] {
        let records = run(&place, name, event);
        is_right(&records, "reader", &first);
        is_right(&records, "reader", &[(2000 * MS - 1, show(12, 2, "hello")), (begin, show(0, 0, "")), (2499 * MS, show(0, 0, "")), (2507 * MS, show(6, 1, "hello"))]);
        is_right(&records, "reader", &[(3507 * MS, show(12, 2, "hello"))]);
    }
    // Nothing comes after it, so the beginning is what stays
    let records = run(&place, "silent", "at: 2s, restart: sensor");
    is_right(&records, "sensor", &[(0, show(0, 0, "")), (2000 * MS, show(0, 0, "")), (4000 * MS, show(0, 0, ""))]);
    let again: Vec<&Json> = of_kind(&records, "part").filter(|r| r["name"] == "sensor").map(|r| &r["time_ns"]).collect();
    assert_eq!(again, [&json!(0), &json!(2000 * MS)], "one record for each life");
}
