//! What `state` says of parts that are gone and of plugs that are out. Written before the session says it.
//!
//! **The rules:**
//!
//! 1. Each `state`, sent by itself or asked for, says how things are at the end of the instant `time_ns`. Both facts stand in it as long as they
//!    hold, also while paused and in the last one after the end. Nothing is cut short. What a hand asked for shows when its moment was worked through.
//! 2. A part that is gone has `gone` in its entry of `parts`: `what`, the word of its `life` record, and `time_ns`, the moment of that record. Also
//!    for a crash that was expected.
//! 3. `gone` ends when the part begins anew or loses its power. `power_on` for a part that has power starts nothing, so `gone` stays.
//! 4. A part without power has `powered: false` and no `gone`, whatever happened before.
//! 5. A part that is gone again in the instant of its restart has `gone` with the new moment.
//! 6. `unplugged` holds the full names of the ports whose plug is out, each once, in the order of the names. Only `unplug`, `plug_in` and the end of
//!    a `for` change it. A `for` on a plug that was out already ends nothing.
//! 7. What there is not is left out. Before the start, and at the start of every run, there is none of both.
//! 8. `up` of a link says nothing about a plug.
//!
//! The tables of [`cases`] are worked out by hand from these rules. One judge reads them: for the real program, and for a small model of the rules in
//! this file. That model is right, or wrong in one of the ways of [`Wrong`], and the tables must see each of those.

mod engine_support;
mod run_support;

use engine_support::*;
use run_support::*;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const SECOND: u64 = 1_000_000_000;

struct Case {
    name: &'static str,
    /// Which part fails, with which word, at which second. A part that begins anew in that second fails in its first instant. A part can refuse
    /// only there, and that ends the run.
    gone: Vec<(&'static str, &'static str, u64)>,
    /// `8 unplug gps.uart` or `8 unplug gps.uart for 2`, in seconds.
    events: Vec<String>,
    /// From this second on it is so. Before the first line there is nothing to say.
    so: Vec<(u64, String)>,
    /// More keys of the scenario.
    more: &'static str,
    /// The second at which the run ends.
    end: u64,
}

/// Parts: `off`, or the word and the moment. Plugs that are out. Whether the cable of `gps` is cut.
#[derive(Clone, Debug, Default, PartialEq)]
struct Facts {
    parts: BTreeMap<String, String>,
    out: Vec<String>,
    cut: bool,
}

/// `gps crashed 1, radio off, out gps.uart imu.uart, cut`
fn facts(text: &str) -> Facts {
    let mut facts = Facts::default();
    for fact in text.split(", ").filter(|f| !f.is_empty()) {
        match fact.split(' ').collect::<Vec<_>>()[..] {
            ["cut"] => facts.cut = true,
            ["out", ref ports @ ..] => facts.out = ports.iter().map(ToString::to_string).collect(),
            [part, "off"] => _ = facts.parts.insert(part.into(), "off".into()),
            [part, word, second] => _ = facts.parts.insert(part.into(), format!("{word} at {} ns", second.parse::<u64>().unwrap() * SECOND)),
            _ => panic!("{fact}"),
        }
    }
    facts
}

/// What a `state` says, if it says it in the right form.
fn read(state: &Json) -> Result<Facts, String> {
    let mut facts = Facts::default();
    for (part, entry) in state.get("parts").and_then(Json::as_object).into_iter().flatten() {
        let powered = entry["powered"].as_bool().ok_or(format!("{part}: {entry}"))?;
        let gone = match entry.get("gone") {
            None => None,
            Some(Json::Object(gone)) if gone.len() == 2 => match (gone.get("what").and_then(Json::as_str), gone.get("time_ns").and_then(Json::as_u64)) {
                (Some(what), Some(time)) => Some(format!("{what} at {time} ns")),
                _ => return Err(format!("{part}: {entry}")),
            },
            Some(_) => return Err(format!("{part}: {entry}")),
        };
        match (powered, gone) {
            (true, None) => {}
            (false, None) => _ = facts.parts.insert(part.clone(), "off".into()),
            (true, Some(gone)) => _ = facts.parts.insert(part.clone(), gone),
            (false, Some(_)) => return Err(format!("{part} has no power and is gone: {entry}")),
        }
    }
    if let Some(out) = state.get("unplugged") {
        let out = out.as_array().filter(|out| !out.is_empty()).ok_or(format!("unplugged: {out}"))?;
        facts.out = out.iter().map(|port| port.as_str().map(String::from).ok_or(format!("unplugged: {port}"))).collect::<Result<_, _>>()?;
    }
    facts.cut = state["links"]["cable"]["up"] == json!(false);
    Ok(facts)
}

/// Every state, whoever asked for it, must say what the table says for its own moment.
fn judge(case: &Case, states: &[Json]) -> Result<(), String> {
    for state in states {
        let time = state["time_ns"].as_u64().ok_or("no time")?;
        let expected = case.so.iter().rev().find(|(from, _)| from * SECOND <= time).map_or_else(Facts::default, |(_, text)| facts(text));
        let found = read(state).map_err(|e| format!("at {time} ns: {e}"))?;
        if found != expected {
            return Err(format!("at {time} ns, {}:\nexpected {}\nfound    {}", state["phase"], short(&expected), short(&found)));
        }
    }
    Ok(())
}

fn short(facts: &Facts) -> String {
    let text = format!("{facts:?}");
    if text.len() > 600 { format!("{} ... {} bytes, {} plugs", &text[..600], text.len(), facts.out.len()) } else { text }
}

/// The moments at which anything can change, in ns, without 0.
fn moments(case: &Case) -> BTreeSet<u64> {
    let events = case.events.iter().map(|e| Event::of(e)).flat_map(|e| [e.at, e.at + e.lasts.unwrap_or(0)]);
    events.chain(case.gone.iter().map(|g| g.2)).chain(case.so.iter().map(|s| s.0)).filter(|at| (1..=case.end).contains(at)).map(|at| at * SECOND).collect()
}

/// How long the scenario is, in seconds.
const LENGTH: u64 = 12;

struct Event {
    at: u64,
    verb: String,
    what: String,
    lasts: Option<u64>,
}

impl Event {
    fn of(text: &str) -> Event {
        let words: Vec<&str> = text.split(' ').collect();
        let (lasts, [at, verb, what]) = match words[..] {
            [at, verb, what, "for", lasts] => (Some(lasts.parse().unwrap()), [at, verb, what]),
            [at, verb, what] => (None, [at, verb, what]),
            _ => panic!("{text}"),
        };
        Event { at: at.parse().unwrap(), verb: verb.into(), what: what.into(), lasts }
    }
}

fn case(name: &'static str, gone: &[(&'static str, &'static str, u64)], events: &[&str], so: &[(u64, &str)]) -> Case {
    let so = so.iter().map(|(from, text)| (*from, text.to_string())).collect();
    Case { name, gone: gone.to_vec(), events: events.iter().map(ToString::to_string).collect(), so, more: "", end: LENGTH }
}

const CRASHED: &str = "crashed";
const REFUSED: &str = "refused";

/// How many parts the project has on each side of `gps` in the order of the names, and how many cables more.
const EARLY: usize = 500;
const PAIRS: usize = 150;

fn cases() -> Vec<Case> {
    let mut all = vec![
        // `restart` with a crash in its first instant; `power_on` while gone; the loss of power; a plug
        case(
            "example",
            &[("gps", CRASHED, 1), ("gps", CRASHED, 3), ("gps", CRASHED, 5), ("gps", CRASHED, 9)],
            &["2 power_on gps", "3 restart gps", "4 restart gps", "6 power_off gps", "7 power_on gps", "8 unplug gps.uart for 2"],
            &[
                (1, "gps crashed 1"),
                (3, "gps crashed 3"),
                (4, ""),
                (5, "gps crashed 5"),
                (6, "gps off"),
                (7, ""),
                (8, "out gps.uart"),
                (9, "gps crashed 9, out gps.uart"),
                (10, "gps crashed 9"),
            ],
        ),
        // The power comes back by the end of a `for`. Two parts at once, each with its own moment
        case(
            "two-parts",
            &[("gps", CRASHED, 1), ("imu", CRASHED, 1), ("imu", CRASHED, 4), ("gps", CRASHED, 8)],
            &["2 power_off gps for 3", "4 restart imu", "6 restart imu", "7 power_off imu", "9 power_off reader"],
            &[
                (1, "gps crashed 1, imu crashed 1"),
                (2, "gps off, imu crashed 1"),
                (4, "gps off, imu crashed 4"),
                (5, "imu crashed 4"),
                (6, ""),
                (7, "imu off"),
                (8, "gps crashed 8, imu off"),
                (9, "gps crashed 8, imu off, reader off"),
            ],
        ),
        // Nothing but a plug moves a plug
        case(
            "only-the-plug",
            &[("gps", CRASHED, 2)],
            &["1 unplug gps.uart", "3 restart gps", "4 power_off gps", "5 power_on gps", "6 cut cable", "7 restore cable", "8 restart gps", "9 plug_in gps.uart"],
            &[
                (1, "out gps.uart"),
                (2, "gps crashed 2, out gps.uart"),
                (3, "out gps.uart"),
                (4, "gps off, out gps.uart"),
                (5, "out gps.uart"),
                (6, "out gps.uart, cut"),
                (7, "out gps.uart"),
                (9, ""),
            ],
        ),
        // A second `unplug` changes nothing, and the end of its `for` neither
        case(
            "out-already",
            &[],
            &["1 unplug gps.uart", "2 unplug gps.uart", "3 unplug gps.uart for 2", "7 plug_in gps.uart", "8 unplug gps.uart for 1", "10 unplug reader.uart"],
            &[(1, "out gps.uart"), (7, ""), (8, "out gps.uart"), (9, ""), (10, "out reader.uart")],
        ),
        // `gone` in the last state: the run ends with two parts gone, one of them from its first instant
        case(
            "from-the-start",
            &[("gps", CRASHED, 0), ("imu", CRASHED, 11)],
            &["11 unplug reader.uart"],
            &[(0, "gps crashed 0"), (11, "gps crashed 0, imu crashed 11, out reader.uart")],
        ),
    ];
    // A part that refuses ends the run. Its word is another one than that of the part that crashed before
    let mut refused = case(
        "refused",
        &[("gps", CRASHED, 1), ("imu", CRASHED, 2), ("imu", REFUSED, 4)],
        &["3 unplug gps.uart", "4 restart imu"],
        &[(1, "gps crashed 1"), (2, "gps crashed 1, imu crashed 2"), (3, "gps crashed 1, imu crashed 2, out gps.uart"), (4, "gps crashed 1, imu refused 4, out gps.uart")],
    );
    refused.end = 4;
    all.push(refused);

    // A crash that the user expects
    let mut expected = case("expected", &[("gps", CRASHED, 1)], &[], &[(1, "gps crashed 1")]);
    expected.more = "    expect_crash: [gps]\n";
    all.push(expected);

    // The worked example with a thousand other changes in the instant of the plug: half stand before `gps` in the order of the names, half behind it
    let mut crowd = case("crowd", &[("gps", CRASHED, 9)], &["8 unplug gps.uart for 2"], &[]);
    let idle = || ["early", "late"].into_iter().flat_map(|side| (0..EARLY).map(move |n| format!("{side}{n}")));
    crowd.events.extend(idle().map(|part| format!("8 power_off {part}")));
    let off = idle().map(|part| format!(", {part} off")).collect::<String>();
    crowd.so = vec![(8, format!("out gps.uart{off}")), (9, format!("gps crashed 9, out gps.uart{off}")), (10, format!("gps crashed 9{off}"))];
    all.push(crowd);

    // Three hundred plugs, pulled from the last to the first. The order is that of the written names: `a10.uart` stands before `a2.uart`
    let mut plugs = case("plugs", &[], &[], &[]);
    let mut out = Vec::new();
    for (second, side) in [(1, "b"), (2, "a")] {
        for n in (0..PAIRS).rev() {
            plugs.events.push(format!("{second} unplug {side}{n}.uart"));
            out.push(format!("{side}{n}.uart"));
        }
        out.sort();
        plugs.so.push((second, format!("out {}", out.join(" "))));
    }
    plugs.events.push("3 plug_in b0.uart".into());
    out.retain(|port| port != "b0.uart");
    plugs.so.push((3, format!("out {}", out.join(" "))));
    all.push(plugs);
    all
}

/// The project of a case: `gps` and `imu` in Python, each on a cable to a reader, and more parts if the case names them.
fn project(place: &Place, case: &Case) -> PathBuf {
    let crowd = case.name == "crowd";
    let pairs = case.name == "plugs";
    let mut parts = String::from("  gps: { type: mine/p }\n  imu: { type: mine/p }\n  reader: { type: lib/line-reader }\n  other: { type: lib/line-reader }\n");
    let mut links = String::from("  cable: { cable: lib/serial-cable, ports: [gps.uart, reader.uart] }\n  more: { cable: lib/serial-cable, ports: [imu.uart, other.uart] }\n");
    for n in 0..if crowd { EARLY } else { 0 } {
        parts += &format!("  early{n}: {{ type: lib/line-reader }}\n  late{n}: {{ type: lib/line-reader }}\n");
    }
    for n in 0..if pairs { PAIRS } else { 0 } {
        parts += &format!("  a{n}: {{ type: lib/line-reader }}\n  b{n}: {{ type: lib/line-reader }}\n");
        links += &format!("  c{n}: {{ cable: lib/serial-cable, ports: [a{n}.uart, b{n}.uart] }}\n");
    }
    let mut events = String::new();
    for event in case.events.iter().map(|e| Event::of(e)) {
        let lasts = event.lasts.map_or(String::new(), |t| format!(", for: {t}s"));
        events += &format!("      - {{ at: {}s, {}: {}{lasts} }}\n", event.at, event.verb, event.what);
    }
    let events = if events.is_empty() { events } else { format!("    events:\n{events}") };
    let (name, more) = (case.name, case.more);
    place.write(
        &format!("{name}/project.yaml"),
        &format!("{HEAD}libraries: {{ lib: core, mine: ./parts }}\ncomponents:\n{parts}links:\n{links}scenarios:\n  s:\n    duration: {LENGTH}s\n{more}{events}"),
    );
    place.write(
        &format!("{name}/parts/library.yaml"),
        "format: 1\nkind: library\nname: test/parts\nversion: 0.1.0\nlicense: Apache-2.0\nbehaviours: { p: { launch: python3 behaviours/p.py } }\n",
    );
    place.write(
        &format!("{name}/parts/components/p.yaml"),
        "format: 1\nkind: component\nid: p\nname: P\nsummary: For a test\nplaceholder_values: true\nports: { uart: { type: uart, level: 3.3V, baud: 9600, protocols: [x-text-lines] } }\ndefault_way: model\nways: { model: { kind: model, behaviour: p, modelled: behaviour, checked: not-checked } }\n",
    );
    let plan: Vec<Json> = case.gone.iter().map(|(part, word, at)| json!([part, word, at * SECOND])).collect();
    place.write(
        &format!("{name}/parts/behaviours/p.py"),
        &format!(
            "import mechmesh

PLAN = {}

def build(part):
    def crash():
        raise ValueError('planned')
    for name, word, at in PLAN:
        if name == part.name and at == part.now_ns:
            if word == 'refused':
                raise mechmesh.Refuse('planned')
            crash()
        if name == part.name and at > part.now_ns and word == 'crashed':
            part.at(at, crash)

mechmesh.run(build)
",
            json!(plan)
        ),
    );
    let project = place.0.join(name);
    place.trust(&project, &[(&project.join("parts"), &["python3 behaviours/p.py"])]);
    project
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The small model of the rules, right or wrong

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    /// The facts come from the list of news, which keeps the newest 200 changes of an instant.
    FromTheNewest,
    /// The same with the first 200.
    FromTheFirst,
    PowerOnEndsGone,
    RestartKeepsGone,
    /// A part that is gone again keeps the moment of the first time.
    FirstMoment,
    /// `gone` beside `powered: false`.
    GoneWithoutPower,
    /// `gone` is only hidden while there is no power.
    GoneComesBackWithPower,
    /// A part that is gone stays so when its power goes.
    PowerOffIsNotSeen,
    AlwaysCrashed,
    ExpectedIsNotGone,
    /// The moment of the state in place of the moment of the record.
    MomentOfTheState,
    ForEndsAnOlderUnplug,
    ForNeverEnds,
    SecondUnplugPlugsIn,
    PowerPlugsIn,
    RestartPlugsIn,
    CrashPlugsIn,
    RestorePlugsIn,
    PlugIsACut,
    OtherEndToo,
    EachUnplugCounts,
    OrderOfUnplugging,
    OrderOfNumbers,
    EmptyList,
    EmptyGone,
    OneHundredPlugs,
    OnlyWhilePaused,
    NotAfterTheEnd,
    OneInstantEarly,
    OneInstantLate,
}

const ALL: [Wrong; 30] = {
    use Wrong::*;
    [
        FromTheNewest,
        FromTheFirst,
        PowerOnEndsGone,
        RestartKeepsGone,
        FirstMoment,
        GoneWithoutPower,
        GoneComesBackWithPower,
        PowerOffIsNotSeen,
        AlwaysCrashed,
        ExpectedIsNotGone,
        MomentOfTheState,
        ForEndsAnOlderUnplug,
        ForNeverEnds,
        SecondUnplugPlugsIn,
        PowerPlugsIn,
        RestartPlugsIn,
        CrashPlugsIn,
        RestorePlugsIn,
        PlugIsACut,
        OtherEndToo,
        EachUnplugCounts,
        OrderOfUnplugging,
        OrderOfNumbers,
        EmptyList,
        EmptyGone,
        OneHundredPlugs,
        OnlyWhilePaused,
        NotAfterTheEnd,
        OneInstantEarly,
        OneInstantLate,
    ]
};

#[derive(Clone, Default)]
struct Model {
    wrong: Option<Wrong>,
    off: BTreeSet<String>,
    gone: BTreeMap<String, (&'static str, u64)>,
    /// In the order of unplugging.
    out: Vec<String>,
    cut: bool,
    /// The opposite events that are still to come.
    undo: Vec<(u64, String, String)>,
}

impl Model {
    fn is(&self, wrong: Wrong) -> bool {
        self.wrong == Some(wrong)
    }

    fn all_plugs_of(&mut self, part: &str) {
        self.out.retain(|port| port.split('.').next() != Some(part));
    }

    /// One event. `fresh` gets each part that begins anew.
    fn change(&mut self, now: u64, event: &Event, fresh: &mut BTreeSet<String>) {
        let (what, mut did) = (event.what.clone(), true);
        let opposite = match event.verb.as_str() {
            "power_off" => {
                did = self.off.insert(what.clone());
                if !(self.is(Wrong::GoneWithoutPower) || self.is(Wrong::GoneComesBackWithPower) || self.is(Wrong::PowerOffIsNotSeen)) {
                    self.gone.remove(&what);
                }
                "power_on"
            }
            "power_on" => {
                if self.off.remove(&what) {
                    fresh.insert(what.clone());
                    if !self.is(Wrong::GoneComesBackWithPower) {
                        self.gone.remove(&what);
                    }
                    if self.is(Wrong::PowerPlugsIn) {
                        self.all_plugs_of(&what);
                    }
                } else if self.is(Wrong::PowerOnEndsGone) {
                    self.gone.remove(&what);
                }
                ""
            }
            "restart" => {
                fresh.insert(what.clone());
                if !(self.is(Wrong::RestartKeepsGone) || self.is(Wrong::FirstMoment)) {
                    self.gone.remove(&what);
                }
                if self.is(Wrong::RestartPlugsIn) {
                    self.all_plugs_of(&what);
                }
                ""
            }
            "unplug" => {
                let out = self.out.contains(&what);
                did = !out || self.is(Wrong::ForEndsAnOlderUnplug);
                if out && self.is(Wrong::SecondUnplugPlugsIn) {
                    self.out.retain(|port| *port != what);
                } else if !out || self.is(Wrong::EachUnplugCounts) {
                    self.out.push(what.clone());
                }
                if self.is(Wrong::OtherEndToo) && what == "gps.uart" {
                    self.out.push("reader.uart".into());
                }
                did &= !self.is(Wrong::ForNeverEnds);
                "plug_in"
            }
            "plug_in" => {
                self.out.retain(|port| *port != what);
                ""
            }
            "cut" => {
                self.cut = true;
                "restore"
            }
            "restore" => {
                self.cut = false;
                if self.is(Wrong::RestorePlugsIn) {
                    self.out.clear();
                }
                ""
            }
            verb => panic!("{verb}"),
        };
        if let Some(lasts) = event.lasts.filter(|_| did) {
            self.undo.push((now + lasts, opposite.into(), what));
        }
    }

    fn instant(&mut self, case: &Case, now: u64) {
        let mut fresh = BTreeSet::new();
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.undo).into_iter().partition(|(at, _, _)| *at == now);
        self.undo = later;
        for (at, verb, what) in due {
            self.change(now, &Event { at, verb, what, lasts: None }, &mut fresh);
        }
        let mut events: Vec<Event> = case.events.iter().map(|e| Event::of(e)).filter(|e| e.at == now).collect();
        events.sort_by(|a, b| a.what.cmp(&b.what));
        // The news of plugs that was cut off. The list holds `powered` too, but that fact the session has from elsewhere
        let (all, kept) = (events.len(), 200);
        for (n, event) in events.iter().enumerate() {
            let lost = self.is(Wrong::FromTheNewest) && n + kept < all || self.is(Wrong::FromTheFirst) && n >= kept;
            if !(lost && event.verb == "unplug") {
                self.change(now, event, &mut fresh);
            }
        }
        for (part, word, at) in &case.gone {
            if *at != now || self.off.contains(*part) {
                continue;
            }
            if self.is(Wrong::ExpectedIsNotGone) && case.more.contains(part) || self.is(Wrong::FirstMoment) && self.gone.contains_key(*part) {
                continue;
            }
            let word = if self.is(Wrong::AlwaysCrashed) { CRASHED } else { word };
            self.gone.insert(part.to_string(), (word, now));
            if self.is(Wrong::CrashPlugsIn) {
                self.all_plugs_of(part);
            }
        }
        // `FirstMoment` keeps what was there, but a restart that works ends it
        if self.is(Wrong::FirstMoment) {
            self.gone.retain(|part, _| !fresh.contains(part) || case.gone.iter().any(|g| g.0 == part && g.2 == now));
        }
    }

    fn state(&self, time_ns: u64, phase: &str) -> Json {
        let mut parts = serde_json::Map::new();
        for part in self.off.iter().chain(self.gone.keys()) {
            let off = self.off.contains(part);
            let mut entry = json!({ "powered": !off || self.is(Wrong::PowerOffIsNotSeen) && self.gone.contains_key(part) });
            if let Some((what, at)) = self.gone.get(part).filter(|_| !(off && self.is(Wrong::GoneComesBackWithPower))) {
                entry["gone"] = json!({ "what": what, "time_ns": if self.is(Wrong::MomentOfTheState) { time_ns } else { at * SECOND } });
            } else if self.is(Wrong::EmptyGone) {
                entry["gone"] = Json::Null;
            }
            parts.insert(part.clone(), entry);
        }
        let mut out = self.out.clone();
        if self.is(Wrong::OrderOfNumbers) {
            out.sort_by_key(|port| (port[..1].to_string(), port.split('.').next().unwrap()[1..].parse::<u64>().unwrap_or(0)));
        } else if !self.is(Wrong::OrderOfUnplugging) {
            out.sort();
        }
        if self.is(Wrong::OneHundredPlugs) {
            out.truncate(100);
        }
        let cut = self.cut || self.is(Wrong::PlugIsACut) && out.iter().any(|port| port == "gps.uart");
        let mut state = json!({ "phase": phase, "time_ns": time_ns, "parts": parts, "links": { "cable": { "up": !cut } } });
        if !out.is_empty() || self.is(Wrong::EmptyList) {
            state["unplugged"] = json!(out);
        }
        if self.is(Wrong::OnlyWhilePaused) && phase == "running" || self.is(Wrong::NotAfterTheEnd) && phase == "ended" {
            state = json!({ "phase": phase, "time_ns": time_ns, "links": { "cable": { "up": !cut } } });
        }
        state
    }

    /// The states of a whole run: just before and at each moment, paused and running, and the last one.
    fn run(wrong: Option<Wrong>, case: &Case) -> Vec<Json> {
        let mut now = Model { wrong, ..Model::default() };
        let mut states = vec![];
        now.instant(case, 0);
        states.push(now.state(0, "paused"));
        let moments: Vec<u64> = moments(case).into_iter().collect();
        for (n, at) in moments.iter().enumerate() {
            let mut next = now.clone();
            next.instant(case, at / SECOND);
            states.push(if now.is(Wrong::OneInstantEarly) { &next } else { &now }.state(at - 1, "running"));
            let before = std::mem::replace(&mut now, next);
            states.push(if now.is(Wrong::OneInstantLate) { &before } else { &now }.state(*at, if n % 2 == 0 { "paused" } else { "running" }));
        }
        states.push(now.state(case.end * SECOND, "ended"));
        states
    }
}

/// The control of the tables: the rules as a model agree with all of them, and each wrong one disagrees with at least one.
#[test]
fn the_tables_see_every_wrong_way() {
    let cases = cases();
    for case in &cases {
        judge(case, &Model::run(None, case)).unwrap_or_else(|e| panic!("{}: {e}", case.name));
    }
    let seen = |wrong, case: &&Case| judge(case, &Model::run(Some(wrong), case)).is_err();
    for wrong in ALL {
        let by: Vec<&str> = cases.iter().filter(|case| seen(wrong, case)).map(|case| case.name).collect();
        println!("{wrong:?}: {by:?}");
        assert!(!by.is_empty(), "nothing sees {wrong:?}");
    }
    // The two ways that come to mind first are seen by the example and by the thousand changes
    let by = |wrong, name| seen(wrong, &cases.iter().find(|case| case.name == name).unwrap());
    assert!(by(Wrong::PowerOnEndsGone, "example") && by(Wrong::FromTheNewest, "crowd"));
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The program

/// The moments at which the recording says that a part is gone are those that the case wants, or the table would be about another run.
fn the_case_happened(case: &Case, out: &std::path::Path) {
    let records = records(out);
    let mut found: Vec<(String, String, u64)> =
        of_kind(&records, "life").map(|l| (l["name"].as_str().unwrap().into(), l["what"].as_str().unwrap().into(), l["time_ns"].as_u64().unwrap() / SECOND)).collect();
    let mut wanted: Vec<(String, String, u64)> = case.gone.iter().map(|(part, word, at)| (part.to_string(), word.to_string(), *at)).collect();
    found.sort();
    wanted.sort();
    assert_eq!(found, wanted, "{}", case.name);
}

/// Stops just before each moment and at it. What a step answers, what `state` answers and what comes by itself must all be right.
#[test]
#[ignore = "waits for `gone` and `unplugged` in the state"]
fn step_by_step() {
    let place = Place::new("m3-state-steps");
    let mut wrong = vec![];
    for case in cases() {
        let mut client = Client::new(&place, &project(&place, &case));
        let out = place.0.join(format!("{}-out", case.name));
        let mut states = vec![client.ok(state())];
        assert_eq!((&states[0]["phase"], read(&states[0])), (&json!("ready"), Ok(Facts::default())), "{}: before the start", case.name);
        states.clear();
        client.ok(start("s", json!("max"), true, Some(&out)));
        for at in moments(&case) {
            for to in [at - 1, at] {
                states.push(client.ok(json!({ "step": { "to_ns": to } })));
                states.push(client.ok(state()));
            }
            // The end of a `for` that ends nothing is no instant. Where the table has a line there is one
            let there = states.last().unwrap()["time_ns"].as_u64().unwrap();
            assert!(there == at || there < at && case.so.iter().all(|(from, _)| from * SECOND != at), "{}: {there} in place of {at}", case.name);
        }
        if case.end == LENGTH {
            client.ok(json!({ "resume": {} }));
        }
        states.push(client.ended());
        states.push(client.ok(state()));
        assert_eq!((&states.last().unwrap()["phase"], &states.last().unwrap()["time_ns"]), (&json!("ended"), &json!(case.end * SECOND)), "{}", case.name);
        // The state before the first instant is that of time 0 before its end
        states.extend(client.of_kind("state").into_iter().filter(|s| s["time_ns"] != 0));
        the_case_happened(&case, &out);
        if let Err(e) = judge(&case, &states) {
            wrong.push(format!("{}: {e}", case.name));
        }
    }
    assert!(wrong.is_empty(), "{} cases:\n{}", wrong.len(), wrong.join("\n"));
}

/// The same while the run goes on: ten seconds of the run in one of the PC, and questions all the time.
#[test]
#[ignore = "waits for `gone` and `unplugged` in the state"]
fn while_it_runs() {
    let place = Place::new("m3-state-runs");
    for case in cases() {
        let mut client = Client::new(&place, &project(&place, &case));
        client.ok(start("s", json!(10), false, None));
        let mut states = vec![];
        while states.last().is_none_or(|s: &Json| s["phase"] != "ended") {
            states.push(client.ok(state()));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        states.push(client.ended());
        states.extend(client.of_kind("state"));
        states.retain(|s| s["phase"] != "ready" && s["time_ns"] != 0);
        judge(&case, &states).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let busy = states.iter().filter(|s| s["phase"] == "running" && read(s).unwrap() != Facts::default()).count();
        assert!(busy > 0, "{}: {} states, and none was asked for while there was something to say", case.name, states.len());
    }
}

/// An answer to `act` is no change yet. The next instant is.
#[test]
#[ignore = "waits for `act`, and for `gone` and `unplugged` in the state"]
fn by_hand() {
    let place = Place::new("m3-state-hand");
    let case = case("hand", &[("gps", CRASHED, 1)], &[], &[]);
    let mut client = Client::new(&place, &project(&place, &case));
    client.ok(start("s", json!("max"), true, None));
    client.ok(json!({ "step": { "to_ns": SECOND } }));
    let mut before = facts("gps crashed 1");
    for (event, after) in [
        (json!({ "unplug": "gps.uart" }), "gps crashed 1, out gps.uart"),
        (json!({ "power_on": "gps" }), "gps crashed 1, out gps.uart"),
        (json!({ "unplug": "reader.uart" }), "gps crashed 1, out gps.uart reader.uart"),
        (json!({ "restart": "gps" }), "out gps.uart reader.uart"),
        (json!({ "plug_in": "gps.uart" }), "out reader.uart"),
        (json!({ "power_off": "gps" }), "gps off, out reader.uart"),
    ] {
        let at = client.ok(json!({ "act": event }))["at_ns"].clone();
        assert_eq!(read(&client.ok(state())), Ok(before.clone()), "{event} was only asked for");
        let there = client.ok(json!({ "step": { "to_ns": at } }));
        let after = facts(after);
        assert!(there["time_ns"] == at || before == after, "{event}: {} in place of {at}", there["time_ns"]);
        assert_eq!(read(&there), Ok(after.clone()), "{event}");
        before = after;
    }
}

/// A run knows nothing of the one before it, also if that one was stopped.
#[test]
#[ignore = "waits for `gone` and `unplugged` in the state"]
fn a_run_begins_with_nothing() {
    let place = Place::new("m3-state-again");
    let case = case("again", &[("gps", CRASHED, 2)], &["1 unplug gps.uart"], &[(1, "out gps.uart"), (2, "gps crashed 2, out gps.uart")]);
    let mut client = Client::new(&place, &project(&place, &case));
    for stop in [true, false, false] {
        client.ok(start("s", json!("max"), true, None));
        let mut states = vec![client.ok(state())];
        for to in [SECOND - 1, SECOND, 2 * SECOND] {
            states.push(client.ok(json!({ "step": { "to_ns": to } })));
        }
        client.ok(if stop { json!({ "stop": {} }) } else { json!({ "resume": {} }) });
        client.events.clear();
        while states.last().unwrap()["phase"] != "ended" {
            states.push(client.ok(state()));
        }
        judge(&case, &states).unwrap();
    }
}

/// A part that does not answer ends the run. The last state says which part it was.
#[test]
#[ignore = "waits for `gone` and `unplugged` in the state"]
fn the_part_that_ended_the_run() {
    let place = Place::new("m3-state-hangs");
    let code = "    def hang():\n        while True: pass\n    part.at(mechmesh.SECOND, hang)";
    let project = place.python_part("hangs", code, "time: { freeze_limit: 1500ms }\nscenarios: { s: { duration: 2s } }");
    let mut client = Client::new(&place, &project);
    client.ok(start("s", json!("max"), false, None));
    let end = client.ended();
    assert_eq!((&end["reason"], &end["parts"]["p"]), (&json!("no-answer"), &json!({ "powered": true, "gone": { "what": "no-answer", "time_ns": SECOND } })));
    assert_eq!(client.ok(state())["parts"], end["parts"]);
}
