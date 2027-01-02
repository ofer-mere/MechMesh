//! All scenarios of a project, one after the other, as `mechmesh test` runs them: what the tests of the command line do not look at.

use mm_check::{Checker, Places};
use mm_session::{CannotStart, How, Lists, Suite, TestWishes, Wishes, prepare, run, test};
use serde_json::Value as Json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Two lines in each second, 6 letters each. The cable also says how it can be broken.
const PROJECT: &str = "format: 1
kind: project
name: suite
libraries: { lib: core }
world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }
components:
  gps: { type: lib/line-sensor, settings: { rate: 2Hz, line: hello } }
  reader: { type: lib/line-reader }
links:
  cable: { cable: lib/serial-cable, ports: [gps.uart, reader.uart] }
";

struct Place(PathBuf);

impl Place {
    fn new() -> Place {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("suite-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&place).unwrap();
        Place(place)
    }

    /// The project above with this at its end, after these changes.
    fn project(&self, name: &str, changes: &[(&str, &str)], more: &str) -> PathBuf {
        let mut text = PROJECT.to_string();
        for (old, new) in changes {
            assert!(text.contains(old), "{old:?}");
            text = text.replacen(old, new, 1);
        }
        let folder = self.0.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("project.yaml"), text + more).unwrap();
        folder
    }

    fn checker(&self) -> Checker {
        let core = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../library"));
        Checker::new(Places { core, root: self.0.clone(), sources: None })
    }

    fn test(&self, project: &Path, wishes: &TestWishes) -> (Suite, Vec<String>) {
        let mut written = vec![];
        let out = project.join("out");
        let suite = test(project, &mut self.checker(), wishes, &How::new(), &Lists::default(), Some(&out), &mut |tested| written.extend(tested.written.clone()));
        (suite.unwrap_or_else(|why| panic!("{}: {}", project.display(), told(why))), written)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn told(why: CannotStart) -> String {
    match why {
        CannotStart::Findings(report) => format!("{:?}", report.errors().collect::<Vec<_>>()),
        why => why.to_string(),
    }
}

fn breaks() -> TestWishes {
    TestWishes { break_links: true, ..TestWishes::default() }
}

fn report(suite: &Suite, folder: &str) -> Json {
    serde_json::from_slice(&fs::read(suite.folder.join(folder).join("report.json")).unwrap()).unwrap()
}

fn lines(folder: &Path) -> Vec<String> {
    fs::read_to_string(folder.join("recording.jsonl")).unwrap().lines().map(str::to_string).collect()
}

/// The result of each test, and the sentence.
fn results(report: &Json) -> Vec<(String, String)> {
    let word = |test: &Json, key: &str| test[key].as_str().unwrap().to_string();
    report["tests"].as_array().unwrap().iter().map(|test| (word(test, "name"), word(test, "result"))).collect()
}

/// Nothing of this version can carry a pulse, a voltage or the signal of an encoder. A project with such a wire runs all the same, as long as no part that
/// runs is at its ends, and the report says it.
#[test]
fn a_wire_that_nobody_uses_stops_nothing() {
    let place = Place::new();
    for kind in ["pwm", "analog", "rc-signal", "encoder"] {
        let ends = format!(
            "components:\n  servo: {{ type: unknown, has_ports: {{ in: {{ type: {kind}, level: 3.3V, role: input }} }} }}\n  other: {{ type: unknown, has_ports: {{ out: {{ type: {kind}, level: 3.3V, role: output }} }} }}\n"
        );
        let wire = "links:\n  wire: { cable: lib/signal-wire, ports: [other.out, servo.in] }\n";
        let more = "scenarios: { s: { duration: 2s, tests: { lines: { check: reader.lines_received, at_least: 4, must: at_end } } } }\n";
        let project = place.project(kind, &[("components:\n", &ends), ("links:\n", wire)], more);
        let (suite, _) = place.test(&project, &breaks());
        let first = report(&suite, "s");
        assert!(suite.passed && suite.judged == 2, "{kind}: {first}");
        assert!(first["notes"].to_string().contains("wire: no part on it runs"), "{kind}: {}", first["notes"]);
        assert_eq!(results(&report(&suite, "break-links")), [("cable".to_string(), "passed".to_string())], "{kind}");
    }
}

/// The values that no part puts out: the power of a part, the place of a body, and what the link counts.
#[test]
fn a_test_can_look_at_power_and_at_places() {
    let place = Place::new();
    let scenario = "bodies: { box: { motion: fixed, at: [12m, -3m, 0m] } }
scenarios:
  s:
    duration: 4s
    events:
      - { at: 1100ms, power_off: reader, for: 1500ms }
    tests:
      a_on: { check: reader.powered, equals: true, during: [0s, 1s] }
      b_off: { check: reader.powered, equals: false, during: [1100ms, 2599ms] }
      c_on_again: { check: reader.powered, equals: true, during: [2600ms, 4s] }
      d_never_off: { check: reader.powered, equals: true }
      e_place: { check: bodies.box.east, equals: 12m }
      f_wrong_place: { check: bodies.box.north, equals: 3m }
      g_nobody_hears: { check: cable.delivered, change: true, equals: 0, during: [1200ms, 2500ms] }
      h_lost: { check: cable.lost, above: 0, must: at_end }
";
    let (suite, _) = place.test(&place.project("values", &[], scenario), &TestWishes::default());
    let is = report(&suite, "s");
    let all: Vec<(String, String)> = results(&is);
    let words = ["passed", "passed", "passed", "failed", "passed", "failed", "passed", "passed"];
    assert_eq!(all.iter().map(|(_, word)| word.as_str()).collect::<Vec<_>>(), words, "{:#}", is["tests"]);
    assert!(!suite.passed && is["reason"] == "test-failed", "{}", is["reason"]);
}

/// Who adds a test changes the recording only where the tests stand.
#[test]
fn a_test_changes_nothing_else_in_the_recording() {
    let place = Place::new();
    let scenario = |tests: &str| format!("scenarios: {{ s: {{ duration: 3s, events: [{{ at: 1s, cut: cable, for: 700ms }}]{tests} }} }}\n");
    let passes = ", tests: { one: { check: reader.lines_received, at_least: 1, during: [999999999ns, 3s] } }";
    let recorded = |name: &str, tests: &str| {
        let project = place.project(name, &[], &scenario(tests));
        let (out, lists) = (project.join("out"), Lists::default());
        let prepared = prepare(&project, &mut place.checker(), &Wishes::default(), &lists).unwrap_or_else(|why| panic!("{}", told(why)));
        let ran = run(prepared, &How { out: Some(out.clone()), ..How::new() }, &lists);
        assert!(ran.is_ok());
        lines(&out)
    };
    let (without, with) = (recorded("without", ""), recorded("with", passes));
    assert_eq!(with.iter().filter(|line| line.starts_with("{\"test\"")).count(), 1);
    assert_eq!(without, with.into_iter().filter(|line| !line.starts_with("{\"test\"")).collect::<Vec<_>>());
}

/// The generated scenario is shown so that it can be pasted into the project. There it gives the same run. The tests of the project count in the pasted one
/// and not in the one of MechMesh.
#[test]
fn the_generated_scenario_can_be_pasted() {
    let place = Place::new();
    let (first, written) = place.test(&place.project("first", &[], ""), &breaks());
    assert_eq!((first.tests.scenarios.len(), first.tests.scenarios[0].name.as_str(), written.len()), (1, "break-links", 1));
    let (second, again) = place.test(&place.project("second", &[], &format!("{}tests: {{ t: {{ check: cable.lost, at_least: 1, must: at_end }} }}\n", written[0])), &breaks());
    let names: Vec<&str> = second.tests.scenarios.iter().map(|one| one.name.as_str()).collect();
    assert_eq!((names, &again), (vec!["break_links", "break-links"], &written));
    // All but the description of the run, who asked, and the tests
    let what_happened = |folder: PathBuf| -> Vec<String> {
        let counts = |line: &String| !line.starts_with("{\"run\"") && !line.starts_with("{\"test\"");
        lines(&folder).into_iter().filter(counts).map(|line| line.replace("\"by\":\"scenario\"", "\"by\":\"generated\"")).collect()
    };
    let generated = what_happened(first.folder.join("break-links"));
    assert_eq!(generated.iter().filter(|line| line.starts_with("{\"event\"")).count(), 4, "slow, whole, cut, repaired");
    assert!(generated == what_happened(second.folder.join("break_links")));
    assert_eq!(results(&report(&second, "break_links")), [("t".to_string(), "passed".to_string())]);
    assert_eq!(results(&report(&second, "break-links")), [("cable".to_string(), "passed".to_string())]);
}

/// One scenario cannot begin and one fails. The others have their turn all the same, and the list says what came of each.
#[test]
fn one_scenario_does_not_stop_the_next() {
    let place = Place::new();
    let scenarios = "scenarios:
  scripted: { duration: 1s, script: act.py }
  fails: { duration: 1s, tests: { t: { check: reader.lines_received, at_least: 100, must: at_end } } }
  works: { duration: 1s, tests: { t: { check: reader.lines_received, at_least: 1, must: at_end } } }
";
    let project = place.project("several", &[], scenarios);
    fs::write(project.join("act.py"), "").unwrap();
    let (suite, _) = place.test(&project, &TestWishes::default());
    let list: Json = serde_json::from_slice(&fs::read(suite.folder.join("tests.json")).unwrap()).unwrap();
    assert_eq!(list, serde_json::to_value(&suite.tests).unwrap());
    let of = |key: &str| list["scenarios"].as_array().unwrap().iter().map(|one| one[key].as_str().unwrap_or("-")).collect::<Vec<_>>();
    assert_eq!((of("name"), of("verdict")), (vec!["scripted", "fails", "works"], vec!["-", "failed", "passed"]));
    assert!(of("text")[0].contains("the scenario has a script"), "{list}");
    assert_eq!(of("folder"), of("name"));
    assert!(!suite.passed && suite.judged == 2);
    // Nothing of an older result is overwritten
    let again = test(&project, &mut place.checker(), &TestWishes::default(), &How::new(), &Lists::default(), Some(&suite.folder), &mut |_| ());
    assert!(again.is_err_and(|why| why.to_string().contains("not empty")));
}

/// The tests of the project do not stand in the way of the scenario that breaks every link, and do not count in it. And what could not begin has not passed,
/// also if everything that ran has.
#[test]
fn a_test_of_the_project_that_cannot_run() {
    let place = Place::new();
    let project = place.project("script", &[], "tests: { p: { script: look.py } }\nscenarios: { s: { duration: 1s } }\n");
    fs::write(project.join("look.py"), "").unwrap();
    let (suite, _) = place.test(&project, &breaks());
    let of = |one: &mm_session::forms::ScenarioResult| (one.name.clone(), one.verdict.is_some());
    assert_eq!(suite.tests.scenarios.iter().map(of).collect::<Vec<_>>(), [("s".to_string(), false), ("break-links".to_string(), true)]);
    assert_eq!(results(&report(&suite, "break-links")), [("cable".to_string(), "passed".to_string())]);
    assert!(!suite.passed && suite.judged == 1);
}

/// Without a folder of the user the results go where only this user can read them.
#[test]
fn a_folder_of_its_own() {
    let place = Place::new();
    let project = place.project("own", &[], "tests: { t: { check: cable.lost, equals: 0 } }\n");
    let wishes = TestWishes { length: Some(mm_types::Time::new(1_000_000_000).unwrap()), ..TestWishes::default() };
    let suite = test(&project, &mut place.checker(), &wishes, &How::new(), &Lists::default(), None, &mut |_| ()).unwrap_or_else(|why| panic!("{}", told(why)));
    assert!(suite.passed && suite.folder.starts_with(std::env::temp_dir()) && !suite.folder.starts_with(&place.0));
    assert_eq!(suite.tests.scenarios[0].name, "");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&suite.folder).unwrap().permissions()) & 0o777, 0o700);
    fs::remove_dir_all(&suite.folder).unwrap();
}

/// Every part of the two robots is started again and then loses its power for 300 ms, each at a moment of its own that no rhythm has. No part crashes, and
/// afterwards something arrives on every link that carries something all the time.
#[test]
fn every_part_of_a_robot_begins_again() {
    let place = Place::new();
    for name in ["arm-v1", "ground-robot-v1"] {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name);
        let (folder, paths) = (place.0.join(name), example.join("paths"));
        fs::create_dir_all(folder.join("paths")).unwrap();
        for path in paths.is_dir().then(|| fs::read_dir(&paths).unwrap()).into_iter().flatten() {
            let path = path.unwrap();
            fs::copy(path.path(), folder.join("paths").join(path.file_name())).unwrap();
        }
        let (file, text) = (folder.join("project.yaml"), fs::read_to_string(example.join("project.yaml")).unwrap());
        fs::write(&file, &text).unwrap();
        let prepared = prepare(&file, &mut place.checker(), &Wishes { scenario: Some("stop".into()), ..Wishes::default() }, &Lists::default());
        let system = prepared.unwrap_or_else(|why| panic!("{}", told(why))).system;

        let parts: Vec<&str> = system.parts.iter().filter(|part| part.behaviour.is_some()).map(|part| part.name.as_str()).collect();
        assert!(parts.len() >= 5, "{name}: {parts:?}");
        let (mut events, mut at) = (String::new(), 1_000_000_123u64);
        for what in ["restart: ", "for: 300ms, power_off: "] {
            for part in &parts {
                events += &format!("      - {{ at: {at}ns, {what}{part} }}\n");
                at += 387_654_321;
            }
        }
        let busy = system.links.iter().filter(|link| link.break_test.as_ref().is_some_and(|test| test.rises == mm_contract::Rises::WhileWorking));
        let end = at + 3_000_000_000;
        let tests: String =
            busy.map(|link| format!("      {0}: {{ check: {0}.delivered, change: true, above: 0, must: at_end, during: [{at}ns, {end}ns] }}\n", link.name)).collect();
        let scenario = format!("scenarios:\n  again:\n    duration: {end}ns\n    events:\n{events}    tests:\n{tests}");
        fs::write(&file, text.replacen("scenarios:\n", &scenario, 1)).unwrap();

        let (suite, _) = place.test(&folder, &TestWishes { scenarios: vec!["again".into()], ..TestWishes::default() });
        let report = report(&suite, "again");
        assert!(suite.passed, "{name}: {} {} {:#}", report["reason"], report["text"], report["tests"]);
        assert_eq!(report["events"].as_array().map(Vec::len), Some(2 * parts.len()), "{name}");
    }
}
