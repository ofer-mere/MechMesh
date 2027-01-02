//! What a checked project hands to the engine: the facts of ports, links, lists and registers, in the form of a run.
//!
//! Every project here stands as text beside the test that uses it. The source is the documentation of `System` and its parts in `mm-contract`.

use mm_check::actions::{Actions, OnKind};
use mm_check::system::Checked;
use mm_check::{Checker, Places, Prepared, resolve};
use mm_contract::*;
use mm_types::{BitRate, Count, ExactDecimal, Time};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const HEAD: &str = "format: 1\nkind: project\nname: p\nlibraries: { lib: core }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";

/// The library of these tests. All of it is made up.
const LIBRARY: [(&str, &str); 17] = [
    (
        "library.yaml",
        "format: 1\nkind: library\nname: mechmesh/core\nversion: 0.1.0\nlicense: Apache-2.0
behaviours: { own: { builtin: true }, stand-in: { builtin: true }, path-from-file: { builtin: true }, later: { planned: true }, started: { launch: python3 x.py } }",
    ),
    (
        "components/host.yaml",
        "ports: { e: { type: 100base-tx }, c: { type: can, bitrate: 500000 }, q: { type: i2c, level: 3.3V, role: controller, clock: 400kHz }, s: { type: uart, level: 3.3V, baud: 9600, parity: even },
  a: { type: gpio, level: 3.3V, role: both }, b: { type: gpio, level: 3.3V, role: both, pull: up } }
default_way: list
ways: { list: { kind: model, behaviour: stand-in, modelled: traffic, checked: not-checked }, own: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
    ("components/socket.yaml", "ports: { e: { type: 1000base-t, send_queue: 9000B, mac: \"02:00:00:00:00:0a\" }, x: { type: ethernet } }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }"),
    ("components/node.yaml", "ports: { c: { type: can, bitrate: 500000, send_queue: 64B }, halt: { type: gpio, level: 3.3V, role: input, pull: down, stops_at: low } }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }"),
    (
        "components/chip.yaml",
        "ports: { q: { type: i2c, level: 3.3V, role: target, address: 0x40, max_clock: 400kHz, answer_delay: 2us } }
settings: { heat: { type: temperature, default: 5degC } }
registers:
  over: [q]
  style: chip
  byte_order: high-byte-first
  reads: one
  unmapped: zero
  bytes_per_address: 2
  map:
    id: { address: 0xFE, access: read, reset: 513 }
    warm: { address: 1, size: 2, access: read-write, signed: true, scale: 0.01, from: settings.heat }
    count: { address: 4, access: write, from: code }
default_way: model
ways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
    ("components/servo.yaml", "ports: { in: { type: pwm, level: 3.3V, role: input }, out: { type: pwm, level: 3.3V, role: output } }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }"),
    ("components/cart.yaml", "ports: {}\npayload: { files: { path: { needed_by: [model], help: x } } }\ndefault_way: model\nways: { model: { kind: model, behaviour: path-from-file, modelled: behaviour, checked: not-checked, moves: one-body } }"),
    (
        "components/talker.yaml",
        "ports: { c: { type: can, bitrate: 500000 }, c2: { type: can, bitrate: 500000 } }
settings: { group: { type: whole, default: 1, min: 0, max: 9, must_match_on: [any-can] }, pace: { type: choice, choices: [slow, quick], default: slow, help: How fast it goes }, id: { type: whole, default: 3, fixed_in_run: true } }
faults: { silent: { help: It says nothing } }
default_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
    ("components/foreign.yaml", "ports: { c: { type: can, bitrate: 500000 } }\ndefault_way: model\nways: { model: { kind: model, behaviour: started, modelled: behaviour, checked: not-checked } }"),
    ("components/future.yaml", "ports: { c: { type: can, bitrate: 500000 } }\ndefault_way: model\nways: { model: { kind: model, behaviour: later, modelled: behaviour, checked: not-checked } }"),
    (
        "assemblies/rover.yaml",
        "settings: { route: { type: file, help: x } }
bodies: { frame: { motion: { by: legs }, mass: 2kg }, mast: { motion: fixed, attached_to: frame, at: [0m, 1mm, 2.5m], facing: { yaw: 90deg, pitch: 1rad } } }
components: { legs: { type: this/cart, run: { files: { path: $(route) } } }, brain: { type: this/node } }",
    ),
    (
        "links/cord.yaml",
        "shape: cable\njoins: [ethernet]\nconditions: { delay: { help: x }, loss: { help: x, default: 1% }, rate_limit: { help: x } }\nsmallest_delay: 1us\nports_notice_cut: true
break_test: { slow: { set: delay, to: 10ms }, shows: delivered }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
    (
        "links/trunk.yaml",
        "shape: bus\njoins: [can]\nwho_sends: lowest-identifier\nsends_again: true\nfaults: { disturbed: { type: ratio, help: x } }\nsmallest_delay: 2us\nports_notice_cut: false
break_test: { slow: { set: disturbed, to: 5% }, shows: delivered }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
    ("links/supply.yaml", "shape: bus\njoins: [power]\nsimulated: false"),
    ("links/plan.yaml", "shape: bus\njoins: [i2c]\nsimulated: false"),
    (
        "links/rail.yaml",
        "shape: bus\njoins: [i2c]\nwho_sends: controller-asks\nsmallest_delay: 1us\nports_notice_cut: false
break_test: { slow: { each_port: answer_delay, to: 5ms }, shows: delivered }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
    (
        "links/wire.yaml",
        "shape: cable\njoins: [signal]\nconditions: { delay: { help: x } }\noutputs: { changes: { type: whole, help: x } }\nsmallest_delay: 1us\nports_notice_cut: false
break_test: { shows: changes, rises: at-cut-and-repair }\ndefault_way: model\nways: { model: { kind: model, behaviour: own, modelled: behaviour, checked: not-checked } }",
    ),
];

/// A new folder with the library and this project.
fn folder(project: &str, files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let top = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("system-for-a-run-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = fs::remove_dir_all(&top);
    for (path, text) in LIBRARY {
        let file = top.join("core").join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let id = file.file_stem().unwrap().to_str().unwrap();
        let kind = [("components", "component"), ("assemblies", "assembly"), ("links", "link")].into_iter().find(|(folder, _)| path.starts_with(folder));
        let head = kind.map_or_else(String::new, |(_, kind)| format!("format: 1\nkind: {kind}\nid: {id}\nname: {id}\nsummary: Made up for a test\nplaceholder_values: true\n"));
        fs::write(file, head + text).unwrap();
    }
    fs::create_dir_all(top.join("p")).unwrap();
    fs::write(top.join("p/project.yaml"), format!("{HEAD}{project}")).unwrap();
    for (name, text) in files {
        fs::write(top.join("p").join(name), text).unwrap();
    }
    resolve(&top)
}

fn try_with(project: &str, files: &[(&str, &str)], scenario: Option<&str>, end: Option<Time>) -> Result<Prepared, Vec<String>> {
    ask(project, files, |checker, checked| checker.prepared(checked, scenario, end))
}

/// Checks the project and asks the checker something about it.
fn ask<T>(project: &str, files: &[(&str, &str)], question: impl FnOnce(&mut Checker, &Checked) -> T) -> T {
    let top = folder(project, files);
    let mut checker = Checker::new(Places { root: top.join("p"), core: top.join("core"), sources: None });
    let checked = checker.system(&top.join("p")).unwrap();
    let errors: Vec<String> = checked.report.errors().map(|finding| finding.to_string()).collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let made = question(&mut checker, &checked);
    fs::remove_dir_all(top).unwrap();
    made
}

fn with(project: &str) -> Prepared {
    try_with(project, &[], None, Some(s(1))).unwrap()
}

fn s(s: u64) -> Time {
    Time::new(s * 1_000_000_000).unwrap()
}

fn dec(text: &str) -> Value {
    Value::Decimal(ExactDecimal::parse(text).unwrap())
}

fn whole(n: i64) -> Value {
    Value::try_from(n).unwrap()
}

fn name(text: &str) -> PortName {
    let (part, port) = text.rsplit_once('.').unwrap();
    PortName::new(part, port).unwrap()
}

fn line(p: &Prepared, port: &str) -> Option<Line> {
    p.system.port(&name(port)).unwrap().line.clone()
}

fn ethernet(p: &Prepared, port: &str) -> EthernetLine {
    let Some(Line::Ethernet(line)) = line(p, port) else { panic!("{port} is no socket") };
    line
}

fn rate(n: u64) -> BitRate {
    BitRate::new(n).unwrap()
}

// ---- the waiting line of a socket -------------------------------------------------------------------------------------------------------

#[test]
fn the_queue_of_the_project_counts_first() {
    let p = with("components: { a: { type: lib/socket, ports: { e: { send_queue: 3kB } } } }");
    assert_eq!(ethernet(&p, "a.e").queue_bytes, Some(Count::from(3000u32)));
}

#[test]
fn then_the_queue_of_the_definition() {
    let p = with("components: { a: { type: lib/socket } }");
    assert_eq!(ethernet(&p, "a.e").queue_bytes, Some(Count::from(9000u32)));
}

#[test]
fn a_queue_that_nobody_gives_has_no_limit() {
    let p = with("components: { a: { type: lib/host } }");
    assert_eq!(ethernet(&p, "a.e").queue_bytes, None);
}

// ---- the facts of ports -----------------------------------------------------------------------------------------------------------------

/// No number is made up for a missing one, and the user hears it once for all ports of parts that run.
#[test]
fn a_queue_without_a_limit_is_told() {
    let told = |components: &str| {
        let p = with(&format!("components: {{ {components} }}\nlinks: {{ l: {{ cable: lib/cord, ports: [a.e, b.e] }} }}"));
        p.notes.into_iter().filter(|note| note.contains("send_queue")).collect::<Vec<_>>()
    };
    let notes = told("a: { type: lib/host, way: own }, b: { type: lib/host, way: own }");
    assert!(notes.len() == 1 && notes[0].contains("at a.e, b.e (send_queue), so there is no limit"), "{notes:?}");
    // One that says it, one that is silent and sends nothing, and one on no link
    let notes = told("a: { type: lib/host, way: own }, b: { type: lib/host, way: none }, c: { type: lib/host, way: own }");
    assert!(notes.len() == 1 && notes[0].contains("at a.e (send_queue)"), "{notes:?}");
    assert_eq!(told("a: { type: lib/host, way: own, ports: { e: { send_queue: 3kB } } }, b: { type: lib/host, way: none }"), [""; 0]);
}

/// Nothing that a project says is left out without a word.
#[test]
fn what_no_part_can_ask_the_world_is_told() {
    let of = |world: &str| {
        let top = folder("components: { m: { type: lib/node } }", &[]);
        let file = top.join("p/project.yaml");
        fs::write(&file, fs::read_to_string(&file).unwrap().replace("seed: 1", &format!("seed: 1{world}"))).unwrap();
        let mut checker = Checker::new(Places { root: top.join("p"), core: top.join("core"), sources: None });
        let checked = checker.system(&top.join("p")).unwrap();
        assert!(checked.system.is_some(), "{world}: {:?}", checked.report.errors().map(ToString::to_string).collect::<Vec<_>>());
        let notes = checker.prepared(&checked, None, Some(s(1))).unwrap().notes;
        fs::remove_dir_all(top).unwrap();
        notes.into_iter().filter(|note| note.contains("world")).collect::<Vec<_>>()
    };
    assert_eq!(of(", radio_region: EU"), [""; 0]);
    let notes = of(", temperature: 20degC, wind: [1m/s, 0m/s, 0m/s]");
    assert!(notes.len() == 1 && notes[0].contains("its temperature, wind yet"), "{notes:?}");
}

#[test]
fn a_socket_has_a_speed_an_address_and_a_name_of_its_own() {
    let p = with(
        "components: { a: { type: lib/host, ports: { e: { address: 10.0.0.2/24, gateway: 10.0.0.1 } } }, b: { type: lib/host, ports: { e: { speed: 10Mbit/s, address: 10.0.0.3 } } },
  d: { type: lib/socket, ports: { x: { speed: 10Mbit/s, address: \"fd00::1/64\" } } }, slow: { type: lib/socket } }",
    );
    let (a, b) = (ethernet(&p, "a.e"), ethernet(&p, "b.e"));
    assert_eq!((a.rate, b.rate), (rate(100_000_000), rate(10_000_000)));
    assert_eq!((a.address.as_deref(), a.prefix, a.gateway.as_deref()), (Some("10.0.0.2"), Some(24), Some("10.0.0.1")));
    assert_eq!((b.address.as_deref(), b.prefix, b.gateway), (Some("10.0.0.3"), None, None), "it does not say the size of its network");
    let six = ethernet(&p, "d.x");
    assert_eq!((six.address.as_deref(), six.prefix), (Some("fd00::1"), None));
    // 02 and the first five bytes of the SHA-256 of the full name, here from `printf a.e | sha256sum`
    assert_eq!((a.mac.as_str(), b.mac.as_str()), ("02:fd:ac:86:d2:46", "02:39:c8:65:68:37"));
    assert_eq!(ethernet(&p, "d.e").mac, "02:00:00:00:00:0a", "what somebody wrote stays");
    assert_eq!(line(&p, "slow.x"), None, "nobody knows its speed, and no cable is at it");
}

#[test]
fn a_cable_at_a_socket_without_a_speed_is_refused() {
    let why =
        try_with("components: { a: { type: lib/socket }, b: { type: lib/socket } }\nlinks: { l: { cable: lib/cord, ports: [a.x, b.e] } }", &[], None, Some(s(1))).unwrap_err();
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(why[0].starts_with("a.x: nobody knows how fast this socket is"), "{why:?}");
}

#[test]
fn ports_of_other_kinds() {
    let p = with("components: { h: { type: lib/host, stand_in: { lamp: { port: a, every: 1s, level: high } } }, m: { type: lib/node }, c: { type: lib/chip } }");
    let Some(Line::Can(can)) = line(&p, "m.c") else { panic!() };
    assert_eq!((can.bitrate, can.longest_queue), (rate(500_000), Count::from(4u32)), "64 bytes are 4 frames");
    let Some(Line::Can(can)) = line(&p, "h.c") else { panic!() };
    assert_eq!(can.longest_queue, Count::from(14u32), "nobody says it");
    let Some(Line::I2c(asks)) = line(&p, "h.q") else { panic!() };
    assert_eq!((asks.role, asks.clock, asks.address), (BusRole::Controller, Some(rate(400_000)), None), "a port without a link needs its clock too");
    let Some(Line::I2c(answers)) = line(&p, "c.q") else { panic!() };
    assert_eq!((answers.role, answers.clock, answers.address, answers.answer_delay_ns), (BusRole::Target, None, Some(0x40), Count::from(2000u32)));
    let pin = |port: &str| if let Some(Line::Signal(line)) = line(&p, port) { (line.role, line.pull, line.stops_at) } else { panic!("{port}") };
    assert_eq!(pin("h.a"), (PinRole::Output, None, None), "its list sets a level there");
    assert_eq!(pin("h.b"), (PinRole::Input, Some(Pull::Up), None), "its list says nothing about it");
    assert_eq!(pin("m.halt"), (PinRole::Input, Some(Pull::Down), Some(StopsAt::Low)));
    let Some(Line::Serial(serial)) = line(&p, "h.s") else { panic!() };
    assert_eq!((serial.baud().get(), serial.data_bits(), serial.parity(), serial.half_stop_bits()), (9600, 8, Parity::Even, 2));
}

// ---- what is loaded ---------------------------------------------------------------------------------------------------------------------

#[test]
fn the_list_of_a_stand_in_names_an_address_and_not_a_part() {
    let p = with(
        "components:
  a: { type: lib/host, stand_in: { one: { port: e, every: 10ms, from: 5ms, ethernet: { to: b.e, type: 0x88B5, data: \"01 02\" } } } }
  b: { type: lib/socket }
  c: { type: lib/host, stand_in: { one: { port: e, every: 10ms, ethernet: { to: a.e, type: 0x88B5, data: \"01\" } } } }
links: { l: { cable: lib/cord, ports: [a.e, b.e] } }",
    );
    let frame = |part: usize| {
        let Some(Payload::StandIn { entries }) = &p.system.parts[part].payload else { panic!() };
        let StandInDoes::Ethernet { frame } = &entries["one"].does else { panic!() };
        frame.clone()
    };
    assert_eq!(frame(2).data[..6], frame(0).data[6..12], "an address that was made from the name of the port");
    let frame = frame(0);
    assert_eq!(frame.data[..6], [2, 0, 0, 0, 0, 0x0a], "the address of b.e");
    assert_eq!(frame.data[6..12], [2, 0xfd, 0xac, 0x86, 0xd2, 0x46], "its own");
    assert!(p.system.parts[1].payload.is_none());
}

#[test]
fn registers_as_the_definition_writes_them() {
    let p = with("components: { c: { type: lib/chip } }");
    let Some(Payload::Registers(r)) = &p.system.parts[0].payload else { panic!() };
    assert_eq!(
        (r.over.as_slice(), r.byte_order, r.reads, r.writes, r.bytes_per_address, r.unmapped),
        (["q".to_string()].as_slice(), ByteOrder::HighByteFirst, Step::One, Step::Next, 2, Unmapped::Zero)
    );
    let mut id = Register::new(0xFE, 1, Access::Read);
    id.reset = Some(Count::from(513u32));
    let mut warm = Register::new(1, 2, Access::ReadWrite);
    (warm.signed, warm.scale, warm.from) = (true, Some(ExactDecimal::parse("0.01").unwrap()), Some(ValueFrom::Setting("heat".into())));
    let mut count = Register::new(4, 1, Access::Write);
    count.from = Some(ValueFrom::Code);
    assert_eq!(r.map, [("count".to_string(), count), ("id".to_string(), id), ("warm".to_string(), warm)].into());
}

// ---- links ------------------------------------------------------------------------------------------------------------------------------

const LINKS: &str =
    "components: { a: { type: lib/host }, b: { type: lib/host }, m: { type: lib/node }, c2: { type: lib/chip, ports: { q: { address: 0x41 } } }, c1: { type: lib/chip } }
links:
  w: { cable: lib/wire, ports: [a.a, m.halt] }
  e: { cable: lib/cord, ports: [a.e, b.e], delay: 1ms }
  c: { bus: lib/trunk, ports: [a.c, m.c] }
  q: { bus: lib/rail, ports: [c2.q, a.q, c1.q] }
";

#[test]
fn a_link_says_how_it_can_be_broken() {
    let p = with(LINKS);
    let names: Vec<&str> = p.system.links.iter().map(|link| link.name.as_str()).collect();
    assert_eq!(names, ["c", "e", "q", "w"]);
    let [c, e, q, w] = &p.system.links[..] else { panic!() };
    let slow = |link: &LinkSpec| link.break_test.as_ref().unwrap().slow.clone();
    assert_eq!(slow(c), Some(Slow::Set { key: "disturbed".into(), to: dec("0.05"), written: "5%".into() }));
    assert_eq!(slow(e), Some(Slow::Set { key: "delay".into(), to: whole(10_000_000), written: "10ms".into() }));
    // The port that asks never answers, so it cannot be slow with an answer
    assert_eq!(slow(q), Some(Slow::EachPort { key: "answer_delay".into(), to: whole(5_000_000), written: "5ms".into(), ports: vec![name("c1.q"), name("c2.q")] }));
    assert_eq!(slow(w), None);
    let shows = |link: &LinkSpec| link.break_test.as_ref().map(|test| (test.shows.clone(), test.rises)).unwrap();
    assert_eq!(shows(w), ("changes".into(), Rises::AtCutAndRepair));
    assert_eq!(shows(e), ("delivered".into(), Rises::WhileWorking));
    assert_eq!([c, e, q, w].map(|link| link.sends_again), [true, false, false, false]);
    assert_eq!((c.smallest_delay_ns, e.smallest_delay_ns), (Count::from(2000u32), Count::from(1000u32)));
    assert_eq!(e.conditions, [("delay".to_string(), whole(1_000_000)), ("loss".to_string(), dec("0.01"))].into(), "the usual loss comes from the definition");
}

#[test]
fn the_beginning_of_links_and_ports() {
    let p = with(LINKS);
    let of = |on: Target| p.present.values.iter().filter(|(target, _)| *target == on).map(|(_, value)| value.clone()).collect::<Vec<_>>();
    let link = |link: &str, key: &str| Target::Link { link: link.into(), key: key.into(), from: None };
    let port = |port: &str, key: &str| Target::Port { port: name(port), key: key.into() };
    assert_eq!(of(link("e", "loss")), [dec("0.01")]);
    assert_eq!(of(link("e", "rate_limit")), [dec("100000000")], "without a limit the slower socket is the limit, and never 0");
    assert_eq!(of(link("c", "disturbed")), [dec("0")]);
    assert_eq!(of(port("c1.q", "answer_delay")), [whole(2000)]);
    assert_eq!(of(port("a.q", "answer_delay")), []);
    assert_eq!(of(port("a.e", "mac")), [], "fixed in a run");
    assert_eq!(of(Target::Setting { part: "c1".into(), key: "heat".into() }), [dec("5")]);
    for (n, (target, _)) in p.present.values.iter().enumerate() {
        assert!(!p.present.values[..n].iter().any(|(other, _)| other == target), "twice: {target:?}");
    }
}

// ---- wires on which nobody runs ---------------------------------------------------------------------------------------------------------

#[test]
fn a_wire_that_is_not_built_and_on_which_nobody_runs_is_left_out() {
    let ends = "x: { type: lib/servo, way: none }, z: { type: unknown, has_ports: { in: { type: pwm, level: 3.3V, role: input } } }";
    let p = with(&format!("components: {{ {ends}, m: {{ type: lib/node }} }}\nlinks: {{ w: {{ cable: lib/wire, ports: [x.out, z.in] }} }}"));
    assert_eq!(p.system.links, []);
    assert!(p.system.parts.iter().all(|part| part.ports.values().all(|port| !port.connected)), "no link of the run ends there");
    assert_eq!(p.notes.iter().filter(|note| *note == "w: no part on it runs, so nothing travels on it").count(), 1, "{:?}", p.notes);
    // A level is built, so a wire of that kind stays, whoever is at it
    let p = with("components: { x: { type: lib/host, way: none }, z: { type: lib/node, way: none } }\nlinks: { w: { cable: lib/wire, ports: [x.a, z.halt] } }");
    assert_eq!(p.system.links.len(), 1);
    assert!(p.system.port(&name("z.halt")).unwrap().connected);
}

/// A part without power runs: somebody can switch it on. So the checker refuses its wire, and no run begins.
#[test]
fn a_part_without_power_counts_as_running() {
    let top = folder("components: { x: { type: lib/servo, powered: false }, z: { type: lib/servo, way: none } }\nlinks: { w: { cable: lib/wire, ports: [x.out, z.in] } }", &[]);
    let mut checker = Checker::new(Places { root: top.join("p"), core: top.join("core"), sources: None });
    let checked = checker.system(&top.join("p")).unwrap();
    assert!(checked.system.is_none() && checked.report.errors().any(|finding| finding.rule == "cannot-run-yet"));
    assert!(checker.prepared(&checked, None, Some(s(1))).unwrap_err()[0].contains("has errors"));
    fs::remove_dir_all(top).unwrap();
}

/// Power, a wire that the checker alone uses, a wire on which nobody runs, a real bus, and a port on no link.
const WIRES: &str = "components:
  battery: { type: unknown, has_ports: { p: { type: power-dc, role: source, voltage: [5V, 5V], current: 5A } } }
  m: { type: lib/node }
  h: { type: lib/talker }
  load: { type: unknown, has_ports: { p: { type: power-dc, role: sink, voltage: [4V, 6V], current: 1A } } }
  x: { type: lib/servo, way: none }
  z: { type: lib/servo, way: none }
  a: { type: unknown, has_ports: { q: { type: i2c, level: 3.3V, role: controller, clock: 100kHz } } }
  b: { type: unknown, has_ports: { q: { type: i2c, level: 3.3V, role: target, address: 0x41, max_clock: 400kHz } } }
links:
  supply: { bus: lib/supply, ports: [battery.p, load.p] }
  plan: { bus: lib/plan, ports: [a.q, b.q] }
  w: { cable: lib/wire, ports: [x.out, z.in] }
  can: { bus: lib/trunk, ports: [m.c, h.c] }
";

/// The errors of the check alone: rule and sentence.
fn errors(project: &str) -> Vec<(String, String)> {
    let top = folder(project, &[]);
    let mut checker = Checker::new(Places { root: top.join("p"), core: top.join("core"), sources: None });
    let checked = checker.system(&top.join("p")).unwrap();
    fs::remove_dir_all(&top).unwrap();
    checked.report.errors().map(|finding| (finding.rule.to_string(), finding.message.clone())).collect()
}

/// The engine knows only the links of the run. It would stop at such an event, or the event would be lost without a word.
#[test]
fn an_event_on_a_wire_that_is_in_no_run_is_refused() {
    let power = ["no power flows in a run", "by name, with 'power_off'"];
    let (drawn, quiet, loose) = (["only for the checker", "no data travels"], ["has no part that runs", "nothing travels"], ["no link joins", "would change nothing"]);
    let refused = [
        ("cut: supply", power),
        ("cut: supply, for: 1s", power),
        ("restore: supply", power),
        ("unplug: load.p", power),
        ("plug_in: battery.p", power),
        ("set: supply.cut, to: true", power),
        ("cut: plan", drawn),
        ("unplug: a.q", drawn),
        ("cut: w", quiet),
        ("restore: w", quiet),
        ("unplug: x.out", quiet),
        ("plug_in: z.in", quiet),
        ("set: w.delay, to: 5ms", quiet),
        ("unplug: x.in", loose),
    ];
    for (event, words) in refused {
        let found = errors(&format!("{WIRES}scenarios: {{ s: {{ duration: 10s, events: [ {{ at: 1s, {event} }} ] }} }}"));
        assert_eq!(found.len(), 1, "{event}: {found:?}");
        assert_eq!(found[0].0, "cannot-run-yet", "{event}");
        let verb = event.split(':').next().unwrap();
        assert!(words.iter().chain([&format!("'{verb}'").as_str()]).all(|word| found[0].1.contains(word)), "{event}: {found:?}");
    }
    // On a link of the run each of them counts
    for event in ["cut: can", "restore: can", "unplug: m.c", "plug_in: h.c", "set: can.disturbed, to: 5%", "power_off: m", "power_off: load"] {
        let p = with(&format!("{WIRES}scenarios: {{ s: {{ duration: 10s, events: [ {{ at: 1s, {event} }} ] }} }}"));
        assert_eq!(p.system.events.len(), 1, "{event}");
    }
}

/// A script and a person ask through the same door.
#[test]
fn a_person_hears_the_same_about_such_a_wire() {
    ask(WIRES, &[], |checker, checked| {
        let events = checker.events(checked).unwrap();
        let read = |verb: &str, name: &str| events.read(&[(verb.to_string(), name.to_string())].into_iter().collect(), By::Hand);
        for (verb, name, words) in [("cut", "supply", "no power flows in a run"), ("unplug", "load.p", "no power flows in a run"), ("cut", "w", "has no part that runs")] {
            let why = read(verb, name).unwrap_err();
            assert!(why.len() == 1 && why[0].contains(words), "{verb} {name}: {why:?}");
        }
        assert_eq!(read("cut", "can").unwrap().asked.len(), 1);
    });
}

/// `cut: true` on a link says that it begins cut. On a wire that is in no run this would be lost too.
#[test]
fn a_wire_that_is_in_no_run_cannot_begin_cut() {
    let of = |link: &str, and: &str| try_with(&WIRES.replace(&format!("{link}] }}"), &format!("{link}]{and} }}")), &[], None, Some(s(1)));
    let why = of("battery.p, load.p", ", cut: true").unwrap_err();
    assert!(why.len() == 1 && why[0].starts_with("supply: ") && why[0].contains("no power flows in a run") && why[0].contains("'powered: false'"), "{why:?}");
    let why = of("x.out, z.in", ", cut: true").unwrap_err();
    assert!(why.len() == 1 && why[0].starts_with("w: ") && why[0].contains("nothing travels on it"), "{why:?}");
    assert!(of("battery.p, load.p", ", cut: false").is_ok());
    assert!(of("m.c, h.c", ", cut: true").is_ok());
}

// ---- an event does one thing ------------------------------------------------------------------------------------------------------------

/// With the first of these the cut was gone, and the run passed.
#[test]
fn an_event_says_one_thing_and_says_it_to_its_end() {
    for event in
        ["set: can.disturbed, cut: can", "set: can.disturbed", "set: can.disturbed, to: 5%, cut: can", "cut: can, power_off: m", "note: x, cut: can", "set: can.disturbed, note: x"]
    {
        let found = errors(&format!("{WIRES}scenarios: {{ s: {{ duration: 10s, events: [ {{ at: 1s, {event} }} ] }} }}"));
        assert!(!found.is_empty() && found.iter().all(|(rule, _)| rule == "schema"), "{event}: {found:?}");
    }
}

// ---- copies and bodies ------------------------------------------------------------------------------------------------------------------

const TEAM: &str = "components:
  r:
    type: lib/rover
    count: 3
    settings: { route: ./1.csv }
    copies: { r2: { settings: { route: ./2.csv } }, r3: { settings: { route: ./3.csv } } }
bodies: { box: { motion: fixed, at: [1m, -2m, 0.0000000005m] } }
scenarios: { s: { duration: 10s, events: [{ at: 1s, restart: r2/brain }, { at: 9s, note: late }] } }
";
const PATHS: [(&str, &str); 3] = [("1.csv", "0,1,0,0,0,0,0\n"), ("2.csv", "0,2,0,0,0,0,0\n"), ("3.csv", "0,3,0,0,0,0,0\n")];

#[test]
fn three_copies_follow_three_paths() {
    let end = Some(s(30));
    let p = try_with(TEAM, &PATHS, None, end).unwrap();
    let east: Vec<(String, String, i64)> = p
        .system
        .bodies
        .iter()
        .filter_map(|body| if let Moves::Path { by, points } = &body.moves { Some((body.name.clone(), by.clone(), points[0].pose.east.get())) } else { None })
        .collect();
    let expected = [1, 2, 3].map(|n| (format!("r{n}/frame"), format!("r{n}/legs"), i64::from(n) * 1_000_000_000));
    assert_eq!(east, expected);
    assert!(p.system.parts.iter().filter(|part| part.name.ends_with("/legs")).all(|part| part.behaviour.is_none()), "the record of positions follows the path");
    let body = |name: &str| p.system.bodies.iter().find(|body| body.name == name).unwrap();
    let mast = body("r2/mast");
    assert_eq!((mast.attached_to.as_deref(), mast.moves.clone()), (Some("r2/frame"), Moves::Fixed));
    assert_eq!([mast.place.north, mast.place.up, mast.place.yaw, mast.place.pitch].map(|n| n.get()), [1_000_000, 2_500_000_000, 90_000_000_000, 57_295_779_513]);
    assert_eq!([body("box").place.north, body("box").place.up].map(|n| n.get()), [-2_000_000_000, 1], "half a nanometre goes away from zero");
}

#[test]
fn the_restart_of_one_copy_names_one_part() {
    let p = try_with(TEAM, &PATHS, None, Some(s(30))).unwrap();
    let again: Vec<&Asked> = p.system.events.iter().filter(|asked| matches!(asked.verb, Verb::Restart { .. })).collect();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].verb, Verb::Restart { part: "r2/brain".into() });
    assert_eq!(p.system.end, s(30), "what the caller says counts more than the duration");
}

#[test]
fn power_and_start_of_a_part() {
    let p = with(
        "components: { m: { type: lib/node, count: 2, start_offset: 3ms, copies: { m2: { start_offset: 7ms } } }, asleep: { type: lib/node, powered: false, start_offset: 0ms } }",
    );
    assert_eq!(
        p.system.parts.iter().map(|part| (part.name.as_str(), part.powered, part.start_offset.ns())).collect::<Vec<_>>(),
        [("asleep", false, 0), ("m1", true, 3_000_000), ("m2", true, 7_000_000)]
    );
    assert_eq!(p.present.off.iter().collect::<Vec<_>>(), ["asleep"]);
}

// ---- what stands in the way -------------------------------------------------------------------------------------------------------------

#[test]
fn everything_that_stands_in_the_way_is_said_at_once() {
    let project = "components: { a: { type: lib/future }, b: { type: lib/foreign }, d: { type: lib/foreign } }\ntests: { t: { check: b.c.bitrate, equals: 5 } }";
    let why = try_with(project, &[], None, None).unwrap_err();
    for words in ["nobody says how long the run lasts", "a: the code of the behaviour \"later\" does not exist yet", "the test t: b.c.bitrate is a port-setting"] {
        assert_eq!(why.iter().filter(|line| line.contains(words)).count(), 1, "{words}: {why:#?}");
    }
    let several = "components: {}\nscenarios: { one: { duration: 1s }, two: { duration: 2s } }";
    assert!(try_with(several, &[], None, None).unwrap_err()[0].contains("one, two"));
    assert_eq!(try_with(several, &[], Some("two"), None).unwrap().system.end, s(2));
}

/// The checker never looks at code, so whoever starts it fills in the fingerprint.
#[test]
fn code_that_is_started_has_no_fingerprint_yet() {
    let p = with("components: { b: { type: lib/foreign } }");
    let Some(behaviour) = &p.system.parts[0].behaviour else { panic!() };
    assert_eq!((behaviour.name.as_str(), &behaviour.code), ("started", &Code::Files { sha256: String::new() }));
}

// ---- tests and the script ---------------------------------------------------------------------------------------------------------------

#[test]
fn where_a_test_looks_and_in_which_unit() {
    let project = format!(
        "{LINKS}time: {{ script_reaction: 2ms }}
scenarios:
  s:
    duration: 4s
    script: ./drive.py
    tests:
      a: {{ check: e.delay_max, between: [1ms, 2s], must: at_end }}
      b: {{ check: e.delivered_ratio, above: 50% }}
      c: {{ check: c1.q.received, not: 0 }}
      d: {{ script: ./judge.py, needs: [a] }}
"
    );
    let p = try_with(&project, &[("drive.py", ""), ("judge.py", "")], None, None).unwrap();
    let whole_run = (Time::ZERO, s(4));
    let look = |at, is, must| How::Look { at, is, change: false, during: whole_run, must };
    let link = |value: &str| Looked::Link { link: "e".into(), value: value.into() };
    assert_eq!(p.tests[0].how, look(link("delay_max"), Compare::Between(whole(1_000_000), whole(2_000_000_000)), Must::AtEnd));
    assert_eq!(p.tests[0].unit, Unit::new("ms", ExactDecimal::parse("1000000").unwrap()), "the unit of the lower end");
    assert_eq!(p.tests[1].how, look(link("delivered_ratio"), Compare::Above(dec("0.5")), Must::Always));
    assert_eq!(p.tests[1].unit, Unit::new("%", ExactDecimal::parse("0.01").unwrap()));
    assert_eq!(p.tests[2].how, look(Looked::Port { port: name("c1.q"), value: "received".into() }, Compare::Not(whole(0)), Must::Always));
    assert_eq!(p.tests[2].unit, None);
    assert_eq!((&p.tests[3].how, p.tests[3].needs.as_slice()), (&How::Script { file: "./judge.py".into() }, ["a".to_string()].as_slice()));
    assert_eq!(p.script.as_deref(), Some("./drive.py"));
    assert_eq!(p.system.script_reaction.ns(), 2_000_000);
}

// ---- what a person can do

/// One of each kind of thing, in an order that is not the one of the names.
const MANY: &str = "components: { z: { type: lib/talker }, crew: { type: lib/rover, settings: { route: ./1.csv } }, h: { type: lib/host}, k: { type: lib/chip }, m: { type: lib/socket }, mute: { type: lib/node, way: none } }
links: { b: { bus: lib/trunk, ports: [z.c, crew/brain.c, h.c, mute.c] }, r: { bus: lib/rail, ports: [h.q, k.q] }, a: { cable: lib/cord, ports: [h.e, m.e] } }";

const PATH: &str = "0, 0, 0, 0, 0, 0, 0\n1, 1, 0, 0, 0, 0, 0\n";

/// The actions in short words: `b link: cut~ restore disturbed~(share 0%..100%, 0%)`. `~`: it can last.
fn in_short(actions: &Actions) -> Vec<String> {
    let one = |thing: &mm_check::actions::ThingActions| {
        let kind = match thing.on.kind {
            OnKind::Part => "part",
            OnKind::Port => "port",
            OnKind::Link => "link",
        };
        let does = thing.actions.iter().map(|action| {
            let (verb, path) = action.event.iter().next().unwrap();
            let lasts = if action.can_last { "~" } else { "" };
            let Some(field) = &action.value else {
                assert_eq!(path, &thing.on.path);
                return format!(" {verb}{lasts}");
            };
            let key = path.strip_prefix(&format!("{}.", thing.on.path)).unwrap();
            let limits = match (&field.least, &field.most, &field.choices) {
                (None, None, None) => String::new(),
                (_, _, Some(choices)) => format!(" {}", choices.join("|")),
                (least, most, _) => format!(" {}..{}", least.as_deref().unwrap_or(""), most.as_deref().unwrap_or("")),
            };
            format!(" {key}{lasts}({}{limits}, {})", field.kind, field.usual.as_deref().unwrap())
        });
        format!("{} {kind}:{}", thing.on.path, does.collect::<String>())
    };
    actions.things.iter().map(one).collect()
}

fn many<T>(question: impl FnOnce(&mut Checker, &Checked, &Prepared, Actions) -> T) -> T {
    ask(MANY, &[("1.csv", PATH)], |checker, checked| {
        let p = checker.prepared(checked, None, Some(s(1))).unwrap();
        let actions = checker.actions(checked, &p);
        question(checker, checked, &p, actions)
    })
}

/// The mover `crew/legs` and the silent part `mute` have no switch, and the plug of `mute` can be pulled.
#[test]
fn what_can_be_done_to_each_thing() {
    let seen = many(|_, _, _, actions| in_short(&actions));
    let power = "power_off~ power_on restart";
    let plug = "unplug~ plug_in";
    let expected = [
        format!("z part: {power} group~(whole 0..9, 1) pace~(choice slow|quick, slow) silent~(switch, false)"),
        format!("z.c port: {plug}"),
        format!("crew part: {power}"),
        format!("crew/brain part: {power}"),
        format!("crew/brain.c port: {plug}"),
        format!("h part: {power}"),
        format!("h.e port: {plug}"),
        format!("h.c port: {plug}"),
        format!("h.q port: {plug}"),
        format!("k part: {power} heat~(temperature, 5degC)"),
        format!("k.q port: {plug} answer_delay~(time 0s.., 2us)"),
        format!("m part: {power}"),
        format!("m.e port: {plug}"),
        format!("mute.c port: {plug}"),
        "b link: cut~ restore disturbed~(share, 0%)".to_string(),
        "r link: cut~ restore".to_string(),
        "a link: cut~ restore delay~(time 0s.., 0s) loss~(share 0%..100%, 1%) rate_limit~(data-rate, 100000000)".to_string(),
    ];
    assert_eq!(seen.iter().collect::<std::collections::BTreeSet<_>>(), expected.iter().collect(), "{seen:#?}");
    let links = seen.iter().position(|line| line.contains(" link:")).unwrap();
    assert!(seen[links..].iter().all(|line| line.contains(" link:")));
    assert_eq!(seen[..links], expected[..links]);
}

/// Each action can be sent as it is, with the value at the beginning and for a while, and the schedule knows from where it starts.
#[test]
fn every_action_is_taken() {
    many(|checker, checked, p, actions| {
        let events = checker.events(checked).unwrap();
        for action in actions.things.iter().flat_map(|thing| &thing.actions) {
            let mut event = action.event.clone();
            if let Some(field) = &action.value {
                event.insert("to".to_string(), field.usual.clone().unwrap());
            }
            if action.can_last {
                event.insert("for".to_string(), "1s".to_string());
            }
            let meant = events.read(&event, By::Hand).unwrap_or_else(|why| panic!("{event:?}: {why:?}"));
            for asked in meant.asked {
                if let Verb::Set { on, to } = asked.verb {
                    assert!(p.present.values.contains(&(on, to)), "{event:?}");
                }
            }
        }
        let text = serde_json::to_string(&actions).unwrap();
        assert_eq!(serde_json::from_str::<Actions>(&text).unwrap(), actions);
    });
}

/// A setting that the ends of a link must share: the link of each such port on a link hears it too, and no other port is named.
#[test]
fn a_link_hears_a_setting_that_must_match() {
    let p = with("components: { z: { type: lib/talker }, m: { type: lib/node } }\nlinks: { b: { bus: lib/trunk, ports: [z.c, m.c] } }");
    let part = |name: &str| p.system.parts.iter().find(|part| part.name == name).unwrap();
    assert_eq!(part("z").link_settings.iter().collect::<Vec<_>>(), [(&"group".to_string(), &vec![name("z.c")])]);
    assert!(part("m").link_settings.is_empty());
}

/// A part may put out what its definition lists, and at each port what every port can report. The level belongs to pins alone.
#[test]
fn what_a_part_may_put_out() {
    let p = with("components: { h: { type: lib/host }, mute: { type: lib/node, way: none } }");
    assert_eq!(p.outputs.keys().collect::<Vec<_>>(), ["h"]);
    let has = |name: &str| p.outputs["h"].contains(name);
    assert!(["e.sent", "q.errors", "a.level", "s.received"].into_iter().all(has));
    assert!(!["e.level", "sent", "z.sent", "a.pull"].into_iter().any(has));
}

// ---- the order of one moment

/// `System::events` promises: by moment, then by full name, then by the word of the verb, then by the sender. One value for all
/// senders and one for a single sender in the same moment clash, so a project cannot hold both.
#[test]
fn the_order_of_one_moment() {
    let events = [
        "{ at: 2ms, note: a }",
        "{ at: 1ms, unplug: m.e }",
        "{ at: 1ms, set: b.from.m.e.loss, to: 3% }",
        "{ at: 1ms, set: b.from.k.e.loss, to: 2% }",
        "{ at: 1ms, restart: m }",
        "{ at: 1ms, note: m }",
        "{ at: 1ms, cut: b }",
        "{ at: 1ms, note: b }",
    ];
    let seen = |events: &[&str]| {
        let text = format!(
            "components: {{ m: {{ type: lib/socket }}, k: {{ type: lib/host }} }}\nlinks: {{ b: {{ cable: lib/cord, ports: [m.e, k.e] }} }}\nscenarios: {{ s: {{ duration: 1s, events: [{}] }} }}",
            events.join(", ")
        );
        let p = try_with(&text, &[], None, None).unwrap();
        p.system
            .events
            .iter()
            .map(|event| event.written.iter().filter(|(key, _)| *key != "to").map(|(key, value)| format!("{key} {value}")).collect::<String>())
            .collect::<Vec<_>>()
    };
    let expected = ["cut b", "note b", "set b.from.k.e.loss", "set b.from.m.e.loss", "note m", "restart m", "unplug m.e", "note a"];
    assert_eq!(seen(&events), expected);
    let mut turned = events;
    turned.reverse();
    assert_eq!(seen(&turned), expected);
}
