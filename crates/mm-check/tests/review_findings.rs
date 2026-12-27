//! What an independent reader found in the repair of 27 December 2026. The inputs are those of the review.
//! Each test failed on the code from before its fix.

use mm_check::{Checker, Places, Report, resolve};
use std::fs;
use std::path::{Path, PathBuf};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("review_findings").join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Folder(resolve(&folder))
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn check(&self) -> Vec<String> {
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library");
        let mut report = Report::new();
        Checker::new(Places { root: self.0.clone(), core, sources: None }).check_file(&self.0.join("project.yaml"), &mut report);
        report.items().iter().map(|item| item.to_string().replace("project.yaml ", "")).collect()
    }
}

fn head(libraries: &str) -> String {
    format!("format: 1\nkind: project\nname: p\nlibraries: {{ {libraries} }}\nworld: {{ start: \"2026-06-01T10:00:00Z\", seed: 1 }}\n")
}

/// The findings of a project with the core library, without the rules that do not matter here.
fn check(name: &str, rest: &str) -> Vec<String> {
    check_with(name, "core: core", rest)
}

fn check_with(name: &str, libraries: &str, rest: &str) -> Vec<String> {
    let folder = Folder::new(name);
    folder.write("project.yaml", &(head(libraries) + rest));
    let quiet = ["[missing-value]", "[silent]", "[generic-links]", "[cannot-run-yet]", "[invented-values]"];
    folder.check().into_iter().filter(|line| !quiet.iter().any(|rule| line.contains(rule))).collect()
}

fn has(found: &[String], line: &str) {
    assert!(found.iter().any(|l| l.contains(line)), "'{line}' is not in {found:#?}");
}

fn has_not(found: &[String], text: &str) {
    assert!(!found.iter().any(|l| l.contains(text)), "'{text}' is in {found:#?}");
}

const UARTS: &str = "components:
  a: { type: unknown, has_ports: { p: { type: uart }, q: { type: uart } } }
  b: { type: unknown, has_ports: { p: { type: uart } } }
";

/// Finding 1. A link that could not be read is no part, and a part is no link.
#[test]
fn a_lost_link_hides_no_missing_part() {
    let rest = "links:
  gps: { cable: core/no-such-cable, ports: [a.p, b.p] }
  k: { cable: core/serial-cable, ports: [a.q, gps.q] }
flows: { f: { from: a, to: gps, rate: 1kbit/s } }
variants: { v: { gps.x: 1 } }
";
    let found = check("lost-link", &format!("{UARTS}{rest}"));
    has(&found, "error[unknown-type] gps: library 'core' has no 'no-such-cable'");
    has(&found, "error[unknown-component] k: there is no component 'gps'");
    has(&found, "error[bad-path] flows.f: to: there is no component 'gps'");
    // A variant can name a link, and this one could not be read.
    has_not(&found, "gps.x");
}

#[test]
fn a_lost_part_hides_no_missing_link() {
    let rest = "components:
  a: { type: core/linux-computer, run: { image: \"debian:12\" } }
  b: { type: core/linux-computer, run: { image: \"debian:12\" } }
  x: { type: core/no-such-part }
links: { l: { cable: core/ethernet-cable, ports: [a.eth0, b.eth0] } }
flows: { f: { from: a, to: b, rate: 1kbit/s, over: [x, nolink] } }
scenarios: { s: { duration: 10s, events: [ { at: 1s, cut: x }, { at: 1s, cut: nolink }, { at: 2s, power_off: x } ] } }
";
    let found = check("lost-part", rest);
    has(&found, "error[bad-path] flows.f: over: there is no link 'x'");
    has(&found, "error[bad-path] flows.f: over: there is no link 'nolink'");
    has(&found, "scenarios.s.events[1]: 'x' (component) cannot be used with 'cut'");
    has_not(&found, "events[3]");
}

const TWO_COMPUTERS: &str = "components:
  a: { type: core/linux-computer, run: { image: \"debian:12\" } }
  b: { type: core/linux-computer, run: { image: \"debian:12\" } }
  far: { type: core/no-such-part }
flows:
  video: { from: a, to: b, rate: 4Mbit/s }
";

/// Finding 2. Only what a way could lead through makes the checker quiet about a missing way.
#[test]
fn a_missing_way_is_told_beside_a_lost_part() {
    let no_route = "error[no-route] flows.video: no links lead from a to b";
    has(&check("no-link", TWO_COMPUTERS), no_route);
    let one = "links: { l: { cable: core/ethernet-cable, ports: [a.eth0, far.eth0] } }\n";
    has(&check("one-link", &format!("{TWO_COMPUTERS}{one}")), no_route);
    let both = "links: { l: { cable: core/ethernet-cable, ports: [a.eth0, far.eth0] }, k: { cable: core/ethernet-cable, ports: [far.eth1, b.eth0] } }\n";
    has_not(&check("way-through-lost-part", &format!("{TWO_COMPUTERS}{both}")), "no-route");
    let lost = "links: { l: { cable: core/no-such-cable, ports: [a.eth0, b.eth0] } }\n";
    has_not(&check("way-through-lost-link", &format!("{TWO_COMPUTERS}{lost}")), "no-route");
}

#[test]
fn a_part_that_moves_nothing_is_told_beside_a_lost_part() {
    let rest = |lost: &str| format!("components:\n  p: {{ type: core/wheeled-physics }}\n  far: {{ type: core/no-such-part{lost} }}\n");
    has(&check("moves-nothing", &rest("")), "error[motion-source] p: computes motion");
    has_not(&check("moves-lost", &rest(", motion: { by: p }")), "[motion-source]");
}

/// Finding 3. The radios that are there are still compared.
#[test]
fn healthy_radios_beside_a_lost_one() {
    let rest = |third: &str| {
        format!(
            "bodies: {{ box: {{ motion: fixed }} }}
components:
  r1: {{ type: core/telemetry-radio, body: box, settings: {{ network_id: 1 }} }}
  r2: {{ type: core/telemetry-radio, body: box, settings: {{ network_id: 2 }} }}
  u: {{ type: core/telemetry-radio, body: box, settings: {{ network_id: 3 }}, ports: {{ antenna: {{ frequency: 868MHz }} }} }}
  r3: {{ type: core/{third}, body: box }}
links:
  air: {{ air: core/radio-channel, ports: [r1.antenna, r2.antenna, u.antenna, r3.antenna] }}
"
        )
    };
    let healthy = check("radios", &rest("telemetry-radio"));
    let found = check("radios-lost", &rest("no-such-radio"));
    has(&healthy, "error[must-match] air: r1.antenna has no partner here. The nearest is ");
    // The lost one could be the partner, so this is no error.
    has(&found, "not-checked[must-match] air: r1.antenna has no partner among the parts that could be read. The nearest is r2.antenna, and they differ: network_id 1 and 2");
    has_not(&found, "error[must-match]");
    has(&found, "not-checked[channel-overlap] air: parts on this link use different frequencies, but r1.antenna, r2.antenna, u.antenna has no bandwidth");
}

/// Finding 4. A library that could not be read does not hide a name that nobody knows.
#[test]
fn unknown_names_beside_an_unread_library() {
    let rest = "components:
  a: { type: unknown, has_ports: { u: { type: uart, level: 3.3V, protocol: mavlnk } } }
  b: { type: core/linux-computer, run: { image: \"debian:12\", settings_files: { x.txt: no-such-importer } } }
";
    let sure = check("names", rest);
    has(&sure, "error[unknown-protocol] a.u: 'mavlnk' is not a known protocol name");
    has(&sure, "error[unknown-behaviour] b: run.settings_files: importer 'no-such-importer' is not listed");
    let found = check_with("names-unread", "core: core, far: some/lib@1.0", rest);
    has(&found, "error[library]");
    // The library that is missing could define them, so nobody can call them wrong. But they are told.
    has(&found, "not-checked[unknown-protocol] a.u: nobody knows the protocol name 'mavlnk'");
    has(&found, "not-checked[unknown-behaviour] b: run.settings_files: nobody knows the importer 'no-such-importer'");
    has_not(&found, "no importer can be run yet");
}

/// Finding 5 and note 12.
#[test]
fn a_plain_dollar_bracket_can_be_written_everywhere() {
    let rest = "components:
  a: { type: core/linux-computer, run: { image: \"debian:12\", programs: { p: \"echo $$(date) $$$(x) $(name\" } } }
scenarios: { s: { duration: 10s, events: [ { at: 1s, note: \"run $(date) first\" }, { at: 2s, note: \"costs $$(5)\" } ] } }
variants: { v: { a.run.image: \"x$$(y)\" }, w: { a.run.image: \"x$(y)\" } }
";
    let found: Vec<String> = check("dollar", rest).into_iter().filter(|line| line.contains("[unknown-substitution]")).collect();
    let named = |place: &str| found.iter().filter(|line| line.contains(place)).count();
    assert_eq!(named("scenarios.s.events[1]: "), 1, "{found:#?}");
    assert_eq!(named("[w] a.run.image"), 1, "{found:#?}");
    // `$$$(x)` is a `$` and a plain `$(`, and `$(name` without an end is no name.
    assert_eq!(found.len(), 2, "{found:#?}");
}

/// Finding 7. When the report is full, the work ends.
#[test]
fn a_full_report_ends_the_work() {
    for (name, from, to, link) in [
        ("supply", "type: power-dc, role: source, voltage: [9V, 9V], current: 1A", "type: power-dc, role: sink, voltage: [5V, 5V], current: 1A", "core/power-wiring"),
        ("clocks", "type: i2c, role: controller, level: 3.3V, clock: 1MHz", "type: i2c, role: target, level: 3.3V, max_clock: 1kHz", "core/i2c-bus"),
    ] {
        let (mut parts, mut ports) = ("components:\n".to_string(), Vec::new());
        for n in 0..4000 {
            let port = if n < 2000 { from } else { to };
            parts += &format!("  a{n}: {{ type: unknown, has_ports: {{ p: {{ {port} }} }} }}\n");
            ports.push(format!("a{n}.p"));
        }
        let folder = Folder::new(name);
        folder.write("project.yaml", &(head("core: core") + &format!("{parts}links: {{ l: {{ bus: {link}, ports: [{}] }} }}\n", ports.join(", "))));
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library");
        let mut checker = Checker::new(Places { root: folder.0.clone(), core, sources: None });
        let mut report = Report::new();
        checker.check_file(&folder.0.join("project.yaml"), &mut report);
        let last = report.items().last().unwrap().to_string();
        assert!(last.starts_with("error[too-large] findings: "), "{name}: {last}");
        // To compare all pairs of 2,000 and 2,000 ports is 4,000,000 steps.
        assert!(checker.steps() < 4_000_000, "{name}: {} steps", checker.steps());
    }
}

/// Finding 8. A test may ask for a value that cannot be. That is a warning, and a test that is always true is none.
#[test]
fn a_test_below_the_lowest_value() {
    let rest = "bodies: { box: { motion: fixed } }
components:
  r1: { type: core/telemetry-radio, body: box }
  r2: { type: core/telemetry-radio, body: box }
links: { air: { air: core/radio-channel, ports: [r1.antenna, r2.antenna] } }
scenarios:
  s:
    duration: 10s
    tests:
      t1: { check: r1.antenna.frequency, above: -5Hz }
      t3: { check: r1.antenna.frequency, below: -5Hz }
      t4: { check: air.delay_mean, at_most: -1ms }
";
    let found = check("tests", rest);
    has_not(&found, "tests.t1");
    has(&found, "warning[bad-value] scenarios.s.tests.t3: 'below: -5Hz' can never be true, because it is never below 0Hz");
    has(&found, "warning[bad-value] scenarios.s.tests.t4: 'at_most: -1ms' can never be true, because it is never below 0s");
}

/// Finding 9. A wrong type inside an assembly is written once, so all copies of the assembly have one finding.
#[test]
fn a_wrong_type_inside_a_counted_assembly() {
    let folder = Folder::new("counted");
    folder.write("lib/library.yaml", "format: 1\nkind: library\nname: t/own\nversion: 1.0.0\nlicense: Apache-2.0\nlibraries: { core: core }\n");
    let assembly = |id: &str, rest: &str| format!("format: 1\nkind: assembly\nid: {id}\nname: A\nsummary: B\nplaceholder_values: true\n{rest}");
    folder.write(
        "lib/assemblies/badin.yaml",
        &assembly("badin", "ports: { out: x.eth0 }\ncomponents: { x: { type: this/nope }, z: { type: core/linux-computer, run: { image: \"debian:12\" } }, v: { type: core/linux-computer, run: { image: \"debian:12\" } } }\nlinks: { w: { cable: this/none, ports: [z.eth0, v.eth0] } }\n"),
    );
    folder.write("lib/assemblies/outer.yaml", &assembly("outer", "components: { q: { type: this/badin, count: 2 }, one: { type: this/badin } }\n"));
    let count = |rest: &str| -> Vec<String> {
        folder.write("project.yaml", &(head("core: core, lib: ./lib") + rest));
        folder.check().into_iter().filter(|line| line.contains("[unknown-type]")).collect()
    };
    let (part, link) = ("library 'this' has no 'nope'", "library 'this' has no 'none'");
    assert_eq!(count("components: { r: { type: lib/badin, count: 2 } }\n"), [format!("error[unknown-type] r/x: {part}"), format!("error[unknown-type] r/w: {link}")]);
    let mut found = count("components: { r: { type: lib/outer, count: 2 } }\n");
    found.sort();
    let mut wanted: Vec<String> = ["r/q/x", "r/one/x"].map(|at| format!("error[unknown-type] {at}: {part}")).into();
    wanted.extend(["r/q/w", "r/one/w"].map(|at| format!("error[unknown-type] {at}: {link}")));
    wanted.sort();
    assert_eq!(found, wanted);
}

/// Note 11. One address alone has nothing to be compared with.
#[test]
fn one_ipv6_address_alone() {
    let rest = |second: &str| {
        format!(
            "components: {{ a: {{ type: unknown, has_ports: {{ e: {{ type: 100base-tx, address: 'fd00::1/64' }} }} }}, b: {{ type: unknown, has_ports: {{ e: {{ type: 100base-tx{second} }} }} }} }}\nlinks: {{ l: {{ cable: core/ethernet-cable, ports: [a.e, b.e] }} }}\n"
        )
    };
    has_not(&check("one-ipv6", &rest("")), "IPv6");
    has(&check("two-ipv6", &rest(", address: 'fd00::2/64'")), "not-checked[ip-networks-differ] l: IPv6 networks are not compared yet");
}
