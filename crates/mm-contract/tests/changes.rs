//! What an event of the project file does, and what a recording holds of the new forms.

use mm_contract::*;
use mm_types::{Count, Seed, Time};
use serde_json::{Value as Json, json};

fn does(verb: Json) -> Json {
    serde_json::to_value(serde_json::from_value::<Verb>(verb).unwrap().does()).unwrap()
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
