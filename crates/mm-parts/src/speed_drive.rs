//! The block `speed-drive`: a motor drive on a bus. It takes a wanted speed and says its speed and position.
//!
//! **It moves no body.** Its speed and position are what the drive itself computes from its commands; load, inertia and following error are not
//! modelled, and the ramp is the set-point of the drive, never the way in which a machine stops.
//!
//! **It works on a grid of 1 ms,** which begins at its start offset. At each point of the grid, in this order: it takes what arrived up to now (the
//! last command counts); it decides `enabled`; it moves the speed towards its target by at most one step; it adds the speed to the position. Whole
//! numbers only. It does the points that have passed when it is called, so the result does not depend on how often that is. It asks to be called
//! at the beats of its message, at the first point after something reached it, and at the point at which something changes by time alone.
//!
//! **Enabled** is a drive whose last command says so and was taken less than `command_timeout` ago, whose stop input does not have the stop level,
//! and that holds no stop. A **stop is held** as soon as the drive would be enabled without the stop input, whether it was turning or not: a
//! machine must not start because somebody lets go of a button. Only a command with enable = 0 ends it, taken at a point at which the input does
//! not have the stop level. A missing command is not held: the next one ends it.
//!
//! | Kind | Name | |
//! |---|---|---|
//! | Port | of the message `State` | The bus: see the module `drive_messages` for the layout |
//! | Port | `stop` | An input pin. Its line says its pull, and at which level it stops |
//! | Setting | `node_id` | 0 to 127 |
//! | Setting | `command_timeout`, `acceleration` (deg/s2), `replace` | A change counts from the next point on. `replace`: a waiting state message is thrown away for the new one |
//! | Fault | `silent` | It sends nothing and still obeys |
//! | Output | `position` (deg), `velocity` (deg/s), `enabled`, `stopped`, `late` | As of the last point |
//!
//! **Not modelled:** a press shorter than 1 ms can be missed.

use crate::common::{Settings, Shown, advanced, decimal, nearest, started, switch, whole};
use crate::cyclic::Cyclic;
use crate::drive_messages::{self, Command, LARGEST_NODE, State};
use mm_contract::{Advance, Change, Done, Item, Level, Line, Next, Offer, Part, PartChange, PartId, Pull, Refuse, Sending, Start, StopsAt, TimedText, Turn, Value, What};
use mm_types::{Decimal, Rhythm, Time};

/// The name of the message that it sends, in the definition.
const STATE: &str = "State";
const STOP: &str = "stop";
/// The distance of two points of the grid.
const POINT: u64 = 1_000_000;
/// More than any difference of two speeds, so a larger step says the same.
const LARGEST_STEP: i128 = 10_000_000_000;

pub struct SpeedDrive {
    settings: Settings,
    node: u32,
    bus: String,
    beats: Cyclic,
    silent: bool,
    timeout: u64,
    /// The largest change of the speed for one point.
    step: i64,
    replace: bool,
    stops_at: Level,
    /// Of the stop input, as it is now.
    level: Level,
    /// The next point of the grid that is not done.
    point: Time,
    /// Something changed that the next point must see.
    look: bool,
    /// Arrived and not taken yet.
    waiting: Option<Command>,
    /// The last one that was taken, and when.
    taken: Option<(Command, Time)>,
    held: bool,
    state: State,
    shown: Shown,
}

impl SpeedDrive {
    fn new(start: &Start) -> Result<SpeedDrive, String> {
        let bus = start.messages.values().find_map(|message| Some((&message.port, *message.sends.get(STATE)?)));
        let (bus, rate) = bus.ok_or_else(|| format!("this part needs a message {STATE} that it sends"))?;
        if !start.ports.contains_key(bus) {
            return Err(format!("the message {STATE} goes over the port {bus}, which this part does not have"));
        }
        let stop = start.ports.get(STOP).ok_or_else(|| format!("this part needs a port called {STOP}"))?;
        let Some(Line::Signal(line)) = &stop.line else { return Err(format!("the port {STOP} must be a pin")) };
        let node = whole(&start.settings, "node_id")?;
        let node = u32::try_from(node).ok().filter(|node| *node <= LARGEST_NODE).ok_or_else(|| format!("node_id must be 0 to {LARGEST_NODE}, and it is {node}"))?;
        let begin = start.at.after(start.start_offset.ns()).map_err(|e| e.to_string())?;
        let mut drive = SpeedDrive {
            settings: start.settings.clone(),
            node,
            bus: bus.clone(),
            beats: Cyclic::at_rate(Rhythm::new(rate, begin).map_err(|e| format!("the message {STATE}: {e}"))?),
            silent: false,
            timeout: 0,
            step: 0,
            replace: false,
            stops_at: if line.stops_at == Some(StopsAt::High) { Level::High } else { Level::Low },
            level: match line.pull {
                Some(Pull::Up) => Level::High,
                Some(Pull::Down) => Level::Low,
                _ => Level::Open,
            },
            point: begin,
            look: false,
            waiting: None,
            taken: None,
            held: false,
            state: State { position: 0, speed: 0, enabled: false, stopped: false, late: true },
            shown: Shown::default(),
        };
        drive.state.stopped = drive.pressed();
        drive.read_settings()?;
        drive.change(&start.changes)?;
        Ok(drive)
    }

    fn read_settings(&mut self) -> Result<(), String> {
        self.timeout = whole(&self.settings, "command_timeout")?;
        self.replace = switch(&self.settings, "replace")?;
        let acceleration = decimal(&self.settings, "acceleration")?;
        if acceleration <= Decimal::ZERO {
            return Err(format!("the acceleration must be above 0, and it is {acceleration}"));
        }
        // 1 deg/s2 for 1 ms are 1000 millionths of a degree per second
        let step = acceleration.checked_mul(Decimal::ONE_THOUSAND).map_or(LARGEST_STEP, nearest);
        self.step = step.clamp(1, LARGEST_STEP) as i64;
        Ok(())
    }

    fn change(&mut self, changes: &[Change]) -> Result<(), String> {
        for change in changes {
            match change {
                Change::Part(PartChange::Setting { key, value }) => {
                    self.settings.insert(key.clone(), value.clone());
                    self.read_settings()?;
                    self.look = true;
                }
                Change::Part(PartChange::Fault { key, value }) if key == "silent" => self.silent = *value == Value::Switch(true),
                _ => {}
            }
        }
        Ok(())
    }

    fn receive(&mut self, port: &str, item: &Item, now: Time, done: &mut Done) {
        match item {
            Item::Can(frame) if port == self.bus => match drive_messages::command(frame, self.node) {
                Some(Ok(command)) => {
                    self.waiting = Some(command);
                    self.look = true;
                }
                Some(Err(length)) => done.notes.push(TimedText::new(now, format!("a command of {length} bytes was ignored"))),
                None => {}
            },
            Item::Level(level) | Item::Report(What::Level(level)) if port == STOP => {
                self.level = *level;
                self.look = true;
            }
            _ => {}
        }
    }

    fn pressed(&self) -> bool {
        self.level == self.stops_at
    }

    /// Does the last command say so?
    fn wanted(&self) -> bool {
        self.taken.is_some_and(|(command, _)| command.enable)
    }

    fn target(&self) -> i64 {
        self.taken.filter(|_| self.state.enabled).map_or(0, |(command, _)| command.speed)
    }

    /// Does the points of the grid before `end`. Nothing arrives and nothing is changed between them.
    fn go_on(&mut self, end: u64) {
        while self.point.ns() < end {
            let now = self.point;
            self.decide(now);
            // From here on it is late, and before it nothing but the ramp goes on
            let until = self.late_from().filter(|from| *from > now.ns()).map_or(end, |from| from.min(end));
            let points = (until - now.ns()).div_ceil(POINT);
            self.glide(points);
            // No run reaches the end of time
            self.point = now.after(points * POINT).unwrap_or(Time::MAX);
            if self.point == Time::MAX {
                return;
            }
        }
    }

    /// Steps 1 and 2 of one point of the grid.
    fn decide(&mut self, now: Time) {
        self.look = false;
        let pressed = self.pressed();
        if let Some(command) = self.waiting.take() {
            self.taken = Some((command, now));
            self.held &= command.enable || pressed;
        }
        self.state.late = self.late_from().is_none_or(|from| now.ns() >= from);
        let would_run = self.wanted() && !self.state.late;
        self.held |= pressed && would_run;
        self.state.stopped = pressed || self.held;
        self.state.enabled = would_run && !self.state.stopped;
    }

    /// The moment from which on the last command is too old. None: there was none.
    fn late_from(&self) -> Option<u64> {
        self.taken.map(|(_, at)| at.ns().saturating_add(self.timeout))
    }

    /// Steps 3 and 4 of so many points of the grid at once. The sum of a ramp is written out, so a long time costs as much as a short one.
    fn glide(&mut self, points: u64) {
        let mut left = i128::from(points);
        let far = i128::from(self.target() - self.state.speed);
        let step = i128::from(self.step) * far.signum();
        // Whole steps, of which the last one may reach the target
        let steps = left.min(far.abs() / i128::from(self.step));
        let mut speed = i128::from(self.state.speed);
        self.state.position += steps * speed + step * (steps * (steps + 1) / 2);
        speed += steps * step;
        left -= steps;
        if left > 0 {
            speed = self.target().into();
            self.state.position += speed * left;
        }
        self.state.speed = speed as i64;
    }

    /// The next moment at which it must be called, if nothing reaches it.
    fn wake(&self) -> Option<Time> {
        let next = self.point.ns();
        let on_the_grid = |t: u64| next + t.saturating_sub(next).div_ceil(POINT).saturating_mul(POINT);
        let look = self.look.then_some(next);
        let late = self.late_from().filter(|_| !self.state.late).map(on_the_grid);
        let far = (self.target() - self.state.speed).unsigned_abs();
        let ramp = (far > 0).then(|| next + (far.div_ceil(self.step.unsigned_abs()) - 1) * POINT);
        // A moment that no run reaches is none
        [look, late, ramp].into_iter().flatten().filter_map(|ns| Time::new(ns).ok()).chain(self.beats.next()).min()
    }

    fn turn(&mut self, now: Time, mut done: Done) -> Done {
        self.go_on(now.ns() + 1);
        let State { position, speed, enabled, stopped, late } = self.state;
        let exact = |n: i128, places| Decimal::try_from_i128_with_scale(n, places).map(|d| Value::Decimal(d.into()));
        for (name, value) in [("position", exact(position, 9)), ("velocity", exact(speed.into(), 6))] {
            // 28 digits are enough for every run
            if let Ok(value) = value {
                self.shown.say(&mut done, now, name, value);
            }
        }
        for (name, on) in [("enabled", enabled), ("stopped", stopped), ("late", late)] {
            self.shown.say(&mut done, now, name, on.into());
        }
        if self.beats.take(now) && !self.silent {
            let mut frame = drive_messages::state(&self.state, self.node);
            frame.replace = self.replace;
            done.sent.push(Sending::new(&*self.bus, now, Offer::Can(frame)));
        }
        done.next = self.wake().map_or(Next::OnlyOnArrival, Next::Wake);
        done
    }

    fn advance(&mut self, advance: &Advance) -> Result<Done, String> {
        // What was before now happened without what comes now
        self.go_on(advance.time.ns());
        self.change(&advance.changes)?;
        let mut done = nothing(advance.part);
        for arrival in &advance.arrivals {
            self.receive(&arrival.port, &arrival.item, advance.time, &mut done);
        }
        Ok(self.turn(advance.time, done))
    }
}

fn nothing(part: PartId) -> Done {
    Done::new(part, Next::OnlyOnArrival)
}

/// The part before and after its start: a drive cannot be made without its settings.
#[derive(Default)]
pub struct Drive(Option<SpeedDrive>);

impl Part for Drive {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        let done = SpeedDrive::new(start).map(|mut drive| {
            let done = drive.turn(start.at, nothing(start.part));
            self.0 = Some(drive);
            done
        });
        started(start, done)
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let done = self.0.as_mut().ok_or_else(|| "this part was not started".to_string()).and_then(|drive| drive.advance(advance));
        advanced(advance, done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_contract::{Arrival, Can, CanLine, MessageSpec, OfferedCan, PinRole, PortSpec, SignalLine};
    use mm_types::{BitRate, Count, ExactDecimal, Seed};

    fn t(ns: u64) -> Time {
        Time::new(ns).unwrap()
    }

    fn drive() -> SpeedDrive {
        let mut start = Start::new(PartId(0), "drive", "speed-drive", Seed::from(1), t(1));
        let dec = |text| Value::Decimal(ExactDecimal::parse(text).unwrap());
        start.settings = [("node_id", Value::from(1)), ("command_timeout", Value::try_from(1i64 << 53).unwrap()), ("acceleration", dec("77.7777")), ("replace", true.into())]
            .map(|(k, v)| (k.to_string(), v))
            .into();
        let bus = Line::Can(CanLine::new(BitRate::new(500_000).unwrap(), Count::from(15)));
        start.ports = [("can", bus), ("stop", Line::Signal(SignalLine::new(PinRole::Input)))].map(|(k, line)| (k.to_string(), PortSpec::new(k, true, Some(line)))).into();
        let mut message = MessageSpec::new("can", "x-placeholder");
        // Beat 1 comes after three years
        message.sends.insert(STATE.into(), ExactDecimal::parse("0.00000001").unwrap());
        start.messages = [("drive".to_string(), message)].into();
        let mut drive = SpeedDrive::new(&start).unwrap();
        drive.turn(start.at, nothing(start.part));
        drive
    }

    fn call(drive: &mut SpeedDrive, at: u64, command: Option<i16>) -> Next {
        let frame = |speed: i16| Item::Can(Can::new(OfferedCan::new(513, [1, speed.to_le_bytes()[0], speed.to_le_bytes()[1]]), t(at), t(at)));
        let arrivals = command.map(|speed| Arrival::new("can", frame(speed))).into_iter().collect();
        drive.advance(&Advance::new(PartId(0), t(at), arrivals, t(at + 1), Default::default())).unwrap().next
    }

    /// The sum of a ramp that is written out is the sum of its points, up, down and past zero.
    #[test]
    fn many_points_at_once_are_the_same_as_one_after_the_other() {
        let (mut once, mut each) = (drive(), drive());
        let mut last = 0;
        for (begin, speed) in [(0, 300i16), (1000, -7), (9000, 32767), (12_000, -32768), (100_000, 0), (900_000, 1)] {
            for ms in last..begin {
                call(&mut each, ms * POINT + 5, None);
            }
            for drive in [&mut once, &mut each] {
                call(drive, begin * POINT + 7, Some(speed));
            }
            last = begin + 1;
            assert_eq!(once.state, each.state, "before {speed}");
        }
        assert!(once.state.position != 0);
    }

    /// 100 million points of the grid in one call: 100,000 s. It asks for no wake on the way, because nothing changes.
    #[test]
    fn nobody_calls_it_for_a_long_time() {
        let mut drive = drive();
        call(&mut drive, 0, Some(10));
        call(&mut drive, 1000 * POINT, None);
        let before = drive.state.position;
        assert_eq!(call(&mut drive, 2000 * POINT, None), Next::OnlyOnArrival);
        assert_eq!(drive.state.position - before, 1000 * 1_000_000);
        call(&mut drive, 100_002_000 * POINT, None);
        assert_eq!(drive.state.position - before, 100_001_000 * 1_000_000);
    }
}
