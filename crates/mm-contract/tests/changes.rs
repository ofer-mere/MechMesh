//! What an event of the project file does, and what a recording holds of the new forms.

use mm_contract::*;
use mm_types::{BitRate, Count, Seed, Time};
use serde_json::{Value as Json, json};

fn does(verb: Json) -> Json {
    serde_json::to_value(serde_json::from_value::<Verb>(verb).unwrap().does()).unwrap()
}

/// The value of nearly every project is left out, so a recording without it says 1 ms. 0 would let a script act in the instant that it saw.
#[test]
fn a_script_never_acts_at_once() {
    let mut system = System::new("p", Seed::from(1u64), Time::new(10).unwrap());
    let written = |system: &System| serde_json::to_value(system).unwrap();
    assert_eq!((system.script_reaction.ns(), written(&system).get("script_reaction_ns")), (1_000_000, None));
    assert_eq!(serde_json::from_value::<System>(written(&system)).unwrap(), system);
    system.script_reaction = Time::new(1).unwrap();
    let mut other = written(&system);
    assert_eq!(other["script_reaction_ns"], json!(1));
    assert_eq!(serde_json::from_value::<System>(other.clone()).unwrap(), system);
    let start = serde_json::to_value(ScriptStart::new("s", Time::new(10).unwrap(), Time::new(1_000_000).unwrap())).unwrap();
    assert_eq!(start, json!({"contract": 1, "scenario": "s", "end_ns": 10, "script_reaction_ns": 1_000_000}));
    for wrong in [json!(0), json!(-1), json!(null), json!(1.5)] {
        other["script_reaction_ns"] = wrong.clone();
        assert!(serde_json::from_value::<System>(other.clone()).is_err(), "{wrong}");
        let mut start = start.clone();
        start["script_reaction_ns"] = wrong.clone();
        assert!(serde_json::from_value::<ScriptStart>(start).is_err(), "{wrong}");
    }
}

/// One row for each verb and each thing that `set` works on. An event by hand, of a script and of the file go the same way.
#[test]
fn what_each_verb_does() {
    let on = json!({"switch": true});
    let set = |target: Json| json!({"set": {"on": target, "to": on}});
    for (verb, result) in [
        (json!({"cut": {"link": "l"}}), json!({"link": {"link": "l", "change": "cut"}})),
        (json!({"restore": {"link": "l"}}), json!({"link": {"link": "l", "change": "restore"}})),
        (json!({"power_off": {"part": "p"}}), json!({"power": {"part": "p", "on": false}})),
        (json!({"power_on": {"part": "p"}}), json!({"power": {"part": "p", "on": true}})),
        (json!({"restart": {"part": "p"}}), json!({"restart": {"part": "p"}})),
        (json!({"unplug": {"port": "p.a"}}), json!({"port": {"port": "p.a", "change": {"plug": {"inside": false}}}})),
        (json!({"plug_in": {"port": "p.a"}}), json!({"port": {"port": "p.a", "change": {"plug": {"inside": true}}}})),
        (json!({"note": {"text": "t"}}), json!({"note": {"text": "t"}})),
        (set(json!({"link": {"link": "l", "key": "k"}})), json!({"link": {"link": "l", "change": {"set": {"key": "k", "value": on}}}})),
        (
            set(json!({"link": {"link": "l", "key": "k", "from": {"side": "s"}}})),
            json!({"link": {"link": "l", "change": {"set": {"key": "k", "value": on, "from": {"side": "s"}}}}}),
        ),
        (set(json!({"setting": {"part": "p", "key": "k"}})), json!({"part": {"part": "p", "change": {"setting": {"key": "k", "value": on}}}})),
        (set(json!({"fault": {"part": "p", "key": "k"}})), json!({"part": {"part": "p", "change": {"fault": {"key": "k", "value": on}}}})),
        (set(json!({"port": {"port": "p.a", "key": "k"}})), json!({"port": {"port": "p.a", "change": {"value": {"key": "k", "value": on}}}})),
    ] {
        assert_eq!(does(verb.clone()), result, "{verb}");
    }
}

/// A run that uses nothing of milestone 3 has the same lines as before it: every new field is left out. The missing field reads as the same.
#[test]
fn what_is_not_used_is_not_written() {
    let port = |name| PortName::new("p", name).unwrap();
    let part = PartSpec::new("p", "core/x", None);
    let link = LinkSpec::new("l", "core/y", "y", Count::ZERO, vec![port("a")]);
    let sent = Sent::new(Count::ZERO, port("a"), Item::Level(Level::High), vec![]);
    let tx = TxRecord::of(Time::ZERO, "l", sent);
    let keys = |data: Json| data.as_object().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    assert_eq!(keys(serde_json::to_value(&part).unwrap()), ["kind", "messages", "name", "ports", "settings", "start_offset"]);
    assert_eq!(keys(serde_json::to_value(&link).unwrap()), ["behaviour", "conditions", "ends", "kind", "name", "settings", "smallest_delay_ns"]);
    assert_eq!(keys(serde_json::to_value(&tx).unwrap()), ["from", "item", "legs", "link", "n", "time_ns"]);
    let system = json!({"end": 1, "expect_crash": [], "largest_start_offset_ns": 0, "links": [link], "parts": [part], "project": "p", "seed": Seed::from(1u64)});
    let read: System = serde_json::from_value(system.clone()).unwrap();
    assert_eq!((read.bodies.len(), read.events.len(), read.parts[0].powered, read.links[0].sends_again), (0, 0, true, false));
    assert_eq!(serde_json::to_value(&read).unwrap(), system);
}

/// `at` of what somebody asks for is a wish. The record has the moment at which it really happened.
#[test]
fn an_asked_record_has_the_real_moment() {
    let asked = Asked::new(Some(Time::new(5).unwrap()), By::Hand, Verb::Note { text: "t".into() }, WrittenEvent::from([("note".into(), "t".into())]));
    let record = AskedRecord::new(Time::new(9).unwrap(), Count::ZERO, asked);
    assert_eq!(serde_json::to_value(record).unwrap(), json!({"time_ns": 9, "by": "hand", "number": 0, "verb": {"note": {"text": "t"}}, "written": {"note": "t"}}));
}

/// Part `p` has the ports `a` and `b` on one link, `c` on another one and `d` on none; `q.a` is on the first link too.
fn two_links() -> System {
    let mut system = System::new("p", Seed::from(1u64), Time::new(10).unwrap());
    let ends = |names: &[&str]| names.iter().map(|n| n.split_once('.').map(|(part, port)| PortName::new(part, port).unwrap()).unwrap()).collect::<Vec<_>>();
    // `x` gets its ends in an order that is not that of the names
    for (name, list) in [("x", ends(&["q.a", "p.b", "p.a"])), ("y", ends(&["p.c"]))] {
        let mut link: LinkSpec =
            serde_json::from_value(json!({"behaviour": "b", "conditions": {}, "ends": [], "kind": "k", "name": name, "settings": {}, "smallest_delay_ns": 1})).unwrap();
        link.ends = list;
        system.links.push(link);
    }
    for (name, ports) in [("p", vec!["d", "c", "b", "a"]), ("q", vec!["a"])] {
        let mut part = PartSpec::new(name, "k", None);
        for port in ports {
            part.ports.insert(port.into(), PortSpec::new("can", port != "d", None));
        }
        part.link_settings.insert("radio".into(), ends(&["p.c", "p.b"]));
        system.parts.push(part);
    }
    system
}

/// The rows of the table of `Does` about links, with the order in which the engine applies them.
#[test]
fn what_an_event_means_for_the_links() {
    let on = json!({"switch": true});
    let power = |link: u32, port: &str, on: bool| json!([link, {"power": {"port": port, "on": on}}]);
    let value = |link: u32, port: &str| json!([link, {"port_value": {"port": port, "key": "radio", "value": on}}]);
    for (does, result) in [
        (json!({"link": {"link": "y", "change": "cut"}}), json!([[1, "cut"]])),
        (json!({"port": {"port": "p.c", "change": {"plug": {"inside": false}}}}), json!([[1, {"plug": {"port": "p.c", "inside": false}}]])),
        (json!({"port": {"port": "p.b", "change": {"value": {"key": "radio", "value": on}}}}), json!([value(0, "p.b")])),
        (json!({"port": {"port": "p.d", "change": {"plug": {"inside": false}}}}), json!([])),
        (json!({"power": {"part": "p", "on": true}}), json!([power(0, "p.a", true), power(0, "p.b", true), power(1, "p.c", true)])),
        (
            json!({"restart": {"part": "p"}}),
            json!([power(0, "p.a", false), power(0, "p.b", false), power(1, "p.c", false), power(0, "p.a", true), power(0, "p.b", true), power(1, "p.c", true)]),
        ),
        (json!({"part": {"part": "p", "change": {"setting": {"key": "radio", "value": on}}}}), json!([value(0, "p.b"), value(1, "p.c")])),
        (json!({"part": {"part": "p", "change": {"setting": {"key": "rate", "value": on}}}}), json!([])),
        (json!({"part": {"part": "p", "change": {"fault": {"key": "radio", "value": on}}}}), json!([])),
        (json!({"note": {"text": "p"}}), json!([])),
    ] {
        let read: Does = serde_json::from_value(does.clone()).unwrap();
        assert_eq!(serde_json::to_value(read.for_links(&two_links())).unwrap(), result, "{does}");
    }
}

/// The same numbers stand in the tests of the Python helper: 11 periods of 300 kHz are 36,666.7 ns.
#[test]
fn a_request_that_nobody_answers_ends_all_the_same() {
    let asks = |clock| Line::I2c(I2cLine::controller(BitRate::new(clock).unwrap())).unanswered().map(|u| (u.no_address.ns(), u.queue_full.ns()));
    assert_eq!([asks(400_000), asks(300_000), asks(1_000_000)], [Some((27_500, 1000)), Some((36_666, 1000)), Some((11_000, 1000))]);
    assert_eq!(asks(1), Some((11_000_000_000, 1000)));
    // No bus has such a clock, and the end still never comes at once
    assert_eq!([asks(11_000_000_000), asks(12_000_000_000), asks(BitRate::LARGEST)], [Some((1, 1000)); 3]);
    assert_eq!(Line::I2c(I2cLine::target(5)).unanswered(), None);
    assert_eq!(Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), Count::from(1))).unanswered(), None);
}

/// Every verb in the order of its events inside one instant. The word is the one of the data form, so a new verb cannot get a wrong one.
#[test]
fn the_order_inside_one_instant() {
    let set = |on: serde_json::Value| json!({"set": {"on": on, "to": {"switch": true}}});
    let link = |from: serde_json::Value| set(json!({"link": {"link": "c", "key": "delay", "from": from}}));
    let right = [
        json!({"cut": {"link": "c"}}),
        json!({"note": {"text": "c"}}),
        json!({"power_off": {"part": "c"}}),
        json!({"power_on": {"part": "c"}}),
        json!({"restart": {"part": "c"}}),
        json!({"restore": {"link": "c"}}),
        json!({"plug_in": {"port": "c.a"}}),
        json!({"unplug": {"port": "c.a"}}),
        set(json!({"port": {"port": "c.a", "key": "answer_delay"}})),
        set(json!({"setting": {"part": "c", "key": "best"}})),
        set(json!({"link": {"link": "c", "key": "delay"}})),
        link(json!({"port": "p.b"})),
        link(json!({"port": "p2.a"})),
        link(json!({"side": "q"})),
        set(json!({"fault": {"part": "c", "key": "hot"}})),
    ];
    let verbs: Vec<Verb> = right.iter().map(|verb| serde_json::from_value(verb.clone()).unwrap()).collect();
    for (verb, written) in verbs.iter().zip(&right) {
        assert_eq!([verb.word()], written.as_object().unwrap().keys().collect::<Vec<_>>()[..]);
    }
    let mut sorted: Vec<Verb> = verbs.iter().rev().cloned().collect();
    sorted.sort_by_cached_key(Verb::order);
    assert_eq!(sorted, verbs);
    assert_eq!(verbs[8].name(), "c.a.answer_delay");
}
