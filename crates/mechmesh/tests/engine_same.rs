//! Nothing that a client does can change a recording: not a pause, not a step, not a speed, and not a client that reads nothing.

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::json;
use std::path::Path;
use std::time::Duration;

/// Six ways to steer one run. Each gives how often it paused, stepped or changed the speed.
fn steered(way: usize, place: &Place, project: &Path, out: &Path) -> usize {
    let mut client = Client::new(place, project);
    let hello = client.ok(json!({ "hello": { "version": 0 } }));
    let scenario = hello["scenarios"][0]["name"].as_str().unwrap().to_string();
    let end = hello["scenarios"][0]["duration_ns"].as_u64().unwrap();
    let mut acts = 0;
    match way {
        // Single instants, then the rest
        0 => {
            client.ok(start(&scenario, json!("max"), true, Some(out)));
            for _ in 0..25 {
                client.ok(json!({ "step": { "instant": true } }));
                acts += 1;
            }
            client.ok(json!({ "resume": {} }));
        }
        // Steps to moments that lie anywhere
        1 => {
            client.ok(start(&scenario, json!(1), true, Some(out)));
            for n in 1..=17 {
                client.ok(json!({ "step": { "to_ns": end / 17 * n + 1 } }));
                acts += 1;
            }
            client.ok(json!({ "speed": { "speed": "max" } }));
            client.ok(json!({ "resume": {} }));
        }
        // Pauses in the middle of the waiting
        2 => {
            client.ok(start(&scenario, json!(20), false, Some(out)));
            while client.ok(json!({ "pause": {} }))["phase"] != "ended" {
                acts += 1;
                client.ok(json!({ "resume": {} }));
                std::thread::sleep(Duration::from_millis(7));
            }
        }
        // Another speed all the time
        3 => {
            client.ok(start(&scenario, json!(3), false, Some(out)));
            for speed in [json!(50), json!(0.5), json!(12.25), json!("max"), json!(0.0001), json!(40)].iter().cycle() {
                if client.ok(json!({ "speed": { "speed": speed } }))["phase"] == "ended" {
                    break;
                }
                acts += 1;
                std::thread::sleep(Duration::from_millis(11));
            }
        }
        // Everything is watched, and nobody reads it before the run is over
        4 => {
            client.ok(start(&scenario, json!("max"), true, Some(out)));
            for link in client.ok(state())["links"].as_object().unwrap().keys() {
                client.send(json!({ "watch_link": { "link": link, "limit": 1_000_000 } }));
            }
            client.send(json!({ "resume": {} }));
            for _ in 0..20 {
                client.send(state());
                acts += 1;
            }
            wait_for_the_report(out);
        }
        // As the app does it: real pictures of a run that goes at ten times the real time
        _ => {
            client.ok(start(&scenario, json!(10), false, Some(out)));
            for link in client.ok(state())["links"].as_object().unwrap().keys() {
                client.ok(json!({ "watch_link": { "link": link, "limit": 1 } }));
                acts += 1;
            }
        }
    }
    assert_eq!(client.ended()["verdict"], "passed");
    acts
}

#[test]
fn twelve_of_twelve_steered_runs() {
    twelve("quiet");
}

/// `cargo test -p mechmesh --test engine_same -- --ignored under_load`
#[test]
#[ignore = "it keeps all processors of the PC busy"]
fn twelve_of_twelve_steered_runs_under_load() {
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..2 * std::thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    n = std::hint::black_box(n.wrapping_mul(31).wrapping_add(7));
                }
            });
        }
        // Also when a run fails, so that the threads end
        let done = std::panic::catch_unwind(|| twelve("load"));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Err(why) = done {
            std::panic::resume_unwind(why);
        }
    });
}

fn twelve(word: &str) {
    for project in projects() {
        let name = project.file_name().unwrap().to_str().unwrap().to_string();
        let place = Place::new(&format!("same-{word}-{name}"));
        place.trust_known(&project);
        let plain = bytes(&place.recorded(&project, "plain", &[], 0));
        let mut equal = 0;
        for n in 0..12 {
            let out = place.0.join(n.to_string());
            let acts = steered(n % 6, &place, &project, &out);
            assert!(acts > 0, "{name}, {n}: nobody steered this run");
            equal += usize::from(bytes(&out) == plain);
        }
        assert_eq!(equal, 12, "{name}: runs equal to a plain one, out of 12");
    }
}

#[test]
fn the_command_line_has_a_speed_too() {
    let place = Place::new("same-speed");
    let project = repository().join("examples/first-run");
    let plain = place.recorded(&project, "plain", &[], 0);
    let fast = place.recorded(&project, "fast", &["--speed", "40"], 0);
    assert!(bytes(&plain) == bytes(&fast));
    assert_eq!((&report(&plain)["hosting"]["speed"], &report(&fast)["hosting"]["speed"]), (&json!("max"), &json!(40)));
    // The floor holds on every PC: 10 s at 40 times the real time
    assert!(report(&fast)["real_time_ms"].as_u64().unwrap() >= 240);
    let text = std::fs::read_to_string(project.join("project.yaml")).unwrap() + "time: { mode: paced, pace: 25 }\n";
    let paced = place.write("paced/project.yaml", &text);
    let own = place.recorded(&paced, "own", &[], 0);
    assert_eq!(report(&own)["hosting"]["speed"], json!(25));
    assert!(bytes(&own) == bytes(&plain));
    let other = place.recorded(&paced, "other", &["--speed", "max"], 0);
    assert!(report(&other)["hosting"]["speed"] == "max" && report(&other)["notes"].to_string().contains("the speed 25"), "{}", report(&other)["notes"]);
    assert_eq!(place.run(&project).args(["--speed", "0"]).output().unwrap().status.code(), Some(2));
}

/// 2 s at the speed 1 take 2 s, within 10 %. Only on a quiet PC: `cargo test -p mechmesh --test engine_same -- --ignored`.
#[test]
#[ignore = "a busy PC makes it fail"]
fn real_time_is_real_time() {
    let place = Place::new("same-real");
    let mut client = Client::new(&place, &repository().join("examples/first-run"));
    client.ok(json!({ "start": { "duration_ns": 2_000_000_000u64, "speed": 1, "paused": true } }));
    client.ok(json!({ "resume": {} }));
    let began = std::time::Instant::now();
    client.ended();
    let took = began.elapsed().as_secs_f64();
    let speeds: Vec<f64> = client.of_kind("state").iter().map(|s| s["real_speed"].as_f64().unwrap()).collect();
    println!("2 s took {took:.3} s; the speeds that were shown: {speeds:?}");
    assert!((1.8..2.2).contains(&took), "{took}");
}
