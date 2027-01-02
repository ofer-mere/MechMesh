//! What the outputs of a built-in part show when a life of it begins. All built-in parts that there are, with the same rules.
//!
//! **The rule:** when a life begins, the first one at 0 as well as a later one after a restart or after power came back, every output shows its start
//! value in that instant, and not at the next arrival. Nothing of an ended life stays visible. An output that has nothing to show yet, as the last
//! complete line of `serial-stream`, starts with the empty text. What an output shows while there is no power is not looked at here.
//!
//! The start values stand in [`scenes`], and are those that the tests of each part give: `m3_speed_drive.rs`, `m3_ethernet_switch.rs` and
//! `m3_stand_in.rs`. `contact` and `registers` have no outputs, and must have none in a later life either.
//!
//! The wrong parts are the real ones behind a [`Shell`] that changes what they say about their outputs. Behind the right shell every part keeps the
//! rules, also before it does so by itself.

mod m3_rig;

use m3_rig::*;
use mm_contract::*;
use mm_types::{BitRate, Count, ExactDecimal};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// One part, what its outputs show at the beginning of a life, and a life in which some of them become another value.
struct Scene {
    start: Start,
    first: BTreeMap<String, Value>,
    /// The times count from the beginning of the life. All is over before [`LIFE`].
    feed: Vec<(u64, In)>,
    /// These have another value at the end of it.
    moved: Vec<&'static str>,
}

/// How long a life is in these tests.
const LIFE: u64 = 2 * S;

fn values<const N: usize>(all: [(&str, Value); N]) -> BTreeMap<String, Value> {
    all.into_iter().map(|(name, value)| (name.to_string(), value)).collect()
}

fn bytes(at: u64, data: &str) -> (u64, In) {
    item(at, "uart", Item::Bytes(Bytes::new(data.as_bytes().to_vec(), None, None)))
}

fn serial_stream() -> Scene {
    let mut s = start("serial-stream");
    s.ports.insert("uart".into(), PortSpec::new("uart", true, None));
    let first = values([("bytes_received", whole(0)), ("lines_received", whole(0)), ("last_line", "".into())]);
    Scene { start: s, first, feed: vec![bytes(S, "hello\n"), bytes(S + S / 2, "world\n")], moved: vec!["bytes_received", "lines_received", "last_line"] }
}

/// The same, and it sends a line twice a second, the first in the instant in which its life begins. What it sends is no reason to say less.
fn serial_stream_that_sends() -> Scene {
    let mut scene = serial_stream();
    let mut message = MessageSpec::new("uart", "x-text-lines");
    message.sends.insert("line".into(), ExactDecimal::parse("2").unwrap());
    scene.start.messages.insert("lines".into(), message);
    scene.start.settings.insert("line".into(), "mine".into());
    scene
}

fn ethernet_switch() -> Scene {
    let mut s = start("ethernet-switch");
    s.settings.insert("forget_after".into(), whole(300 * S as i64));
    s.settings.insert("table_size".into(), whole(1024));
    for port in ["p1", "p2"] {
        let line = EthernetLine::new(BitRate::new(1_000_000_000).unwrap(), "02:00:00:00:00:01");
        s.ports.insert(port.into(), PortSpec::new("1000base-t", true, Some(Line::Ethernet(line))));
    }
    let lost = |at, count: u32| item(at, "p1", Item::Report(What::QueueFull { count: Count::from(count) }));
    let feed = vec![lost(S, 3), lost(S + S / 2, 2)];
    Scene { start: s, first: values([("dropped", whole(0))]), feed, moved: vec!["dropped"] }
}

/// The contact is closed 1 us after the beginning, so the drive is no longer stopped. Then it gets a command each 10 ms for a second and a half.
fn speed_drive() -> Scene {
    let mut s = start("speed-drive");
    for (key, value) in [("node_id", whole(1)), ("command_timeout", whole(S as i64)), ("acceleration", dec("3600")), ("replace", true.into())] {
        s.settings.insert(key.into(), value);
    }
    let bus = Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), Count::from(15)));
    s.ports.insert("can".into(), PortSpec::new("can", true, Some(bus)));
    let mut stop = SignalLine::new(PinRole::Input);
    (stop.pull, stop.stops_at) = (Some(Pull::Down), Some(StopsAt::Low));
    s.ports.insert("stop".into(), PortSpec::new("gpio", true, Some(Line::Signal(stop))));
    let mut message = MessageSpec::new("can", "x-placeholder");
    message.sends.insert("State".into(), ExactDecimal::parse("1").unwrap());
    s.messages.insert("drive".into(), message);
    let command = |at: u64| item(at, "can", Item::Can(Can::new(OfferedCan::new(0x201, [1, 0x10, 0x0E]), t(at), t(at + 147 * US))));
    let mut feed = vec![level(US, "stop", Level::High)];
    feed.extend((50..150).map(|k| command(k * 10 * MS + 145 * US)));
    let first = values([("position", dec("0")), ("velocity", dec("0")), ("enabled", false.into()), ("stopped", true.into()), ("late", true.into())]);
    Scene { start: s, first, feed, moved: vec!["position", "velocity", "enabled", "stopped", "late"] }
}

/// `lamp` drives, `button` reads and has a pull up. Everything that it sends by itself comes a second after the beginning.
fn stand_in() -> Scene {
    let mut s = start("stand-in");
    let mut reads = SignalLine::new(PinRole::Input);
    reads.pull = Some(Pull::Up);
    let can = Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), Count::from(15)));
    for (name, class, line) in
        [("can0", "can", Some(can)), ("lamp", "gpio", Some(Line::Signal(SignalLine::new(PinRole::Output)))), ("button", "gpio", Some(Line::Signal(reads))), ("uart", "uart", None)]
    {
        s.ports.insert(name.into(), PortSpec::new(class, true, line));
    }
    let at = || Some(When::At(vec![t(S)]));
    let entries = [
        ("frame", StandInEntry::new("can0", at(), StandInDoes::Can(OfferedCan::new(5, [1])))),
        ("light", StandInEntry::new("lamp", at(), StandInDoes::Level(Level::High))),
        ("text", StandInEntry::new("uart", at(), StandInDoes::Bytes(Data::new(*b"hi")))),
    ];
    s.payload = Some(Payload::StandIn { entries: entries.into_iter().map(|(n, e)| (n.to_string(), e)).collect() });
    let mut first = values([("lamp.level", "open".into()), ("button.level", "high".into())]);
    for port in ["can0", "lamp", "button", "uart"] {
        first.extend(["sent", "received", "errors"].map(|what| (format!("{port}.{what}"), whole(0))));
    }
    let feed = vec![bytes(S, "abc"), level(S, "button", Level::Low), item(S + MS, "can0", Item::Report(What::QueueFull { count: Count::from(3) }))];
    let moved = vec!["lamp.level", "button.level", "can0.sent", "can0.errors", "uart.sent", "uart.received", "lamp.sent", "button.received"];
    Scene { start: s, first, feed, moved }
}

fn contact() -> Scene {
    let mut s = start("contact");
    s.settings.insert("closes_to".into(), "high".into());
    s.settings.insert("pressed".into(), false.into());
    s.ports.insert("contact".into(), PortSpec::new("dry-contact", true, Some(Line::Signal(SignalLine::new(PinRole::Output)))));
    Scene { start: s, first: BTreeMap::new(), feed: vec![setting(S, "pressed", true.into())], moved: vec![] }
}

/// One register that can be written, and somebody writes it.
fn registers() -> Scene {
    let mut s = start("registers");
    s.ports.insert("i2c".into(), PortSpec::new("i2c", true, Some(Line::I2c(I2cLine::target(0x68)))));
    let mut register = Register::new(0x20, 1, Access::ReadWrite);
    register.reset = Some(Count::from(0x11));
    s.payload = Some(Payload::Registers(Registers::new(vec!["i2c".into()], ByteOrder::HighByteFirst, [("one".to_string(), register)].into())));
    let request = OfferedRequest::new(Count::from(1), 0x68, [0x20, 5], 0);
    let feed = vec![item(S, "i2c", Item::Request(Request::new(request, t(S - 200 * US), t(S))))];
    Scene { start: s, first: BTreeMap::new(), feed, moved: vec![] }
}

const ALL: [fn() -> Scene; 6] = [serial_stream, ethernet_switch, speed_drive, stand_in, contact, registers];

/// The start of this life of the part at this moment.
fn life(scene: &Scene, life: u32, at: u64, offset: u64) -> Start {
    let mut s = scene.start.clone();
    (s.at, s.life, s.start_offset, s.until) = (t(at), Count::from(life), t(offset), t(at + 1));
    s
}

fn later(feed: &[(u64, In)], by: u64) -> Vec<(u64, In)> {
    // The times inside of an item do not matter to a part that only counts it
    feed.iter().map(|(at, what)| (at + by, what.clone())).collect()
}

/// What somebody sees at the end of the instant `at`, who keeps the last value of each output, as a recording does. The lives in their order.
fn seen(lives: &[Log], at: u64) -> BTreeMap<String, Value> {
    lives.iter().flat_map(|log| &log.outputs).filter(|(time, ..)| *time <= at).map(|(_, name, value)| (name.clone(), value.clone())).collect()
}

// ---- the rules --------------------------------------------------------------------------------------------------------------------------

/// In the instant in which a life begins all outputs are there with their start values, and no others. Also with a start offset, which delays only
/// the rhythm. As long as nothing happens, nothing changes.
fn all_at_once(make: Make, scene: &Scene) {
    for (n, at, offset) in [(0, 0, 0), (0, 0, 5 * MS), (1, 2 * S, 0), (1, 2 * S + 500 * MS, 5 * MS), (7, 3 * S + 1, 0)] {
        let log = [play(make(), &life(scene, n, at, offset), &[], at + 400 * MS)];
        for look in [at, at + 400 * MS] {
            assert_eq!(seen(&log, look), scene.first, "life {n} from {at} ns with the offset {offset} ns, seen at {look} ns");
        }
    }
}

/// A second life shows at every moment what the first one showed after the same time, and until something happens to it that is the beginning.
fn nothing_of_the_life_before(make: Make, scene: &Scene) {
    let one = play(make(), &life(scene, 0, 0, 0), &scene.feed, LIFE - 1);
    let before = seen(std::slice::from_ref(&one), LIFE - 1);
    for name in &scene.moved {
        assert_ne!(before[*name], scene.first[*name], "{name}: this life shows nothing");
    }
    // At once, as after a restart, and later, as after power came back
    for begin in [LIFE, LIFE + 500 * MS] {
        let two = play(make(), &life(scene, 1, begin, 0), &later(&scene.feed, begin), begin + LIFE - 1);
        let lives = [one.clone(), two];
        assert_eq!(seen(&lives, LIFE - 1), before);
        assert_eq!(seen(&lives, begin), scene.first, "in the instant {begin} ns");
        for after in [1, US, MS, S - 1, S, S + MS, LIFE - 1] {
            assert_eq!(seen(&lives, begin + after), seen(&lives[..1], after), "{after} ns after {begin} ns");
        }
    }
}

/// Worked out by hand for the serial block: 6 bytes arrive at 1 s, a new life begins at 2 s or at 2.5 s, 6 other bytes arrive at 3 s, or nothing.
fn the_example(make: Make, scene: &Scene) {
    let show = |bytes: i64, lines: i64, last: &str| values([("bytes_received", whole(bytes)), ("lines_received", whole(lines)), ("last_line", last.into())]);
    let one = play(make(), &life(scene, 0, 0, 0), &[bytes(S, "hello\n")], 2 * S - 1);
    for begin in [2 * S, 2 * S + 500 * MS] {
        let two = play(make(), &life(scene, 1, begin, 0), &[bytes(3 * S, "world\n")], 5 * S);
        let silent = play(make(), &life(scene, 1, begin, 0), &[], 5 * S);
        let lives = [one.clone(), two];
        for (at, expected) in [
            (0, show(0, 0, "")),
            (S - 1, show(0, 0, "")),
            (S, show(6, 1, "hello")),
            (2 * S - 1, show(6, 1, "hello")),
            (begin, show(0, 0, "")),
            (3 * S - 1, show(0, 0, "")),
            (3 * S, show(6, 1, "world")),
        ] {
            assert_eq!(seen(&lives, at), expected, "at {at} ns, second life from {begin} ns");
        }
        assert_eq!(seen(&[one.clone(), silent], 5 * S), show(0, 0, ""));
    }
}

/// Half a line from the life before does not become a part of the first line of the new one.
fn half_a_line(make: Make, scene: &Scene) {
    let one = play(make(), &life(scene, 0, 0, 0), &[bytes(S, "hel")], 2 * S - 1);
    let two = play(make(), &life(scene, 1, 2 * S, 0), &[bytes(3 * S, "lo\n")], 4 * S);
    assert_eq!(seen(&[one, two], 4 * S), values([("bytes_received", whole(3)), ("lines_received", whole(1)), ("last_line", "lo".into())]));
}

/// A part says only what changed. So an empty line as the first one counts, and the last line, which was the empty text, is not said again.
fn an_empty_first_line(make: Make, scene: &Scene) {
    let log = play(make(), &life(scene, 1, 2 * S, 0), &[bytes(3 * S, "\n")], 4 * S);
    let said: Vec<_> = log.outputs.iter().filter(|(at, ..)| *at > 2 * S).map(|(at, name, value)| (*at, name.as_str(), value.clone())).collect();
    assert_eq!(said, [(3 * S, "bytes_received", whole(1)), (3 * S, "lines_received", whole(1))]);
}

type SceneRule = fn(Make, &Scene);

const FOR_ALL: [SceneRule; 2] = [all_at_once, nothing_of_the_life_before];
const FOR_THE_STREAM: [SceneRule; 3] = [the_example, half_a_line, an_empty_first_line];

fn rules(scene: &Scene) -> Vec<SceneRule> {
    let stream = scene.start.behaviour == "serial-stream";
    FOR_ALL.into_iter().chain(FOR_THE_STREAM.into_iter().filter(|_| stream)).collect()
}

// ---- the parts -------------------------------------------------------------------------------------------------------------------------

mod product {
    use super::*;

    fn keeps_the_rules(scene: Scene) {
        let behaviour = scene.start.behaviour.clone();
        let real = || mm_parts::make(&behaviour).unwrap();
        for rule in rules(&scene) {
            rule(&real, &scene);
        }
    }

    #[test]
    #[ignore = "waits for the start values of serial-stream"]
    fn serial_stream() {
        keeps_the_rules(super::serial_stream());
    }
    #[test]
    #[ignore = "waits for the start values of serial-stream"]
    fn serial_stream_that_sends() {
        keeps_the_rules(super::serial_stream_that_sends());
    }
    #[test]
    fn ethernet_switch() {
        keeps_the_rules(super::ethernet_switch());
    }
    #[test]
    fn speed_drive() {
        keeps_the_rules(super::speed_drive());
    }
    #[test]
    fn stand_in() {
        keeps_the_rules(super::stand_in());
    }
    #[test]
    fn contact() {
        keeps_the_rules(super::contact());
    }
    #[test]
    fn registers() {
        keeps_the_rules(super::registers());
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    /// The outputs come with the first thing that happens.
    SilentAtTheStart,
    /// The same, but only in a later life.
    SilentInALaterLife,
    /// The same, but only at 0.
    SilentAtZero,
    /// Silent when its rhythm begins later.
    SilentWithAnOffset,
    /// One of the outputs is forgotten at the start.
    ForgetsOne,
    /// Numbers start at 1, texts as `none`, switches the other way round.
    AnotherValue,
    /// A later life begins with what the one before showed last.
    GoesOnWithTheOld,
    /// A later life begins right, and with the first change the old values are back.
    OldValuesComeBack,
    /// The bytes of a line that was not complete are the beginning of the first line of the next life. Only for the serial block.
    KeepsHalfALine,
    /// It says an output that its definition does not have.
    OneTooMany,
    /// It says everything in each turn.
    SaysAllAgain,
}

/// A real part, and what it says of its outputs made right, or wrong in one way.
struct Shell {
    wrong: Wrong,
    inner: Box<dyn Part>,
    first: BTreeMap<String, Value>,
    /// What this life has said, and what it must still say.
    said: BTreeMap<String, Value>,
    owes: BTreeMap<String, Value>,
    life: u64,
    /// What all lives of this part have shown last, and the bytes of the last line that was not complete. A right part has nothing like it.
    last: Arc<Mutex<BTreeMap<String, Value>>>,
    half: Arc<Mutex<Vec<u8>>>,
}

fn another(value: &Value) -> Value {
    match value {
        Value::Whole(_) => whole(1),
        Value::Decimal(_) => dec("1"),
        v if *v == true.into() => false.into(),
        v if *v == false.into() => true.into(),
        _ => "none".into(),
    }
}

impl Shell {
    fn say(&mut self, now: mm_types::Time, turn: Turn, is_start: bool) -> Turn {
        let Turn::Done(mut done) = turn;
        let mut new: BTreeMap<String, Value> = std::mem::take(&mut done.outputs).into_iter().map(|o| (o.name, o.value)).collect();
        let (wrong, later) = (self.wrong, self.life > 0);
        if is_start {
            for (name, value) in &self.first {
                new.entry(name.clone()).or_insert(value.clone());
            }
            match wrong {
                Wrong::AnotherValue => new.values_mut().for_each(|v| *v = another(v)),
                Wrong::GoesOnWithTheOld if later => new.extend(self.last.lock().unwrap().clone()),
                Wrong::OldValuesComeBack if later => self.owes = self.last.lock().unwrap().clone(),
                Wrong::OneTooMany => _ = new.insert("life".into(), whole(self.life as i64)),
                Wrong::ForgetsOne => _ = new.pop_last(),
                _ => {}
            }
            let silent = wrong == Wrong::SilentAtTheStart || wrong == Wrong::SilentInALaterLife && later || wrong == Wrong::SilentAtZero && !later;
            if silent {
                self.owes = std::mem::take(&mut new);
            }
        } else {
            let owes = std::mem::take(&mut self.owes);
            for (name, value) in owes {
                if wrong == Wrong::OldValuesComeBack {
                    new.insert(name, value);
                } else {
                    new.entry(name).or_insert(value);
                }
            }
            if wrong == Wrong::SaysAllAgain {
                for (name, value) in &self.said {
                    new.entry(name.clone()).or_insert(value.clone());
                }
            } else {
                new.retain(|name, value| self.said.get(name) != Some(value));
            }
        }
        self.said.extend(new.clone());
        self.last.lock().unwrap().extend(new.clone());
        done.outputs = new.into_iter().map(|(name, value)| Output::new(now, name, value)).collect();
        // The order in which the serial block says them
        done.outputs.sort_by_key(|o| o.name == "last_line");
        Turn::Done(done)
    }
}

impl Part for Shell {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        self.life = start.life.get();
        let turn = self.inner.start(start)?;
        let turn = self.say(start.at, turn, true);
        if self.wrong == Wrong::SilentWithAnOffset && start.start_offset.ns() > 0 {
            let Turn::Done(mut done) = turn;
            done.outputs.clear();
            return Ok(Turn::Done(done));
        }
        Ok(turn)
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let mut advance = advance.clone();
        if self.wrong == Wrong::KeepsHalfALine {
            for arrival in &mut advance.arrivals {
                let Item::Bytes(bytes) = &arrival.item else { continue };
                let mut half = self.half.lock().unwrap();
                let data = if self.life > 0 { [std::mem::take(&mut *half), bytes.data.clone()].concat() } else { bytes.data.clone() };
                *half = data.rsplit(|b| *b == b'\n').next().unwrap().to_vec();
                arrival.item = Item::Bytes(Bytes::new(data, None, None));
            }
        }
        let turn = self.inner.advance(&advance);
        self.say(advance.time, turn, false)
    }
}

/// Every life of one part gets a new shell. Only `last` and `half` outlive them.
fn shell(scene: &Scene, wrong: Wrong) -> impl Fn() -> Box<dyn Part> {
    let (behaviour, first, last, half) = (scene.start.behaviour.clone(), scene.first.clone(), Arc::default(), Arc::default());
    move || {
        let inner = mm_parts::make(&behaviour).unwrap();
        let (said, owes) = (BTreeMap::new(), BTreeMap::new());
        Box::new(Shell { wrong, inner, first: first.clone(), said, owes, life: 0, last: Arc::clone(&last), half: Arc::clone(&half) })
    }
}

fn caught(rule: SceneRule, scene: &Scene, wrong: Wrong) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rule(&shell(scene, wrong), scene))).is_err()
}

#[test]
fn behind_the_right_shell_every_part_passes_and_every_wrong_one_is_caught() {
    use Wrong::*;
    for scene in ALL.map(|scene| scene()) {
        let name = &scene.start.behaviour;
        for rule in rules(&scene) {
            rule(&shell(&scene, Nothing), &scene);
        }
        let mut cases: Vec<(Wrong, SceneRule)> = vec![(OneTooMany, all_at_once)];
        if !scene.first.is_empty() {
            cases.extend([SilentAtTheStart, SilentInALaterLife, SilentAtZero, SilentWithAnOffset, ForgetsOne, AnotherValue].map(|wrong| (wrong, all_at_once as SceneRule)));
            cases.extend([SilentInALaterLife, GoesOnWithTheOld, OldValuesComeBack].map(|wrong| (wrong, nothing_of_the_life_before as SceneRule)));
        }
        if name == "serial-stream" {
            cases.extend([SilentAtTheStart, SilentInALaterLife, GoesOnWithTheOld, AnotherValue].map(|wrong| (wrong, the_example as SceneRule)));
            cases.extend([(OldValuesComeBack, the_example as SceneRule), (KeepsHalfALine, half_a_line), (SaysAllAgain, an_empty_first_line)]);
        }
        for (wrong, rule) in cases {
            assert!(caught(rule, &scene, wrong), "{name}: {wrong:?} was not caught");
        }
    }
}
