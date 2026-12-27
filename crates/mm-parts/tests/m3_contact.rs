//! The contact, behaviour `contact`: design of milestone 3, part 3.3. "Closed drives the level of `closes_to`, open gives `open`. The setting
//! `pressed` opens it. It acts in the instant of the event."
//!
//! **The names:** port `contact`; settings `pressed` (a switch) and `closes_to` (the text `high` or `low`). No outputs, no faults.

mod m3_rig;

use m3_rig::*;
use mm_contract::*;

fn contact(closes_to: &str, pressed: bool) -> Start {
    let mut s = start("contact");
    s.settings.insert("closes_to".into(), closes_to.into());
    s.settings.insert("pressed".into(), pressed.into());
    s.ports.insert("contact".into(), PortSpec::new("dry-contact", true, Some(Line::Signal(SignalLine::new(PinRole::Output)))));
    s
}

/// What the pin puts on its wire at the end of this instant. A pin that has said nothing yet drives nothing. Saying the same level again is
/// allowed and changes nothing, so it is not looked at.
fn drives(log: &Log, at: u64) -> Level {
    assert_eq!(log.names(), [""; 0], "it has no outputs");
    let last = log.sent.iter().rfind(|(t, ..)| *t <= at);
    match last {
        None => Level::Open,
        Some((_, port, Offer::Level(level))) if port == "contact" => *level,
        other => panic!("{other:?}"),
    }
}

/// Closed at the beginning, so its level is there from the first instant on, whatever its start offset is; open while it is pressed.
fn pressed_and_released(make: Make) {
    for (closes_to, level) in [("high", Level::High), ("low", Level::Low)] {
        let mut s = contact(closes_to, false);
        s.start_offset = t(5 * MS);
        let log = play(make(), &s, &[setting(S, "pressed", true.into()), setting(2 * S, "pressed", false.into())], 3 * S);
        let seen = [0, S - 1, S, 2 * S - 1, 2 * S, 3 * S].map(|at| drives(&log, at));
        assert_eq!(seen, [level, level, Level::Open, Level::Open, level, level], "{closes_to}");
    }
}

/// The value at the beginning counts, and an event of time 0 comes before it says anything.
fn pressed_from_the_beginning(make: Make) {
    let log = play(make(), &contact("high", true), &[setting(S, "pressed", false.into())], S);
    assert_eq!([0, S - 1, S].map(|at| drives(&log, at)), [Level::Open, Level::Open, Level::High]);
    let mut s = contact("high", false);
    s.changes = vec![Change::Part(PartChange::Setting { key: "pressed".into(), value: true.into() })];
    let log = play(make(), &s, &[], S);
    assert_eq!(drives(&log, 0), Level::Open);
}

mod product {
    use super::*;

    fn real() -> Box<dyn Part> {
        mm_parts::make("contact").unwrap()
    }

    #[test]
    #[ignore = "waits for W6"]
    fn pressed_and_released() {
        super::pressed_and_released(&real);
    }
    #[test]
    #[ignore = "waits for W6"]
    fn pressed_from_the_beginning() {
        super::pressed_from_the_beginning(&real);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrong {
    Nothing,
    AlwaysHigh,
    OpenIsLow,
    WaitsForItsOffset,
    StartsClosed,
    IgnoresChangesAtTheStart,
}

struct Model {
    wrong: Wrong,
    closes_to: Level,
    pressed: bool,
}

impl Model {
    fn change(&mut self, change: &Change) {
        if let Change::Part(PartChange::Setting { key, value }) = change {
            assert_eq!(key, "pressed");
            self.pressed = *value == true.into();
        }
    }
    fn say(&self, now: mm_types::Time) -> Turn {
        let open = if self.wrong == Wrong::OpenIsLow { Level::Low } else { Level::Open };
        let mut done = Done::new(ME, Next::OnlyOnArrival);
        done.sent.push(Sending::new("contact", now, Offer::level(if self.pressed { open } else { self.closes_to })));
        Turn::Done(done)
    }
}

impl Part for Model {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        self.closes_to = if start.settings["closes_to"] == "low".into() && self.wrong != Wrong::AlwaysHigh { Level::Low } else { Level::High };
        self.pressed = start.settings["pressed"] == true.into() && self.wrong != Wrong::StartsClosed;
        if self.wrong != Wrong::IgnoresChangesAtTheStart {
            start.changes.iter().for_each(|c| self.change(c));
        }
        if self.wrong == Wrong::WaitsForItsOffset && start.start_offset.ns() > 0 {
            return Ok(Turn::Done(Done::new(ME, Next::Wake(start.start_offset))));
        }
        Ok(self.say(start.at))
    }
    fn advance(&mut self, advance: &Advance) -> Turn {
        advance.changes.iter().for_each(|c| self.change(c));
        self.say(advance.time)
    }
}

fn model(wrong: Wrong) -> impl Fn() -> Box<dyn Part> {
    move || Box::new(Model { wrong, closes_to: Level::Open, pressed: false })
}

#[test]
fn a_right_contact_passes_and_every_wrong_one_is_caught() {
    pressed_and_released(&model(Wrong::Nothing));
    pressed_from_the_beginning(&model(Wrong::Nothing));
    let cases: [(Wrong, Rule); 5] = [
        (Wrong::AlwaysHigh, pressed_and_released),
        (Wrong::OpenIsLow, pressed_and_released),
        (Wrong::WaitsForItsOffset, pressed_and_released),
        (Wrong::StartsClosed, pressed_from_the_beginning),
        (Wrong::IgnoresChangesAtTheStart, pressed_from_the_beginning),
    ];
    for (wrong, rule) in cases {
        assert!(catches(rule, &model(wrong)), "{wrong:?} was not caught");
    }
}
