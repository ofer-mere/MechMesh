//! `mechmesh test` from outside: its exit codes, and the delays and the ratio that the
//! session computes for every link. Written before the command exists.
//!
//! **The numbers.** The sensor sends the 6 bytes `hello` and a line feed twice a second from 343.711 us on, so line n begins at n · 0.5 s + 0.343711 ms.
//! The ports have 1 start bit, 8 data bits, a parity bit and 2 stop bits at 9600 bit/s: a byte takes 12 / 9600 s = 1.25 ms exactly. Every byte
//! travels alone. The cable adds its smallest delay, 1 us, and the condition `delay`. So a byte arrives 1.251 ms after its first bit went out, a
//! line of 6 bytes takes 7.5 ms, and in 10 s there are 20 lines = 120 bytes, 10 lines on each side of 5 s.

mod run_support;

use run_support::*;
use serde_json::{Value as Json, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

const PARTS: &str = "libraries: { lib: core }
components:
  sensor: { type: lib/line-sensor, ports: { uart: { baud: 9600, parity: even, stop_bits: 2 } } }
  reader: { type: lib/line-reader, ports: { uart: { baud: 9600, parity: even, stop_bits: 2 } } }
";

/// Runs `mechmesh test` with a new folder for the results.
fn test(place: &Place, project: &Path, out: &str, more: &[&str]) -> (Output, PathBuf) {
    let out = place.0.join(out);
    let said = place.command("test").arg(project).arg("--core").arg(repository().join("library")).arg("--out").arg(&out).args(more).output().unwrap();
    (said, out)
}

// ---- the exit codes --------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum R {
    Passed,
    Failed,
    Invalid,
}
use R::*;

/// One scenario of 2 s, with its tests in the order of the names and what each must give. In 2 s four lines arrive.
struct Scenario {
    name: &'static str,
    tests: &'static [(&'static str, &'static str, R)],
}

const FOUR_LINES: (&str, &str, R) = ("four", "{ check: reader.lines_received, at_least: 4, must: at_end }", Passed);
const FIVE_LINES: (&str, &str, R) = ("five", "{ check: reader.lines_received, at_least: 5, must: at_end }", Failed);
/// Until 1 ms no byte has arrived (the first one comes at 1.594711 ms), so there is no last line, and no look has a value.
const TOO_EARLY: (&str, &str, R) = ("early", "{ check: reader.last_line, equals: hello, during: [0s, 1ms] }", Invalid);
/// It holds, but the test that it needs does not.
const IN_VAIN: (&str, &str, R) = ("needs_five", "{ check: reader.last_line, equals: hello, must: at_end, needs: [five] }", Invalid);

struct Case {
    what: &'static str,
    scenarios: &'static [Scenario],
    /// The tests of the project itself. They count in every scenario, and alone if there is none.
    common: &'static [(&'static str, &'static str, R)],
    options: &'static [&'static str],
    /// The scenarios that run, in this order; an empty name for the run of a project without one.
    run: &'static [&'static str],
    code: i32,
}

impl Case {
    fn project(&self) -> String {
        let case = self;
        let scenarios: String = case
            .scenarios
            .iter()
            .map(|s| {
                let tests: String = s.tests.iter().map(|(name, test, _)| format!("      {name}: {test}\n")).collect();
                format!("  {}:\n    duration: 2s\n{}{tests}", s.name, if tests.is_empty() { "" } else { "    tests:\n" })
            })
            .collect();
        let common: String = case.common.iter().map(|(name, test, _)| format!("  {name}: {test}\n")).collect();
        let part = |key: &str, text: String| if text.is_empty() { text } else { format!("{key}:\n{text}") };
        with_cable(&(part("scenarios", scenarios) + &part("tests", common)))
    }
}

fn with_cable(more: &str) -> String {
    format!("{HEAD}{PARTS}links: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }} }}\n{more}")
}

const GOOD: Scenario = Scenario { name: "good", tests: &[FOUR_LINES] };
const BAD: Scenario = Scenario { name: "bad", tests: &[FIVE_LINES] };
const NONE: Scenario = Scenario { name: "none", tests: &[] };

const CASES: [Case; 17] = [
    Case { what: "all passed", scenarios: &[GOOD], common: &[], options: &[], run: &["good"], code: 0 },
    Case { what: "one failed", scenarios: &[Scenario { name: "both", tests: &[FIVE_LINES, FOUR_LINES] }], common: &[], options: &[], run: &["both"], code: 1 },
    Case { what: "never a value", scenarios: &[Scenario { name: "both", tests: &[TOO_EARLY, FOUR_LINES] }], common: &[], options: &[], run: &["both"], code: 1 },
    Case { what: "needs a failed one", scenarios: &[Scenario { name: "both", tests: &[FIVE_LINES, IN_VAIN] }], common: &[], options: &[], run: &["both"], code: 1 },
    Case { what: "the first fails, and the second runs all the same", scenarios: &[BAD, GOOD], common: &[], options: &[], run: &["bad", "good"], code: 1 },
    Case { what: "the last fails", scenarios: &[GOOD, BAD], common: &[], options: &[], run: &["good", "bad"], code: 1 },
    Case { what: "one has no test", scenarios: &[NONE, GOOD], common: &[], options: &[], run: &["none", "good"], code: 0 },
    Case { what: "nobody has a test", scenarios: &[NONE], common: &[], options: &[], run: &[], code: 2 },
    Case { what: "the chosen one passes", scenarios: &[BAD, GOOD], common: &[], options: &["--scenario", "good"], run: &["good"], code: 0 },
    Case { what: "the chosen one has no test", scenarios: &[NONE, GOOD], common: &[], options: &["--scenario", "none"], run: &[], code: 2 },
    Case { what: "in the order of the file", scenarios: &[NONE, BAD, GOOD], common: &[], options: &["--scenario", "good", "--scenario", "bad"], run: &["bad", "good"], code: 1 },
    Case { what: "one that is named twice", scenarios: &[BAD, GOOD], common: &[], options: &["--scenario", "good", "--scenario", "good"], run: &["good"], code: 0 },
    // The length: a scenario says its own, a project without one needs `--for`
    Case { what: "no scenario, and a length", scenarios: &[], common: &[FOUR_LINES], options: &["--for", "2s"], run: &[""], code: 0 },
    Case { what: "no scenario, and a length that is too short", scenarios: &[], common: &[FOUR_LINES], options: &["--for", "1s"], run: &[""], code: 1 },
    Case { what: "no scenario and no length", scenarios: &[], common: &[FOUR_LINES], options: &[], run: &[], code: 2 },
    Case { what: "a scenario and a length", scenarios: &[GOOD], common: &[], options: &["--for", "2s"], run: &[], code: 2 },
    Case { what: "a length and no test", scenarios: &[], common: &[], options: &["--for", "2s"], run: &[], code: 2 },
];

/// What an implementation says to a case: the exit code, and the scenarios that ran with their results. Ruled on 27 December 2026: if the
/// chosen scenarios have no test at all, nothing is run, and the code is 2 at once.
type Answer = (i32, Vec<(String, Vec<(String, R)>)>);

fn judge(case: &Case, (code, ran): &Answer) -> Result<(), String> {
    if *code != case.code {
        return Err(format!("{}: exit code {code}", case.what));
    }
    if case.code == 2 && !ran.is_empty() {
        return Err(format!("{}: something ran: {ran:?}", case.what));
    }
    let of = |name: &str| case.scenarios.iter().find(|s| s.name == name).map_or(case.common, |s| s.tests);
    let result = |(name, _, r): &(&str, &str, R)| (name.to_string(), if case.options.contains(&"1s") { Failed } else { *r });
    let expected: Vec<_> = case.run.iter().map(|n| (n.to_string(), of(n).iter().map(result).collect::<Vec<_>>())).collect();
    if *ran != expected {
        return Err(format!("{}: {ran:?}", case.what));
    }
    Ok(())
}

#[test]
#[ignore = "waits for W8a"]
fn exit_codes() {
    let place = Place::new("m3-codes");
    for (n, case) in CASES.iter().enumerate() {
        let project = place.write(&format!("{n}/project.yaml"), &case.project());
        let (said, out) = test(&place, &project, &format!("{n}-out"), case.options);
        let mut ran = vec![];
        if case.code == 2 {
            // Not even begun: no list and no recording
            for entry in fs::read_dir(&out).into_iter().flatten() {
                ran.push((entry.unwrap().file_name().to_string_lossy().into_owned(), vec![]));
            }
        } else {
            let tests: Json = serde_json::from_slice(&fs::read(out.join("tests.json")).unwrap()).unwrap();
            assert_eq!(tests["form"], "tests-1");
            for scenario in tests["scenarios"].as_array().unwrap() {
                let folder = out.join(scenario["folder"].as_str().unwrap());
                let (report, records) = (report(&folder), records(&folder));
                let results: Vec<(String, R)> = report["tests"].as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap().into(), result(&t["result"]))).collect();
                // The recording, the report, the list and the output say the same
                let recorded: Vec<(String, R)> = of_kind(&records, "test").map(|t| (t["name"].as_str().unwrap().into(), result(&t["result"]))).collect();
                assert_eq!(recorded, results, "{}", case.what);
                let bad = |r| results.iter().any(|(_, seen)| *seen == r);
                let (verdict, reason) = match (bad(Failed), bad(Invalid)) {
                    (false, false) => ("passed", Json::Null),
                    // Also if another one was invalid
                    (true, _) => ("failed", json!("test-failed")),
                    (false, true) => ("failed", json!("test-invalid")),
                };
                assert_eq!((&scenario["verdict"], &scenario["reason"]), (&json!(verdict), &reason), "{}", case.what);
                assert_eq!((&report["verdict"], &report["reason"]), (&json!(verdict), &reason), "{}", case.what);
                // The list needs a name, so it is empty for a project without scenarios. The report then has no `scenario` at all
                assert_eq!(report.get("scenario").unwrap_or(&json!("")), &scenario["name"]);
                let name = scenario["name"].as_str().unwrap_or_default();
                if results.is_empty() {
                    assert!(words(&said).lines().any(|l| l.contains(name) && l.contains("no tests")), "{}", words(&said));
                }
                for (name, _) in &results {
                    assert!(words(&said).contains(name.as_str()), "no line for {name}: {}", words(&said));
                }
                ran.push((name.to_string(), results));
            }
        }
        judge(case, &(said.status.code().unwrap(), ran)).unwrap_or_else(|e| panic!("{e}\n{}", words(&said)));
    }
}

fn result(word: &Json) -> R {
    match word.as_str().unwrap() {
        "passed" => Passed,
        "failed" => Failed,
        "invalid" => Invalid,
        other => panic!("{other}"),
    }
}

/// `mechmesh run` keeps its codes, and a scenario with tests is judged there too.
#[test]
#[ignore = "waits for W8a"]
fn a_run_is_judged_too() {
    let place = Place::new("m3-run");
    for (test, code, reason) in [(FOUR_LINES, 0, None), (FIVE_LINES, 1, Some("test-failed")), (TOO_EARLY, 1, Some("test-invalid"))] {
        let text = format!(
            "{HEAD}{PARTS}links: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }} }}\nscenarios: {{ s: {{ duration: 2s, tests: {{ {}: {} }} }} }}\n",
            test.0, test.1
        );
        let project = place.write(&format!("{}/project.yaml", test.0), &text);
        let out = place.recorded(&project, &format!("{}-out", test.0), &[], code);
        assert_eq!(report(&out)["reason"], json!(reason), "{}", test.0);
        assert_eq!(of_kind(&records(&out), "end").next().unwrap()["verdict"], if code == 0 { "passed" } else { "failed" });
    }
}

/// Whoever gives no length, or one too many, is told what to do: "say how long with --for, for example --for 10s, or write a scenario with a duration"
#[test]
#[ignore = "waits for W8a"]
fn the_sentences_about_the_length() {
    let place = Place::new("m3-length");
    for (what, need) in [("no scenario and no length", ["--for", "scenario"]), ("a scenario and a length", ["--for", "scenario"])] {
        let case = CASES.iter().find(|c| c.what == what).unwrap();
        let project = place.write(&format!("{}/project.yaml", case.options.len()), &case.project());
        let (said, _) = test(&place, &project, &format!("{}-out", case.options.len()), case.options);
        assert_eq!(said.status.code(), Some(2), "{what}: {}", words(&said));
        assert!(need.iter().all(|n| words(&said).contains(n)), "{what}: {}", words(&said));
    }
}

/// `--break-links` alone: no scenario, no test and no length. The generated scenario has its own length, and its result for the link is a test, so there is
/// something to judge. It needs `break_test: { slow: { set: delay, to: 10ms }, shows: delivered }` in `serial-cable`.
///
/// The cable passes. In the quiet pass the last byte of a line arrives at n · 0.5 s + 7.844711 ms and the first one of the next line 493.75 ms later:
/// that is the longest gap, so a window is 1.48125 s. Slow from 2 s, normal from 3.48125 s, cut from 4.9625 s, repaired from 6.44375 s to 9.925 s. The
/// last byte before the cut arrives at 4.507844711 s, and the lines of 5, 5.5 and 6 s are offered in the cut.
#[test]
#[ignore = "waits for W8a"]
fn breaking_the_links_needs_no_length() {
    let place = Place::new("m3-break");
    let project = place.write("p/project.yaml", &with_cable(""));
    let (said, out) = test(&place, &project, "out", &["--break-links"]);
    assert_eq!(said.status.code(), Some(0), "{}", words(&said));
    let tests: Json = serde_json::from_slice(&fs::read(out.join("tests.json")).unwrap()).unwrap();
    let scenarios = tests["scenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 1, "{tests}");
    let report = report(&out.join(scenarios[0]["folder"].as_str().unwrap()));
    let results: Vec<_> = report["tests"].as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap(), result(&t["result"]))).collect();
    assert_eq!(results, [("cable", Passed)]);
    // The control: without the option the same project has nothing to judge
    assert_eq!(test(&place, &project, "never", &[]).0.status.code(), Some(2));
}

/// Nothing was judged: 2, and a sentence.
#[test]
#[ignore = "waits for W8a"]
fn nothing_to_judge() {
    let place = Place::new("m3-two");
    let good = format!(
        "{HEAD}{PARTS}links: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart] }} }}\nscenarios: {{ s: {{ duration: 2s, tests: {{ {}: {} }} }} }}\n",
        FOUR_LINES.0, FOUR_LINES.1
    );
    let project = place.write("good/project.yaml", &good);
    let broken = place.write("broken/project.yaml", &good.replace("reader.uart]", "reader.other]"));
    // The control: the same project and no mistake
    assert_eq!(test(&place, &project, "0", &[]).0.status.code(), Some(0));
    for (n, (project, options, word)) in [
        (&broken, vec![], "other"),
        (&project, vec!["--scenario", "nobody"], "nobody"),
        (&project, vec!["--no-such-option"], "no-such-option"),
        (&place.0.join("not-there"), vec![], "not-there"),
    ]
    .into_iter()
    .enumerate()
    {
        let (said, _) = test(&place, project, &format!("out-{n}"), &options);
        assert_eq!(said.status.code(), Some(2), "{options:?}: {}", words(&said));
        assert!(words(&said).contains(word), "{options:?}: {}", words(&said));
    }
}

/// A run that fails gives 1, also if every test in it passed, unless the crash was expected. Without the mark of trust: 2, how to give it, and
/// nothing starts.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "waits for W8a"]
fn runs_that_fail_and_runs_without_trust() {
    let place = Place::new("m3-crash");
    let code = "    part.output('a', 2.0)\n    def act():\n        raise ValueError('no such thing')\n    part.after(mechmesh.SECOND, act)";
    for (name, expect, exit) in [("surprise", "", 1), ("expected", "expect_crash: [p], ", 0)] {
        let scenario = format!("scenarios: {{ s: {{ duration: 2s, {expect}tests: {{ one: {{ check: p.a, at_least: 1, during: [500ms, 900ms] }} }} }} }}");
        let project = place.untrusted_part(name, code, &scenario);
        let (said, out) = test(&place, &project, &format!("{name}-never"), &[]);
        assert_eq!(said.status.code(), Some(2), "{}", words(&said));
        assert!(words(&said).contains("mechmesh trust") && !out.join("tests.json").exists(), "{}", words(&said));

        place.trust(&project, &[(&project.join("parts"), &["python3 behaviours/p.py"])]);
        let (said, out) = test(&place, &project, &format!("{name}-out"), &[]);
        assert_eq!(said.status.code(), Some(exit), "{}", words(&said));
        let tests: Json = serde_json::from_slice(&fs::read(out.join("tests.json")).unwrap()).unwrap();
        let scenario = &tests["scenarios"][0];
        assert_eq!(scenario["reason"], if exit == 1 { json!("crashed") } else { Json::Null });
        assert_eq!(report(&out.join(scenario["folder"].as_str().unwrap()))["tests"][0]["result"], "passed");
    }
}

// ---- the delays ------------------------------------------------------------------------------------------------------------------------

/// What every link must report at the end, in ns and as a decimal. None: it has no value. The mean is rounded to the nearest ns, half away from zero, and
/// the ratio **down** to nine digits after the point, so that 1 says that nothing at all was lost.
struct Way {
    what: &'static str,
    /// In ms: 10 s, but for one.
    long: u64,
    /// Conditions of the cable from the beginning.
    conditions: &'static str,
    events: &'static str,
    delivered: u64,
    lost: u64,
    in_flight: u64,
    mean: Option<u64>,
    max: Option<u64>,
    ratio: Option<&'static str>,
}

const WAYS_OF_THE_CABLE: [Way; 7] = [
    // 60 bytes with 1.251 ms and 60 with 11.251 ms: the mean is 6.251 ms
    Way {
        what: "a delay in the middle",
        long: 10_000,
        conditions: "",
        events: "{ at: 5s, set: cable.delay, to: 10ms }",
        delivered: 120,
        lost: 0,
        in_flight: 0,
        mean: Some(6_251_000),
        max: Some(11_251_000),
        ratio: Some("1"),
    },
    // 60 / (60 + 60)
    Way {
        what: "half is lost",
        long: 10_000,
        conditions: "",
        events: "{ at: 5s, set: cable.loss, to: 100% }",
        delivered: 60,
        lost: 60,
        in_flight: 0,
        mean: Some(1_251_000),
        max: Some(1_251_000),
        ratio: Some("0.5"),
    },
    Way { what: "all is lost", long: 10_000, conditions: ", loss: 100%", events: "", delivered: 0, lost: 120, in_flight: 0, mean: None, max: None, ratio: Some("0") },
    // The lines that begin after 9 s, at 9.0003 s and 9.5003 s, are still on their way at 10 s
    Way {
        what: "some is on its way",
        long: 10_000,
        conditions: "",
        events: "{ at: 9s, set: cable.delay, to: 3s }",
        delivered: 108,
        lost: 0,
        in_flight: 12,
        mean: Some(1_251_000),
        max: Some(1_251_000),
        ratio: Some("1"),
    },
    // 60 bytes with 1,251,000 ns and 60 with 1,251,001 ns: the mean ends in a half
    Way {
        what: "one nanosecond more",
        long: 10_000,
        conditions: "",
        events: "{ at: 5s, set: cable.delay, to: 1ns }",
        delivered: 120,
        lost: 0,
        in_flight: 0,
        mean: Some(1_251_001),
        max: Some(1_251_001),
        ratio: Some("1"),
    },
    // In 4.4 s there are 9 lines, from 0 to 4 s. 6 of them, 36 bytes of 54, arrive: 0.6666…
    Way {
        what: "a third is lost",
        long: 4_400,
        conditions: "",
        events: "{ at: 2900ms, set: cable.loss, to: 100% }",
        delivered: 36,
        lost: 18,
        in_flight: 0,
        mean: Some(1_251_000),
        max: Some(1_251_000),
        ratio: Some("0.666666666"),
    },
    Way { what: "nothing has arrived yet", long: 10_000, conditions: ", delay: 20s", events: "", delivered: 0, lost: 0, in_flight: 120, mean: None, max: None, ratio: None },
];

impl Way {
    fn lines(&self) -> u64 {
        self.long.div_ceil(500)
    }
}

/// `link`: what stands in the report for the cable.
fn right_link(way: &Way, link: &Json) -> Result<(), String> {
    let seen = |key: &str| link["outputs"].get(key).cloned();
    let counters = json!([link["delivered"], link["lost"], link["in_flight"]]);
    let expected = json!([way.delivered, way.lost, way.in_flight]);
    let whole = |ns: Option<u64>| ns.map(|ns| json!({ "whole": ns }));
    if counters == expected && seen("delay_mean") == whole(way.mean) && seen("delay_max") == whole(way.max) && seen("delivered_ratio") == way.ratio.map(|r| json!({ "decimal": r }))
    {
        return Ok(());
    }
    Err(format!("{}: {link}", way.what))
}

/// `tests` are for the one scenario `s`.
fn cable(way: &Way, tests: &str) -> String {
    format!(
        "{HEAD}{PARTS}links: {{ cable: {{ cable: lib/serial-cable, ports: [sensor.uart, reader.uart]{} }} }}\nscenarios:\n  s:\n    duration: {}ms\n    events: [{}]\n    tests:\n{tests}",
        way.conditions, way.long, way.events
    )
}

#[test]
#[ignore = "waits for W8a"]
fn delays_and_ratio() {
    let place = Place::new("m3-delays");
    for (n, way) in WAYS_OF_THE_CABLE.iter().enumerate() {
        let project = place.write(
            &format!("{n}/project.yaml"),
            &cable(way, &format!("      sent: {{ check: cable.sent, equals: {}, must: at_end }}\n", way.delivered + way.lost + way.in_flight)),
        );
        let out = place.recorded(&project, &format!("{n}-out"), &[], 0);
        right_link(way, &report(&out)["links"]["cable"]).unwrap();
    }
}

/// A test sees them as they are at each moment: "all from 0 to now". Before 5 s every byte had the short delay, also in the mean of a moment.
#[test]
#[ignore = "waits for W8a"]
fn a_test_looks_at_the_delays() {
    let place = Place::new("m3-looks");
    let tests = "      mean_before: { check: cable.delay_mean, equals: 1251us, during: [1s, 5s] }
      max_before: { check: cable.delay_max, equals: 1251us, during: [1s, 5s] }
      mean: { check: cable.delay_mean, equals: 6251us, must: at_end }
      max: { check: cable.delay_max, equals: 11251us, must: at_end }
      ratio: { check: cable.delivered_ratio, equals: 100%, must: at_end }
";
    let project = place.write("good/project.yaml", &cable(&WAYS_OF_THE_CABLE[0], tests));
    let report = report(&place.recorded(&project, "good-out", &[], 0));
    let results: Vec<&str> = report["tests"].as_array().unwrap().iter().map(|t| t["result"].as_str().unwrap()).collect();
    assert_eq!(results, ["passed"; 5]);

    // Nothing was delivered: the ratio is 0 and passes, and a test of a delay has nothing to look at
    let tests = "      mean: { check: cable.delay_mean, at_least: 0s, must: at_end }\n      ratio: { check: cable.delivered_ratio, equals: 0%, must: at_end }\n";
    let project = place.write("lost/project.yaml", &cable(&WAYS_OF_THE_CABLE[2], tests));
    let report = run_support::report(&place.recorded(&project, "lost-out", &[], 1));
    let results: Vec<&str> = report["tests"].as_array().unwrap().iter().map(|t| t["result"].as_str().unwrap()).collect();
    assert_eq!(results, ["invalid", "passed"]);
}

// ---- the controls ----------------------------------------------------------------------------------------------------------------------

/// A small `mechmesh test` that knows the result of every test. `wrong` 0 is the right one.
fn model(case: &Case, wrong: usize) -> Answer {
    let long = case.options.contains(&"--for");
    let refused = !long && case.scenarios.is_empty() && wrong != 9 || long && !case.scenarios.is_empty() && wrong != 10;
    if refused {
        return (2, vec![]);
    }
    let names: Vec<&str> = case.options.iter().copied().filter(|o| !o.starts_with("--") && !o.ends_with('s')).collect();
    let alone = [Scenario { name: "", tests: case.common }];
    let all = if case.scenarios.is_empty() { &alone[..] } else { case.scenarios };
    let mut chosen: Vec<&Scenario> = all.iter().filter(|s| names.is_empty() || wrong == 5 || names.contains(&s.name)).collect();
    if wrong == 6 && !names.is_empty() {
        chosen = names.iter().map(|n| case.scenarios.iter().find(|s| s.name == *n).unwrap()).collect();
    }
    // One second is too short for four lines
    let short = case.options.contains(&"1s");
    let ok = |s: &&Scenario| s.tests.iter().all(|t| t.2 == Passed && !short || wrong == 1 && t.2 == Invalid);
    if wrong == 3 {
        let end = chosen.iter().position(|s| !ok(s)).map_or(chosen.len(), |n| n + 1);
        chosen.truncate(end);
    }
    let code = match () {
        () if chosen.iter().all(|s| s.tests.is_empty()) && wrong != 2 => 2,
        () if wrong == 7 && chosen.iter().any(|s| s.tests.is_empty()) => 2,
        () if wrong == 4 => i32::from(!ok(chosen.last().unwrap())),
        () => i32::from(!chosen.iter().all(ok)),
    };
    if code == 2 && wrong != 11 {
        return (2, vec![]);
    }
    let without_needs = |name: &str, r: R| match r {
        _ if wrong == 8 && name == "needs_five" => Passed,
        _ if short => Failed,
        _ => r,
    };
    (code, chosen.iter().map(|s| (s.name.to_string(), s.tests.iter().map(|(n, _, r)| (n.to_string(), without_needs(n, *r))).collect())).collect())
}

/// The checker of today finds no error in the projects of this file. It does not know `needs` yet, so that is taken out.
#[test]
fn the_projects_are_right_files() {
    let place = Place::new("m3-files");
    let lines = |way: &Way| {
        cable(
            way,
            &format!(
                "      x: {}\n      b: {{ check: cable.delay_max, equals: 1251us, during: [1s, 4s] }}\n      z: {{ check: cable.delivered_ratio, equals: 100% }}\n",
                FOUR_LINES.1
            ),
        )
    };
    for (n, text) in CASES.iter().map(Case::project).chain(WAYS_OF_THE_CABLE.iter().map(lines)).enumerate() {
        let project = place.write(&format!("{n}/project.yaml"), &text.replace(", needs: [five]", ""));
        let said = place.command("check").arg(&project).arg("--core").arg(repository().join("library")).output().unwrap();
        assert_eq!(said.status.code(), Some(0), "{text}\n{}", words(&said));
    }
}

#[test]
fn a_wrong_test_command_is_caught() {
    for case in &CASES {
        judge(case, &model(case, 0)).unwrap();
    }
    for (wrong, what) in [
        (1, "invalid counts as passed"),
        (2, "no test at all is a success"),
        (3, "it stops at the first scenario that fails"),
        (4, "only the last scenario gives the code"),
        (5, "--scenario is not looked at"),
        (6, "the order of the options, not of the file"),
        (7, "one scenario without a test is like none with one"),
        (8, "needs is not looked at"),
        (9, "a length of its own where nobody gave one"),
        (10, "--for wins over the scenario"),
        (11, "it runs what nobody judges"),
    ] {
        assert!(CASES.iter().any(|case| judge(case, &model(case, wrong)).is_err()), "not caught: {what}");
    }
}

/// The three numbers from what became of every byte: when its first bit went out, and when it arrives. None: it is lost.
fn link_model(way: &Way, wrong: usize) -> Json {
    let (ms, second) = (1_000_000u64, 1_000_000_000u64);
    let mut delays = vec![];
    let (mut lost, mut in_flight) = (0u64, 0u64);
    for line in 0..way.lines() {
        for byte in 0..6 {
            let first_bit = line * second / 2 + 343_711 + byte * 1_250_000;
            let extra = match way.what {
                "a delay in the middle" if first_bit > 5 * second => 10 * ms,
                "one nanosecond more" if first_bit > 5 * second => 1,
                "some is on its way" if first_bit > 9 * second => 3 * second,
                "nothing has arrived yet" => 20 * second,
                _ => 0,
            };
            let arrives = first_bit + 1_250_000 + 1000 + extra;
            let is_lost = way.what == "all is lost" || way.what == "half is lost" && first_bit > 5 * second || way.what == "a third is lost" && first_bit > 2900 * ms;
            match () {
                () if is_lost => lost += 1,
                () if arrives > way.long * ms => in_flight += 1,
                () => delays.push(arrives - if wrong == 1 { first_bit + 1_250_000 } else { first_bit }),
            }
        }
    }
    let delivered = delays.len() as u64;
    let mut outputs = json!({});
    if delivered > 0 || wrong == 2 {
        let half = if wrong == 7 { 0 } else { delivered / 2 };
        let mean = (delays.iter().sum::<u64>() + half) / delivered.max(1);
        outputs["delay_mean"] = json!({ "whole": if wrong == 5 { delays[delays.len().saturating_sub(1)] } else { mean } });
        outputs["delay_max"] = json!({ "whole": if wrong == 6 { mean } else { delays.iter().copied().max().unwrap_or(0) } });
    }
    let of = delivered + lost + if wrong == 3 { in_flight } else { 0 };
    if of > 0 && !(wrong == 4 && delivered == 0) {
        let billionths = (delivered * 1_000_000_000 + if wrong == 8 { of / 2 } else { 0 }) / of;
        outputs["delivered_ratio"] = json!({ "decimal": (billionths as f64 / 1e9).to_string() });
    }
    json!({ "sent": delivered + lost + in_flight, "delivered": delivered, "lost": lost, "in_flight": in_flight, "outputs": outputs })
}

#[test]
fn wrong_delays_are_caught() {
    for way in &WAYS_OF_THE_CABLE {
        right_link(way, &link_model(way, 0)).unwrap();
    }
    for (wrong, what) in [
        (1, "from the end of the byte"),
        (2, "0 where nothing has arrived"),
        (3, "what is on its way counts as not delivered"),
        (4, "no ratio if all is lost"),
        (5, "the last one as the mean"),
        (6, "the mean as the largest"),
        (7, "the mean is cut"),
        (8, "the ratio is rounded to the nearest"),
    ] {
        let caught = WAYS_OF_THE_CABLE.iter().any(|way| std::panic::catch_unwind(|| right_link(way, &link_model(way, wrong)).is_err()).unwrap_or(true));
        assert!(caught, "not caught: {what}");
    }
}
