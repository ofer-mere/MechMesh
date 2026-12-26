//! Mistakes that this checker once took over from its Python prototype.
//!
//! Each test is one entry of `docs/checker/differences-from-the-reference.md`. It writes files that are
//! wrong in the way that nobody saw, and files that are right and were refused, and says what the checker answers.

use mm_check::{Checker, Places, Report, resolve};
use std::fs;
use std::path::{Path, PathBuf};

/// A folder for the files of one test. It is removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("mm-copied-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let folder = Folder(resolve(&folder));
        folder.library("lib", "libraries: { core: core }\nbehaviours: { b: { planned: true } }");
        folder
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn library(&self, folder: &str, rest: &str) {
        self.write(&format!("{folder}/library.yaml"), &format!("format: 1\nkind: library\nname: test/{folder}\nversion: 0.1.0\nlicense: Apache-2.0\n{rest}\n"));
    }

    /// Write a component or an assembly into the library `lib`, and say where it is.
    fn define(&self, kind: &str, id: &str, rest: &str) -> String {
        let folder = if kind == "assembly" { "assemblies" } else { "components" };
        let name = format!("lib/{folder}/{id}.yaml");
        let invented = if rest.contains("placeholder_values") { "" } else { "placeholder_values: true\n" };
        self.write(&name, &format!("format: 1\nkind: {kind}\nid: {id}\nname: A\nsummary: B\n{invented}{rest}\n"));
        name
    }

    /// The findings about one of these rules, one line for each. Several rules have a space between them.
    fn check(&self, name: &str, rules: &str) -> Vec<String> {
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library");
        let mut checker = Checker::new(Places { root: self.0.clone(), core, sources: None });
        let mut report = Report::new();
        checker.check_file(&self.0.join(name), &mut report);
        report.items().iter().map(ToString::to_string).filter(|line| rules.split(' ').any(|rule| line.contains(&format!("[{rule}] ")))).collect()
    }

    fn component(&self, id: &str, rest: &str, rules: &str) -> Vec<String> {
        let name = self.define("component", id, rest);
        self.check(&name, rules)
    }

    fn assembly(&self, id: &str, rest: &str, rules: &str) -> Vec<String> {
        let name = self.define("assembly", id, rest);
        self.check(&name, rules)
    }

    /// Check a project that can use the core library and `lib`.
    fn project(&self, rest: &str, rules: &str) -> Vec<String> {
        let world = if rest.contains("world:") { "" } else { "world: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n" };
        let libraries = if rest.contains("libraries:") { "" } else { "libraries: { core: core, lib: ./lib }\n" };
        self.write("p.yaml", &format!("format: 1\nkind: project\nname: p\n{libraries}{world}{rest}\n"));
        self.check("p.yaml", rules)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const NOTHING: [&str; 0] = [];

/// Two serial ports on one cable.
fn on_a_cable(a: &str, b: &str) -> String {
    format!(
        "components: {{ a: {{ type: unknown, has_ports: {{ p: {{ type: uart, {a} }} }} }}, b: {{ type: unknown, has_ports: {{ p: {{ type: uart, {b} }} }} }} }}\nlinks: {{ w: {{ cable: core/serial-cable, ports: [a.p, b.p] }} }}"
    )
}

#[test]
fn p20_both_ends_say_which_voltage_they_accept() {
    let f = Folder::new("p20");
    let check = |a: &str, b: &str| f.project(&on_a_cable(a, b), "signal-level");
    // The second end is looked at too.
    assert_eq!(check("level: 3.3V, accepts_level: [0V, 5.5V]", "level: 5V, accepts_level: [4V, 5V]"), ["error[signal-level] p.yaml w: a.p uses 3.3V, but b.p accepts 4V to 5V"]);
    assert_eq!(check("level: 3.3V, accepts_level: [0V, 5.5V]", "level: 5V, accepts_level: [3V, 5V]"), NOTHING);
    // Only the higher end says it. Nobody knows what the lower one stands, so the general rule still counts.
    assert_eq!(
        check("level: 3.3V", "level: 5V, accepts_level: [3V, 5V]"),
        ["warning[signal-level] p.yaml w: a.p uses 3.3V, b.p uses 5V. Works only if the 3.3 V input stands 5 V. Placeholder rule."]
    );
    // Equal voltages can be wrong too.
    assert_eq!(check("level: 5V, accepts_level: [3V, 3.6V]", "level: 5V"), ["error[signal-level] p.yaml w: b.p uses 5V, but a.p accepts 3V to 3.6V"]);
    assert_eq!(check("level: 5V, accepts_level: [3V, 5.5V]", "level: 5V"), NOTHING);
}

#[test]
fn p20d_a_port_that_accepts_a_voltage_without_a_level() {
    let f = Folder::new("p20d");
    let (known, wrong, right) = ("level: 5V", "unknown: [level], accepts_level: [3V, 3.6V]", "unknown: [level], accepts_level: [3V, 5.5V]");
    let errors = |a: &str, b: &str| f.project(&on_a_cable(a, b), "signal-level").into_iter().filter(|l| l.starts_with("error")).collect::<Vec<_>>();
    assert_eq!(errors(known, wrong), ["error[signal-level] p.yaml w: a.p uses 5V, but b.p accepts 3V to 3.6V"]);
    assert_eq!(errors(wrong, known), ["error[signal-level] p.yaml w: b.p uses 5V, but a.p accepts 3V to 3.6V"]);
    assert_eq!(errors(known, right), NOTHING);
}

/// A component with real values, whose first evidence entry has this quote.
fn quoted(path: &str, facts: &str, quote: &str) -> String {
    format!(
        "placeholder_values: false\n{facts}\nsources: {{ s: {{ url: \"https://example.org/x\", opened: \"2026-01-01\" }} }}\nevidence:\n  - {{ for: {path}, source: s, line: 1, quote: \"{quote}\" }}\n  - {{ for: ports.p, how: guess, why: x }}"
    )
}

fn check_quotes(name: &str, cases: &[(&str, &str, &str, &[&str])]) {
    let f = Folder::new(name);
    for (n, (setting, value, quote, expected)) in cases.iter().enumerate() {
        let facts = format!("ports: {{ p: {{ type: rs485 }} }}\nsettings: {{ x: {{ type: {setting}, default: {value} }} }}");
        assert_eq!(f.component(&format!("c{n}"), &quoted("settings.x", &facts, quote), "quote"), *expected, "{value}, {quote}");
    }
}

#[test]
fn entry_16_a_quote_with_a_unit() {
    check_quotes(
        "16",
        &[
            (
                "voltage",
                "5mV",
                "Level 5 V",
                &["error[quote] c0: settings.x is 5mV, but the quote holds 5 V, and that is not 5mV. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            (
                "voltage",
                "5mV",
                "Level 5V",
                &["error[quote] c1: settings.x is 5mV, but the quote holds 5V, and that is not 5mV. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            ("voltage", "5V", "Level 5 V", &[]),
            ("voltage", "3300mV", "Level 3.3 V", &[]),
            (
                "time",
                "5ms",
                "Starts after 5 s",
                &["error[quote] c4: settings.x is 5ms, but the quote holds 5 s, and that is not 5ms. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            // Without a unit after the number, the unit can stand anywhere, for example above a table.
            ("voltage", "5mV", "Level in mV: 5", &[]),
        ],
    );
}

#[test]
fn entry_16b_units_that_our_files_cannot_write() {
    check_quotes(
        "16b",
        &[
            (
                "current",
                "800mA",
                "Draws 800 \u{b5}A",
                &["error[quote] c0: settings.x is 800mA, but the quote holds 800 µA, and that is not 800mA. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            (
                "current",
                "800mA",
                "Draws 800 \u{3bc}A",
                &["error[quote] c1: settings.x is 800mA, but the quote holds 800 μA, and that is not 800mA. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            (
                "current",
                "800mA",
                "Draws 800 uA",
                &["error[quote] c2: settings.x is 800mA, but the quote holds 800 uA, and that is not 800mA. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            ("current", "0.8mA", "Draws 800 \u{b5}A", &[]),
            (
                "voltage",
                "2V",
                "Up to 2 kV",
                &["error[quote] c4: settings.x is 2V, but the quote holds 2 kV, and that is not 2V. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            ("voltage", "2000V", "Up to 2 kV", &[]),
        ],
    );
}

#[test]
fn entry_17_hexadecimal_numbers() {
    check_quotes(
        "17",
        &[
            (
                "whole",
                "68",
                "Address 0x68",
                &["error[quote] c0: settings.x is 68, but the quote does not hold 68. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            (
                "whole",
                "0",
                "Address 0x68",
                &["error[quote] c1: settings.x is 0, but the quote does not hold 0. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            ("whole", "104", "Address 0x68", &[]),
            ("whole", "68", "Address 68, register 0x10", &[]),
            (
                "whole",
                "69",
                "Board size 10x45 mm",
                &["error[quote] c4: settings.x is 69, but the quote does not hold 69. If it follows from the quote, write 'how: derived', 'by' and 'why'"],
            ),
            ("whole", "45", "Board size 10x45 mm", &[]),
        ],
    );
}

const PORT_WITH_SPEEDS: &str = "ports: { p: { type: uart, level: 3.3V, baud: 9600, speeds: [9600, 19200], protocols: [ubx, nmea] } }";

fn with_that_port(f: &Folder, baud: u32, rest: &str) -> Vec<String> {
    f.define("component", "u", PORT_WITH_SPEEDS);
    f.project(&format!("components: {{ u: {{ type: lib/u, ports: {{ p: {{ baud: {baud} }} }} }} }}\n{rest}"), "bad-value unknown-protocol")
}

#[test]
fn p21_a_port_that_a_variant_changes() {
    let f = Folder::new("p21");
    let wrong = "error[bad-value] p.yaml [v] u.p.baud: baud: 12345 is not one of the speeds of this port (9600, 19200)";
    assert_eq!(with_that_port(&f, 9600, "variants: { v: { u.p.baud: 12345 } }"), [wrong]);
    assert_eq!(with_that_port(&f, 9600, "variants: { v: { u.p.baud: 19200 } }"), NOTHING);
    // A mistake that the port had before is not told again for a change of something else.
    let told = with_that_port(&f, 7, "variants: { v: { u.p.protocol: nmea } }");
    assert!(told.iter().all(|line| line.ends_with(" u.p: baud: 7 is not one of the speeds of this port (9600, 19200)")), "{told:?}");
}

#[test]
fn p21_a_port_that_an_event_changes() {
    let f = Folder::new("p21b");
    let event = |change: &str| with_that_port(&f, 9600, &format!("scenarios: {{ s: {{ duration: 5s, events: [ {{ at: 1s, {change} }} ] }} }}"));
    assert_eq!(event("set: u.p.baud, to: 12345"), ["error[bad-value] p.yaml scenarios.s.events[1]: baud: 12345 is not one of the speeds of this port (9600, 19200)"]);
    assert_eq!(event("set: u.p.baud, to: 19200"), NOTHING);
    let mut told = event("set: u.p.protocol, to: zz");
    assert!(told.pop().is_some_and(|line| line.starts_with("error[unknown-protocol] p.yaml scenarios.s.events[1]: 'zz' is not a known protocol name")));
    assert_eq!(told, ["error[bad-value] p.yaml scenarios.s.events[1]: protocol: zz is not one of the protocols of this port (ubx, nmea)"]);
}

#[test]
fn p26_a_value_below_the_lowest_allowed_one() {
    let f = Folder::new("p26");
    let cable = |rest: &str| f.project(&format!("{}\n{rest}", on_a_cable("level: 5V", "level: 5V")), "bad-value bad-path");
    let with = |facts: &str| f.project(&on_a_cable("level: 5V", "level: 5V").replace("core/serial-cable,", &format!("core/serial-cable, {facts},")), "bad-value");
    assert_eq!(with("loss: -1%"), ["error[bad-value] p.yaml w: loss: -1% is below the lowest allowed value 0%"]);
    assert_eq!(with("delay: -1ms"), ["error[bad-value] p.yaml w: delay: -1ms is below the lowest allowed value 0s"]);
    assert_eq!(with("loss: 1%"), NOTHING);
    assert_eq!(cable("variants: { v: { w.loss: -1% } }"), ["error[bad-path] p.yaml [v] w.loss: -1% is below the lowest allowed value 0%"]);
    assert_eq!(
        cable("scenarios: { s: { duration: 5s, events: [ { at: 1s, set: w.loss, to: -1% } ] } }"),
        ["error[bad-value] p.yaml scenarios.s.events[1]: -1% is below the lowest allowed value 0%"]
    );
    assert_eq!(cable("flows: { f: { from: a, to: b, rate: -1Mbit/s, over: [w] } }"), ["error[bad-value] p.yaml flows.f: rate: -1Mbit/s is below the lowest allowed value 0bit/s"]);
}

#[test]
fn p26_a_condition_of_a_link_type_that_starts_below_the_lowest_value() {
    let f = Folder::new("p26-link");
    let link = |loss: &str| {
        let ways = "ways: { model: { kind: model, behaviour: b, modelled: behaviour, checked: not-checked } }\ndefault_way: model";
        f.write(
            "lib/links/l.yaml",
            &format!("format: 1\nkind: link\nid: l\nname: A\nsummary: B\nplaceholder_values: true\nshape: cable\njoins: [ethernet]\nsmallest_delay: 1us\nports_notice_cut: false\nconditions: {{ loss: {{ help: x, default: {loss} }} }}\n{ways}\n"),
        );
        f.check("lib/links/l.yaml", "bad-value schema")
    };
    assert_eq!(link("-5%"), ["error[bad-value] l: conditions.loss: default -5% is below the lowest allowed value 0%"]);
    assert_eq!(link("5%"), NOTHING);
}

#[test]
fn p26b_speeds_below_zero() {
    let f = Folder::new("p26b");
    let port = |facts: &str| f.component("c", &format!("ports: {{ p: {{ type: rs485, {facts} }} }}"), "bad-value");
    assert_eq!(port("speeds: [9600, -9600bit/s]"), ["error[bad-value] c.p: speeds: -9600bit/s is below the lowest allowed value 0bit/s"]);
    assert_eq!(port("speed_range: [-9600bit/s, 9600]"), ["error[bad-value] c.p: speed_range: -9600bit/s is below the lowest allowed value 0bit/s"]);
    assert_eq!(port("speed_range: [0bit/s, 9600]"), NOTHING);
}

#[test]
fn p22_places_and_directions() {
    let f = Folder::new("p22");
    let wrong = "world:
  start: \"2026-06-01T10:00:00Z\"
  seed: 1
  obstacles: { roof: { at: [0m, 0m, 1m], size: [1m, 1m, 1m], facing: { yaw: 1m }, blocks_sky: true } }
time: { start_offset: -5s }
bodies: { b: { motion: fixed, at: [0m, 0m, 1s], facing: { pitch: 1m }, frames: { tip: { at: [0m, 0m, 0m], facing: { yaw: 1m } } } } }
components: { s: { type: core/ethernet-switch, at: [1m, 2m, 3V], facing: { roll: 3s } } }";
    assert_eq!(
        f.project(wrong, "bad-value schema yaml"),
        [
            "error[bad-value] p.yaml world.obstacles.roof.facing.yaw: '1m' is a length, but an angle is needed",
            "error[bad-value] p.yaml time.start_offset: -5s is below the lowest allowed value 0s",
            "error[bad-value] p.yaml s: at: '3V' is a voltage, but a length is needed",
            "error[bad-value] p.yaml s: facing.roll: '3s' is a time, but an angle is needed",
            "error[bad-value] p.yaml b: frames.tip.facing.yaw: '1m' is a length, but an angle is needed",
            "error[bad-value] p.yaml b: at: '1s' is a time, but a length is needed",
            "error[bad-value] p.yaml b: facing.pitch: '1m' is a length, but an angle is needed"
        ]
    );
    let right = wrong.replace("1m }", "1deg }").replace("3s }", "-3deg }").replace("1s]", "-1m]").replace("3V", "-3m").replace("-5s", "0s");
    assert_eq!(f.project(&right, "bad-value schema yaml"), NOTHING);
    assert_eq!(
        f.component("c", "ports: { p: { type: can, at: [1V, 0m, 0m], facing: { yaw: 5m } } }", "bad-value"),
        ["error[bad-value] c.p: at: '1V' is a voltage, but a length is needed", "error[bad-value] c.p: facing.yaw: '5m' is a length, but an angle is needed"]
    );
}

#[test]
fn entry_18_a_way_that_comes_with_its_evidence() {
    let f = Folder::new("18");
    let ways = "ways: { m: { kind: model, behaviour: b, modelled: behaviour, checked: documentation } }\ndefault_way: m";
    let source = "sources: { s: { url: \"https://example.org/x\", opened: \"2026-01-01\" } }\nevidence: [ { for: ways.m.checked, source: s, line: 1, quote: \"x\" } ]";
    f.define("component", "base", &format!("ports: {{ p: {{ type: can }} }}\n{ways}\n{source}"));
    f.define("component", "bare", &format!("ports: {{ p: {{ type: can }} }}\n{ways}"));
    let of = |text: &str| f.component("c", text, "evidence");
    assert_eq!(of("based_on: this/base\nports: { q: { type: can } }"), NOTHING);
    assert_eq!(of("based_on: this/base\nways: { m: { modelled: traffic } }"), NOTHING);
    let missing = ["error[evidence] c: way 'm' says checked: documentation, but no evidence entry is for ways.m.checked"];
    assert_eq!(of("based_on: this/base\nways: { m: { checked: documentation } }"), missing);
    assert_eq!(of("based_on: this/bare\nports: { q: { type: can } }"), missing);
    // The word that the checker uses for this inside does nothing in a file.
    assert_eq!(of(&format!("ports: {{ p: {{ type: can }} }}\n{ways}\nx-supported: [ways.m.checked]")), missing);
}

#[test]
fn entry_19_the_limits_of_a_setting() {
    let f = Folder::new("19");
    let setting = |facts: &str| f.component("c", &format!("ports: {{ p: {{ type: can }} }}\nsettings: {{ x: {{ {facts} }} }}"), "bad-value");
    assert_eq!(setting("type: frequency, max: 5V"), ["error[bad-value] c: settings.x: max '5V' is a voltage, but a frequency is needed"]);
    assert_eq!(setting("type: whole, min: 5V, default: 3"), ["error[bad-value] c: settings.x: min '5V' must be a whole number"]);
    assert_eq!(setting("type: time, min: 5s, max: 1s, default: 3s"), ["error[bad-value] c: settings.x: min 5s is above max 1s"]);
    assert_eq!(setting("type: text, max: 1"), ["error[bad-value] c: settings.x: max: a text has no lowest or highest value"]);
    assert_eq!(setting("type: time, min: 1s, max: 1s"), NOTHING);
    assert_eq!(
        f.assembly("a", "settings: { x: { type: whole, min: 5V } }\ncomponents: { s: { type: core/ethernet-switch } }", "bad-value"),
        ["error[bad-value] a: settings.x: min '5V' must be a whole number"]
    );
}

/// A cable to a port of `three`, an assembly that hands on ports of the assemblies inside it.
fn cable_to(f: &Folder, port: &str) -> Vec<String> {
    f.define("assembly", "box", "components: { sw: { type: core/ethernet-switch } }\nports: { out: sw.p1 }");
    f.define("assembly", "two", "components: { box: { type: this/box } }\nports: { out: box.out }");
    let gone = if port == "gone" { "gone: two.gone, " } else { "" };
    f.define("assembly", "three", &format!("components: {{ two: {{ type: this/two }}, pair: {{ type: this/box, count: 2 }} }}\nports: {{ out: two.out, {gone}all: pair.out }}"));
    f.project(
        &format!("components: {{ a: {{ type: lib/three }}, s: {{ type: core/ethernet-switch }} }}\nlinks: {{ l: {{ cable: core/ethernet-cable, ports: [a.{port}, s.p1] }} }}"),
        "unknown-component unknown-port",
    )
}

#[test]
fn p17_a_port_of_an_assembly_in_an_assembly() {
    assert_eq!(cable_to(&Folder::new("p17"), "out"), NOTHING);
}

#[test]
fn p17_the_message_says_what_is_wrong_with_the_inner_port() {
    let f = Folder::new("p17b");
    assert_eq!(
        cable_to(&f, "gone"),
        [
            "error[unknown-port] three ports.gone: two is an assembly, and it has no port 'gone'. It has: out",
            "error[unknown-port] p.yaml l: a/two is an assembly, and it has no port 'gone'. It has: out"
        ]
    );
    assert_eq!(cable_to(&f, "all"), ["error[unknown-port] p.yaml l: a/pair has several copies. A cable needs one, for example a/pair1.out"]);
}

#[test]
fn p18_an_assembly_alone_knows_its_libraries() {
    let f = Folder::new("p18");
    assert_eq!(f.assembly("a", "components: { s: { type: core/ethernet-switch } }", "unknown-library unknown-type"), NOTHING);
    let unknown = ["error[unknown-library] lib/assemblies/a.yaml s: 'nope' is not in libraries"];
    assert_eq!(f.assembly("a", "components: { s: { type: nope/part } }", "unknown-library unknown-type"), unknown);
}

#[test]
fn p19_an_assembly_alone_has_no_world() {
    let f = Folder::new("p19");
    f.define("component", "real", "ports: { p: { type: can } }\nways: { r: { kind: real, host_ports: { p: can-interface } } }\ndefault_way: r");
    let rules = "needs-project real-time";
    assert_eq!(
        f.assembly("a", "components: { r: { type: this/real } }", rules),
        ["not-checked[needs-project] lib/assemblies/a.yaml: an assembly alone has no world and no time. What depends on them is checked in a project that uses this assembly"]
    );
    assert_eq!(f.assembly("b", "components: { s: { type: core/ethernet-switch } }", rules), NOTHING);
    assert_eq!(
        f.project("components: { a: { type: lib/a } }", rules),
        ["error[real-time] p.yaml a/r: is a real device (way 'r'), so it cannot wait for simulated time. Set time.mode to real. The run will then not repeat exactly"]
    );
}

const TWO_CAN_PORTS: &str = "ports: { can1: { type: can, bitrate: 125000, terminator: true }, can2: { type: can, bitrate: 125000, terminator: true } }";

fn on_a_bus(f: &Folder, parts: &str, ports: &str) -> Vec<String> {
    f.project(&format!("components: {{ {parts} }}\nlinks: {{ w: {{ bus: core/can-bus, ports: [{ports}] }} }}"), "must-differ must-match bandwidth")
}

#[test]
fn p23_a_part_does_not_disagree_with_itself() {
    let f = Folder::new("p23");
    f.define(
        "component",
        "two",
        &format!("{TWO_CAN_PORTS}\nsettings: {{ node: {{ type: whole, default: 5, must_differ_on: [any-can] }}, group: {{ type: whole, default: 1, must_match_on: [any-can] }} }}"),
    );
    assert_eq!(on_a_bus(&f, "x: { type: lib/two }", "x.can1, x.can2"), NOTHING);
    assert_eq!(
        on_a_bus(&f, "x: { type: lib/two }, z: { type: lib/two, settings: { node: 6, group: 2 } }", "x.can1, x.can2, z.can1"),
        ["error[must-match] p.yaml w: group must be the same everywhere: x has 1, z has 2"]
    );
}

#[test]
fn p23_what_two_ports_of_a_part_send() {
    let f = Folder::new("p23b");
    f.define("component", "plain", TWO_CAN_PORTS);
    f.define("component", "serial", "ports: { u1: { type: uart, level: 3.3V, baud: 38400 }, u2: { type: uart, level: 3.3V, baud: 38400 } }");
    // On a bus it is added up.
    let bus = |second: u32| on_a_bus(&f, &format!("x: {{ type: lib/plain, ports: {{ can1: {{ sends: 100000 }}, can2: {{ sends: {second} }} }} }}"), "x.can1, x.can2");
    assert_eq!(bus(50_000), ["error[bandwidth] p.yaml w: all together: 150000 bit/s of data, but at most 125000 bit/s fit"]);
    assert_eq!(bus(10_000), NOTHING);
    // A cable has the full speed in each direction.
    let cable = |first: u32| {
        f.project(
            &format!("components: {{ x: {{ type: lib/serial, ports: {{ u1: {{ sends: {first} }}, u2: {{ sends: 20000 }} }} }} }}\nlinks: {{ w: {{ cable: core/serial-cable, ports: [x.u1, x.u2] }} }}"),
            "bandwidth",
        )
    };
    assert_eq!(cable(100_000), ["error[bandwidth] p.yaml w: x.u1: 100000 bit/s of data, but at most 30720 bit/s fit"]);
    assert_eq!(cable(20_000), NOTHING);
}

#[test]
fn entry_21_protocol_names_belong_to_their_library() {
    let f = Folder::new("21");
    let make = |folder: &str, rest: &str| {
        f.library(folder, rest);
        let part = "format: 1\nkind: component\nid: u\nname: A\nsummary: B\nplaceholder_values: true\nports: { p: { type: uart, level: 3.3V, protocols: [zap] } }\n";
        f.write(&format!("{folder}/components/u.yaml"), part);
    };
    make("a", "protocols: { zap: { help: One } }");
    make("b", "");
    make("c", "libraries: { a: ../a }");
    make("d", "libraries: { c: ../c }");
    // `b` names no library with this name. What was read before it changes nothing.
    let unknown = "error[unknown-protocol] u.p: 'zap' is not a known protocol name. See vocabulary/protocols.yaml. A library can add its own in library.yaml, and a name that starts with x- is free";
    for order in ["one: ./a, two: ./b", "two: ./b, one: ./a"] {
        assert_eq!(f.project(&format!("libraries: {{ {order} }}\ncomponents: {{ u: {{ type: one/u }} }}"), "unknown-protocol"), [unknown], "{order}");
    }
    // `c` names one, and `d` names it through `c`.
    assert_eq!(f.check("d", "unknown-protocol name-clash"), NOTHING);
}

#[test]
fn entry_21_one_protocol_name_with_two_meanings() {
    let f = Folder::new("21b");
    f.library("a", "protocols: { zap: { help: One } }");
    f.library("same", "libraries: { a: ../a }\nprotocols: { zap: { help: One } }");
    f.library("other", "protocols: { zap: { help: Two, pause_ends_message: true }, mavlink: { help: Mine } }");
    f.library("both", "libraries: { a: ../a }\nprotocols: { zap: { help: Two, pause_ends_message: true } }");
    let clash = |at: &str, name: &str, a: &str, b: &str| {
        format!("error[name-clash] {at}: the protocol '{name}' is defined in {a} and in {b}, and not in the same way. Give one of them another name")
    };
    assert_eq!(f.check("same", "name-clash"), NOTHING);
    let vocabulary = clash("other/library.yaml", "mavlink", "test/other", "vocabulary/protocols.yaml");
    assert_eq!(f.check("other", "name-clash"), [vocabulary.as_str()]);
    assert_eq!(f.check("both", "name-clash"), [clash("both/library.yaml", "zap", "test/a", "test/both")]);
    let project =
        |other: &str| f.project(&format!("libraries: {{ one: ./a, two: ./{other} }}\ncomponents: {{ s: {{ type: unknown, has_ports: {{ p: {{ type: can }} }} }} }}"), "name-clash");
    assert_eq!(project("other"), [vocabulary, clash("p.yaml libraries", "zap", "test/a", "test/other")]);
    assert_eq!(project("same"), NOTHING);
}

#[test]
fn entry_22_an_answer_delay_for_the_protocol_in_use() {
    let f = Folder::new("22");
    let port = |facts: &str| {
        let ways = "ways: { m: { kind: model, behaviour: b, modelled: behaviour, checked: not-checked } }\ndefault_way: m";
        f.component("c", &format!("ports: {{ p: {{ type: rs485, baud: 9600, address: 1, {facts} }} }}\n{ways}"), "answer-delay")
    };
    assert_eq!(port("protocol: modbus-rtu"), ["not-checked[answer-delay] c: nobody says how long p needs to answer (answer_delay). It will answer at once, and no real one does"]);
    assert_eq!(
        port("protocol: modbus-rtu, protocols: [modbus-rtu]"),
        ["not-checked[answer-delay] c: nobody says how long p needs to answer (answer_delay). It will answer at once, and no real one does"]
    );
    assert_eq!(port("protocol: modbus-rtu, answer_delay: 5ms"), NOTHING);
}

#[test]
fn p24_the_example_names_the_right_copy() {
    let f = Folder::new("p24");
    f.define("assembly", "arms", "components: { arm: { type: core/ethernet-switch }, m: { type: core/ethernet-switch, count: 2 } }");
    assert_eq!(
        f.project("components: { arm: { type: lib/arms } }\nvariants: { v: { arm/m.way: none } }", "bad-path"),
        ["error[bad-path] p.yaml [v] arm/m.way: 'arm/m' has several copies. Name one, for example arm/m1.way"]
    );
}

#[test]
fn entry_23_words_for_the_people_who_use_it() {
    let f = Folder::new("23");
    let told = f.project("libraries: { lib: ./lib, core: core, far: some/thing@1 }\ncomponents: { s: { type: core/ethernet-switch } }", "library");
    assert_eq!(
        told,
        ["error[library] p.yaml: 'far': write a folder that starts with ./ or ../, or the word core. A published library cannot be read yet, and the name 'this' is reserved"]
    );
    f.library("lib", "libraries: { far: some/thing@1 }");
    assert_eq!(
        f.check("lib", "library"),
        [
            "error[library] lib/library.yaml: 'far': write a folder that starts with ./ or ../, or the word core. A published library cannot be read yet, and the name 'this' is reserved"
        ]
    );
    f.library("lib", "libraries: { core: core }\nimporters: { my-params: { planned: true } }");
    f.define("component", "board", "ports: { p: { type: uart, level: 3.3V } }\npayload: { files: { params: { importer: my-params, help: x } } }");
    f.write("p.parm", "a");
    assert_eq!(
        f.project("components: { a: { type: lib/board, run: { files: { params: ./p.parm } } } }", "settings-file"),
        ["not-checked[settings-file] p.yaml a: 'params' was not read, because no importer can be run yet"]
    );
}

#[test]
fn a_and_an() {
    let f = Folder::new("articles");
    assert_eq!(
        f.component(
            "c",
            "ports: { p: { type: i2c, facing: { yaw: 5m } }, r: { type: rs485, role: source }, u: { type: uart, role: source } }",
            "missing-value bad-value port-role"
        ),
        [
            "error[port-role] c.p: an i2c port needs role: controller or target",
            "error[bad-value] c.p: facing.yaw: '5m' is a length, but an angle is needed",
            "error[missing-value] c.p: an i2c port needs 'level', for example level: 3.3V. If nobody knows it, write unknown: [level]",
            "error[port-role] c.r: an rs485 port has no roles",
            "error[port-role] c.u: a uart port has no roles",
            "error[missing-value] c.u: a uart port needs 'level', for example level: 3.3V. If nobody knows it, write unknown: [level]"
        ]
    );
}

/// Pins on one wire: each one with its facts.
fn on_a_wire(f: &Folder, pins: &[&str]) -> Vec<String> {
    let link = "format: 1\nkind: link\nid: wire\nname: Signal wire\nsummary: B\nplaceholder_values: true\nshape: bus\njoins: [signal]\nwho_sends: first-to-start\nsmallest_delay: 1us\nports_notice_cut: false\nways: { model: { kind: model, behaviour: b, modelled: behaviour, checked: not-checked } }\ndefault_way: model\n";
    f.write("lib/links/wire.yaml", link);
    let (mut parts, mut ports) = (String::new(), Vec::new());
    for (name, facts) in ["a", "b", "c"].iter().zip(pins) {
        parts.push_str(&format!("  {name}: {{ type: unknown, has_ports: {{ p: {{ type: gpio, {facts} }} }} }}\n"));
        ports.push(format!("{name}.p"));
    }
    f.project(&format!("components:\n{parts}links: {{ w: {{ bus: lib/wire, ports: [{}] }} }}", ports.join(", ")), "signal-level")
}

#[test]
fn r3_3_an_input_drives_nothing() {
    let f = Folder::new("r33");
    let check = |pins: &[&str]| on_a_wire(&f, pins);
    let (low, high) = ("role: input, level: 3.3V, accepts_level: [0V, 3.6V]", "role: input, level: 5V, accepts_level: [4V, 5.5V]");
    // Two inputs: nothing puts a voltage on the wire between them, also if nobody knows a level.
    assert_eq!(check(&[low, high]), NOTHING);
    assert_eq!(check(&["role: input, level: 3.3V", "role: input, level: 5V"]), NOTHING);
    assert_eq!(check(&["role: input, unknown: [level]", "role: input, level: 5V"]), NOTHING);
    // The output between them counts for both.
    assert_eq!(check(&["role: output, level: 5V", low, high]), ["error[signal-level] p.yaml w: a.p uses 5V, but b.p accepts 0V to 3.6V"]);
    // An input with a higher level than the output does it no harm.
    assert_eq!(check(&["role: output, level: 3.3V, accepts_level: [0V, 3.6V]", "role: input, level: 5V, accepts_level: [2V, 5.5V]"]), NOTHING);
    // The rule for a pair of voltages asks whether the lower one stands the higher one.
    let pair = |lower: &str, higher: &str| check(&[&format!("role: {lower}, level: 3.3V"), &format!("role: {higher}, level: 5V")]).len();
    assert_eq!((pair("output", "input"), pair("input", "output"), pair("both", "input"), pair("input", "both"), pair("both", "both")), (0, 1, 0, 1, 1));
}

/// Does a quote hold this value? If not, what the checker says about it.
fn in_quote(f: &Folder, value: &str, quote: &str, rest: &str) -> String {
    let unit = value.trim_start_matches(|c: char| !c.is_alphabetic());
    let type_ = match unit {
        "V" | "mV" => "voltage",
        "A" | "mA" => "current",
        "MHz" | "kHz" => "frequency",
        "degC" => "temperature",
        _ => "data-rate",
    };
    let facts = quoted("settings.x", &format!("ports: {{ p: {{ type: rs485 }} }}\nsettings: {{ x: {{ type: {type_}, default: {value} }} }}"), quote);
    let facts = facts.replacen("\" }\n  -", &format!("\"{rest} }}\n  -"), 1);
    let found = f.component("c", &facts, "quote schema yaml evidence weak-evidence");
    let start = format!("error[quote] c: settings.x is {value}, but ");
    found.first().map_or(String::new(), |line| line.strip_prefix(&start).unwrap_or(line).split(". If it follows").next().unwrap_or_default().to_string())
}

#[test]
fn r3_4_numbers_in_a_run_have_one_unit() {
    let f = Folder::new("r34");
    let says = |value: &str, quote: &str| in_quote(&f, value, quote, "");
    assert_eq!(says("3mV", "Supply 3.0 to 3.6 V"), "the quote holds 3.0 V, and that is not 3mV");
    assert_eq!(says("868kHz", "Band 868/915 MHz"), "the quote holds 868 MHz, and that is not 868kHz");
    assert_eq!(says("700mA", "700 800 µA"), "the quote holds 700 µA, and that is not 700mA");
    for between in ["-", " - ", "–", "−", " ... ", "…", "..", ", ", " / ", "~", " ~ ", " and ", " OR ", "±", " (typical) to ", "(typical), ", " to +", ", or "] {
        let quote = format!("Supply 3.0{between}3.6 V");
        assert_eq!(says("3V", &quote), "", "{quote}");
        assert_eq!(says("3mV", &quote), "the quote holds 3.0 V, and that is not 3mV", "{quote}");
    }
    // These are no runs, but the line speaks of volts. So nobody can tell what the other number means.
    let other = "not-checked[weak-evidence] c: settings.x: the quote holds 3.0, and this number has no unit of voltage, but other numbers there have one. A person must judge what it means";
    for between in ["; ", ": ", " into ", " x ", " (at 25) to ", " (a) (b) to ", " + ", ". "] {
        let quote = format!("Supply 3.0{between}3.6 V");
        assert_eq!(says("3mV", &quote), other, "{quote}");
        assert_eq!(says("3V", &quote), other, "{quote}");
    }
    // A number keeps its own unit.
    assert_eq!(says("500V", "500 mV to 3 V"), "the quote holds 500 mV, and that is not 500V");
    assert_eq!(says("500mV", "500 mV to 3 V"), "");
    assert_eq!(says("20mA", "-5 to +20 mA"), "");
    assert_eq!(says("5A", "-5 to +20 mA"), "the quote holds 5 mA, and that is not 5A");
    assert_eq!(says("57.6bit/s", "57.6(default), 115.2 kbps"), "the quote holds 57.6 kbps, and that is not 57.6bit/s");
}

#[test]
fn r3_4_a_line_that_speaks_of_the_quantity() {
    let f = Folder::new("r34b");
    let says = |value: &str, quote: &str| in_quote(&f, value, quote, "");
    assert_eq!(says("5mV", "+5 V±5%"), "the quote holds 5 V, and that is not 5mV");
    let unclear = |shown: &str, quantity: &str| {
        format!(
            "not-checked[weak-evidence] c: settings.x: the quote holds {shown}, and this number has no unit of {quantity}, but other numbers there have one. A person must judge what it means"
        )
    };
    assert_eq!(says("5mV", "3 V, 5 A"), unclear("5 A", "voltage"));
    assert_eq!(says("9600bit/s", "2.4kbps 9600 8N1"), "");
    assert_eq!(says("38400bit/s", "38400 Hz"), "");
    // What a slash says does not hide the unit, but a unit below the slash makes another unit.
    assert_eq!(says("500A", "Limit 500 mA/port"), "the quote holds 500 mA, and that is not 500A");
    for slew in ["Slew 5 V/us", "Slew 5 V/µs", "Slew 5 V/μs"] {
        assert_eq!(says("5mV", slew), "", "{slew}");
    }
    // Each line stands alone. The first one has its unit in the text, and the second one speaks of bits.
    let also = ", also: [{ line: 2, quote: \"Up to 1 Mbit/s\" }]";
    assert_eq!(in_quote(&f, "460000bit/s", "Baud in kbit/s: 460", also), "");
    assert_eq!(in_quote(&f, "460000bit/s", "Baud 460, up to 1 Mbit/s", ""), unclear("460", "data-rate"));
}

#[test]
fn r3_4_the_rules_for_derived_values_read_in_the_same_way() {
    let f = Folder::new("r34c");
    let by = |rule: &str, value: &str, quote: &str| in_quote(&f, value, quote, &format!(", how: derived, by: {rule}, why: w"));
    let range = |value: &str, quote: &str| by("range", value, quote).is_empty();
    let unit = |value: &str, quote: &str| by("unit", value, quote).is_empty();
    assert!(range("3V", "3 to 5 V") && !range("3mV", "3 to 5 V"));
    // One remark, if nobody can tell what the number means.
    let unclear = |shown: &str, quantity: &str| {
        format!(
            "not-checked[weak-evidence] c: settings.x: the quote holds {shown}, and this number has no unit of {quantity}, but other numbers there have one. A person must judge what it means"
        )
    };
    for (rule, value, quote, shown, quantity) in [
        ("range", "26V", "24 ±2; 5 V", "24", "voltage"),
        ("range", "26mV", "24 ±2; 5 V", "24", "voltage"),
        ("range", "80mA", "typ. 80, max. 120 mA", "80", "current"),
        ("unit", "80mA", "typ. 80, max. 120 mA", "80", "current"),
        ("list", "80mA", "typ. 80, max. 120 mA", "80", "current"),
    ] {
        assert_eq!(by(rule, value, quote), unclear(shown, quantity), "{rule}, {value}, {quote}");
    }
    // The number with a unit is clear, and it is another amount. That is an error, whatever the other numbers mean.
    for rule in ["range", "unit", "list"] {
        let found = by(rule, "5mV", "5 x 3 V; 5 V");
        assert!(found.contains(&format!("by {rule}: ")) && !found.contains("not-checked"), "{found}");
    }
    assert!(unit("3000mV", "3 to 5 V") && !unit("3mV", "3 to 5 V"));
    // The limits of a setting, too.
    let facts = |max: &str| {
        let facts = format!("ports: {{ p: {{ type: rs485 }} }}\nsettings: {{ x: {{ type: voltage, default: 3V, max: {max} }} }}");
        f.component("m", &quoted("settings.x", &facts, "3 to 5 V, 9 x 9 V"), "weak-evidence")
    };
    assert_eq!(facts("5V"), NOTHING);
    assert_eq!(facts("5mV"), ["not-checked[weak-evidence] m: settings.x: the limit or choice 5 is not in its quotes: the quote holds 5 V, and that is not 5mV"]);
    assert_eq!(facts("9V"), NOTHING);
    let f2 = "ports: { p: { type: rs485 } }\nsettings: { x: { type: length, default: 2mm, max: 5mm } }";
    let unclear_limit = "the limit or choice 5 is not clear in its quotes: the quote holds 5, and this number has no unit of length, but other numbers there have one. A person must judge what it means";
    assert_eq!(f.component("l", &quoted("settings.x", f2, "5 x 2 mm"), "weak-evidence quote"), [format!("not-checked[weak-evidence] l: settings.x: {unclear_limit}")]);
    // A second entry can make clear what the first one leaves open.
    let two = |second: &str| {
        let facts = "ports: { p: { type: rs485 } }\nsettings: { x: { type: current, default: 80mA } }";
        let entry = format!("  - {{ for: settings.x, source: s, line: 2, quote: \"{second}\" }}\n");
        let text = quoted("settings.x", facts, "typ. 80, max. 120 mA").replace("  - { for: ports.p", &format!("{entry}  - {{ for: ports.p"));
        f.component("t", &text, "weak-evidence quote")
    };
    assert_eq!(two("80 mA"), NOTHING);
    assert_eq!(two("80 & 120 mA"), [unclear("80", "current").replace(" c: ", " t: ")]);
}

#[test]
fn r3_5_a_large_x_in_a_hexadecimal_number() {
    let f = Folder::new("r35");
    let address = |value: u32| {
        f.component("c", &quoted("ports.p.address", &format!("ports: {{ p: {{ type: i2c, level: 3.3V, role: target, address: {value} }} }}"), "Address 0X68"), "quote")
    };
    assert_eq!(address(104), NOTHING);
    assert_eq!(address(68), ["error[quote] c: ports.p.address is 68, but the quote does not hold 68. If it follows from the quote, write 'how: derived', 'by' and 'why'"]);
}

#[test]
fn r3_6_an_assembly_has_no_direction() {
    let f = Folder::new("r36");
    f.define("assembly", "box", "components: { sw: { type: core/ethernet-switch } }");
    assert_eq!(
        f.project("components: { b: { type: lib/box, facing: { yaw: 90deg } } }", "wrong-kind"),
        ["error[wrong-kind] p.yaml b: 'facing' has no meaning on an assembly. Use its settings, or 'set'"]
    );
}

#[test]
fn r3_7_two_definitions_of_a_protocol_that_mean_the_same() {
    let f = Folder::new("r37");
    f.library("a", "protocols: { zap: { help: One, also_called: [z, zz] } }");
    f.library("same", "protocols: { zap: { help: Another text, also_called: [zz, z] } }");
    f.library("name", "protocols: { zap: { help: One, also_called: [z] } }");
    f.library("pause", "protocols: { zap: { help: One, also_called: [z, zz], pause_ends_message: true } }");
    let project = |other: &str| {
        f.project(&format!("libraries: {{ one: ./a, two: ./{other} }}\ncomponents: {{ s: {{ type: unknown, has_ports: {{ p: {{ type: can }} }} }} }}"), "name-clash").len()
    };
    assert_eq!((project("same"), project("name"), project("pause")), (0, 1, 1));
}

#[test]
fn r3_7_names_that_already_mean_something() {
    let f = Folder::new("r37b");
    f.library("a", "protocols: { modbus: { help: Mine }, nmea-0183: { help: Mine } }");
    assert_eq!(
        f.check("a", "name-clash"),
        [
            "error[name-clash] a/library.yaml: the protocol 'modbus' cannot be defined in test/a, because it can mean modbus-rtu or modbus-tcp. Give it another name",
            "error[name-clash] a/library.yaml: the protocol 'nmea-0183' cannot be defined in test/a, because it is another name of 'nmea'. Give it another name",
        ]
    );
}

#[test]
fn r3_8_every_port_that_an_assembly_hands_on_exists() {
    let f = Folder::new("r38");
    f.define("component", "sw", "ports: { p: { type: can, bitrate: 500000, count: 2 }, q: { type: can, bitrate: 500000 } }");
    f.define("component", "ver", "ports: { p: { type: can, bitrate: 500000 } }\nversions: { a: { help: A, ports: { x: { type: can, bitrate: 500000 } } }, b: { help: B } }");
    f.define("assembly", "good", "ports: { a: s.p1, b: s2.q, c: v.x, d: u.k }\ncomponents: { s: { type: this/sw, count: 2 }, v: { type: this/ver, version: a }, u: { type: unknown, has_ports: { k: { type: can, bitrate: 500000 } } } }");
    let rules = "unknown-port unknown-component";
    assert_eq!(f.check("lib/assemblies/good.yaml", rules), NOTHING);
    let wrong = [
        "error[unknown-component] bad ports.a: there is no component 'gone'",
        // One line, not one for each of the three copies.
        "error[unknown-port] bad ports.b: s1 has no port 'p3'. It has: p1, p2, q",
        "error[unknown-component] bad ports.c: there is no component 's4'",
        "error[unknown-port] bad ports.d: v has no port 'x'. It has: p",
        "error[unknown-port] bad ports.e: g is an assembly, and it has no port 'z'. It has: a, b, c, d",
        "error[unknown-component] bad ports.f: there is no component 'g/z'",
        "error[unknown-port] bad ports.g: g/s1 has no port 'p'. It has: p1, p2, q",
    ];
    f.define(
        "assembly",
        "bad",
        "ports: { a: gone.p, b: s.p3, c: s4.p1, d: v.x, e: g.z, f: g/z.p, g: g/s1.p, ok: g.a, ok2: g/s2.p2 }\ncomponents: { s: { type: this/sw, count: 3 }, v: { type: this/ver, version: b }, g: { type: this/good } }",
    );
    assert_eq!(f.check("lib/assemblies/bad.yaml", rules), wrong);
    // Ports made from free pins are there too, and take the place of a port with the same name.
    f.define("component", "pool", "pin_pool: { pins: 20, level: 3.3V, types: { uart: 9 } }\nports: { q: { type: can, bitrate: 500000, count: 3 } }");
    let made = "components: { s: { type: this/pool, has_ports: { u: { type: uart, count: 2 }, q: { type: uart } } } }\nports: { a: s.u2, b: s.u3, c: s.q, d: s.q1 }";
    f.define("assembly", "made", made);
    assert_eq!(
        f.check("lib/assemblies/made.yaml", rules),
        ["error[unknown-port] made ports.b: s has no port 'u3'. It has: q, u1, u2", "error[unknown-port] made ports.d: s has no port 'q1'. It has: q, u1, u2"]
    );
    f.define("assembly", "made", "components: { s: { type: this/sw } }");
    // Also if the project uses none of these ports, or nothing of this library but another part.
    assert_eq!(f.project("components: { b: { type: lib/bad } }", rules), wrong);
    assert_eq!(f.project("components: { b: { type: lib/sw } }", rules), wrong);
}

#[test]
fn r3_9_the_message_names_the_limit_that_is_there() {
    let f = Folder::new("r39");
    let check =
        |limits: &str, value: &str| f.component("c", &format!("ports: {{ p: {{ type: can }} }}\nsettings: {{ x: {{ type: whole, {limits}, default: {value} }} }}"), "bad-value");
    assert_eq!(check("min: 1", "0"), ["error[bad-value] c: settings.x: default 0 is below the lowest allowed value 1"]);
    assert_eq!(check("max: 5", "9"), ["error[bad-value] c: settings.x: default 9 is above the highest allowed value 5"]);
    assert_eq!(check("min: 1, max: 5", "9"), ["error[bad-value] c: settings.x: default 9 is outside 1 to 5"]);
    let f = Folder::new("r39b");
    let switches = "components: { a: { type: core/ethernet-switch }, b: { type: core/ethernet-switch } }";
    let loss = |value: &str| f.project(&format!("{switches}\nlinks: {{ w: {{ cable: core/ethernet-cable, ports: [a.p1, b.p1], loss: \"{value}\" }} }}"), "bad-value");
    assert_eq!(loss("100%"), NOTHING);
    assert_eq!(loss("101%"), ["error[bad-value] p.yaml w: loss: 101% is above the highest allowed value 100%"]);
}

#[test]
fn r3_10_a_part_with_a_count_behind_a_port_of_an_assembly() {
    let f = Folder::new("r310");
    f.define("component", "sw", "ports: { p: { type: 100base-tx }, c: { type: can, bitrate: 500000 } }");
    f.define("assembly", "box", "components: { u: { type: this/sw, count: 2 } }\nports: { p: u.p, c: u.c }");
    let project = |link: &str, rules: &str| f.project(&format!("components: {{ a: {{ type: lib/box }}, s: {{ type: lib/sw }} }}\nlinks: {{ l: {{ {link} }} }}"), rules);
    assert_eq!(
        project("cable: core/ethernet-cable, ports: [a.p, s.p]", "unknown-port"),
        ["error[unknown-port] p.yaml l: a/u has several copies. A cable needs one, for example a/u1.p"]
    );
    // A bus joins them all.
    assert_eq!(
        project("bus: core/can-bus, ports: [a.c, s.c]", "unknown-port termination"),
        ["not-checked[termination] p.yaml l: nobody says whether a/u1.c, a/u2.c, s.c has a terminator"]
    );
}
