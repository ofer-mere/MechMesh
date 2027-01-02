//! What the core library must say so that its parts and links can run, and the projects that use them.

use mm_check::events::Events;
use mm_check::{Checker, Library, Places, Prepared, resolve};
use mm_contract::{By, Slow};
use mm_types::Value;
use std::path::PathBuf;

fn root() -> PathBuf {
    resolve(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")))
}

fn checker() -> Checker {
    Checker::new(Places { core: root().join("library"), root: root(), sources: None })
}

fn core() -> std::sync::Arc<Library> {
    checker().library(&root().join("library"), &mut mm_check::Report::new())
}

/// The chosen way of a definition, if the engine itself has its behaviour.
fn built_in<'a>(library: &'a Library, definition: &'a Value) -> Option<&'a Value> {
    let way = definition.map("ways").get(definition.text("default_way"))?;
    library.manifest.map("behaviours").get(way.text("behaviour"))?.flag("builtin").then_some(way)
}

/// The link types that run and do not say how a test can break them.
fn cannot_be_broken<'a>(library: &'a Library, definitions: impl Iterator<Item = &'a Value>) -> Vec<&'a str> {
    definitions.filter(|d| d.text("kind") == "link" && built_in(library, d).is_some() && !d.has("break_test")).map(|d| d.text("id")).collect()
}

#[test]
fn every_link_that_runs_says_how_to_break_it() {
    let library = core();
    let all = || library.defs.values().map(|d| d.as_ref());
    let links: Vec<&str> = all().filter(|d| d.text("kind") == "link" && built_in(&library, d).is_some()).map(|d| d.text("id")).collect();
    let mut sorted = links.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, ["can-bus", "ethernet-cable", "i2c-bus", "serial-cable", "signal-net", "signal-wire"]);
    assert_eq!(cannot_be_broken(&library, all()), [""; 0]);
    // The control: the same question finds one that does not say it
    let mut silent = library.defs["can-bus"].as_ref().clone();
    silent.as_map_mut().unwrap().shift_remove("break_test");
    assert_eq!(cannot_be_broken(&library, std::iter::once(&silent)), ["can-bus"]);
}

/// Sentences that a user must find at the thing, because without them the picture would be wrong.
#[test]
fn what_is_not_modelled_is_said() {
    let library = core();
    for (id, sentences) in [
        ("can-bus", &["a cut isolates every node", "open, never shorted", "the repeats of a node that is alone", "error counters and bus off, also above 11 % disturbed"][..]),
        ("i2c-bus", &["an exchange with a refused byte takes its whole time"]),
        ("simple-can-drive", &["load, inertia and following error are not modelled", "a press shorter than 1 ms can be missed"]),
        ("ethernet-switch", &["it does not notice that a cable was pulled"]),
    ] {
        let d = &library.defs[id];
        let said = built_in(&library, d).unwrap().strings("not_modelled");
        assert!(sentences.iter().all(|sentence| said.contains(sentence)), "{id}: {said:?}");
    }
    assert_eq!(library.defs["linux-computer"].map("ways")["stand_in"].strings("not_modelled"), ["traffic only, not your code"]);
}

/// Nobody measured these numbers, and no product speaks these protocols.
#[test]
fn what_is_invented_is_called_so() {
    let library = core();
    for id in ["simple-can-drive", "register-sensor", "signal-net", "can-motor-drive", "ethernet-switch", "can-bus"] {
        assert!(library.defs[id].flag("placeholder_values"), "{id}");
    }
    for id in ["simple-can-drive", "can-motor-drive"] {
        for message in library.defs[id].map("messages").values() {
            assert!(message.text("protocol").starts_with("x-") && message.text("file").contains("invented"), "{id}");
        }
    }
}

const PROJECTS: [(&str, usize, usize); 5] = [
    ("examples/ground-robot-v1", 10, 6),
    ("examples/arm-v1", 5, 2),
    ("crates/mechmesh/tests/projects/m3/drone-box", 4, 2),
    ("crates/mechmesh/tests/projects/m3/team", 15, 6),
    ("crates/mechmesh/tests/projects/m3/long-bus", 33, 2),
];

fn each_project(look: impl Fn(&str, &Prepared, &Events, &mm_check::actions::Actions)) {
    for (project, parts, links) in PROJECTS {
        let mut checker = checker();
        let checked = checker.system(&root().join(project)).unwrap();
        let found: Vec<String> = checked.report.items().iter().filter(|f| matches!(f.level, mm_check::Level::Error | mm_check::Level::Warning)).map(|f| f.to_string()).collect();
        assert!(found.is_empty(), "{project}: {found:#?}");
        let p = checker.prepared(&checked, None, None).unwrap_or_else(|why| panic!("{project}: {why:#?}"));
        assert_eq!((p.system.parts.len(), p.system.links.len()), (parts, links), "{project}");
        let actions = checker.actions(&checked, &p);
        look(project, &p, &checker.events(&checked).unwrap(), &actions);
    }
}

/// Both examples and three projects of other kinds: a box that flies, three copies with three paths, and a long bus.
#[test]
fn the_projects_can_run() {
    each_project(|project, p, _, _| {
        assert!(!p.tests.is_empty() && p.system.scenario.is_some(), "{project}");
        assert!(p.system.links.iter().all(|link| link.break_test.is_some()), "{project}");
        for link in &p.system.links {
            // A delay of the answers is given to those that answer, and to nobody else
            if let Some(Slow::EachPort { ports, .. }) = link.break_test.as_ref().and_then(|test| test.slow.as_ref()) {
                assert_eq!(ports.len(), 1, "{project}: {ports:?}");
            }
        }
    });
}

#[test]
fn all_that_is_offered_there_is_taken() {
    each_project(|project, p, events, actions| {
        let mut sets = 0;
        for action in actions.things.iter().flat_map(|thing| &thing.actions) {
            let mut event = action.event.clone();
            if let Some(field) = &action.value {
                event.insert("to".to_string(), field.usual.clone().unwrap());
                sets += 1;
            }
            assert!(events.read(&event, By::Hand).is_ok(), "{project}: {event:?}");
        }
        assert!(sets > 0 && sets <= p.present.values.len(), "{project}");
    });
}

#[test]
fn both_examples_stop_only_what_has_turned() {
    each_project(|project, p, _, _| {
        if project.starts_with("examples/") {
            assert_eq!(p.system.scenario.as_deref(), Some("stop"));
            let stops: Vec<_> = p.tests.iter().filter(|test| test.name.ends_with("_stops")).collect();
            assert!(stops.len() >= 2 && stops.iter().all(|test| !test.needs.is_empty()), "{project}");
        }
    });
}
