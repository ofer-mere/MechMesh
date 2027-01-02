//! An I2C bus of requests: one port asks, a device answers.
//!
//! - **Time on the wires** (one division for each moment, rule 5.1; the periods are those of the I2C-bus specification, UM10204, 3.1): 1 period to
//!   begin, 9 for the address and for each byte, 9 more for the repeated address if a request writes and reads, and 1 to stop. The clock is
//!   that of the asker. The time is exact, so the smallest delay of the link type is not added.
//! - **Understood:** the device gets the request after the last written byte, or after the address if nothing is written. It answers in that
//!   turn. It can hold the clock, and then the exchange gets longer by exactly that: `hold_ns` of its answer plus its port value
//!   `answer_delay`, as it is at the moment of the answer.
//! - **Who is next:** ports that wait compete when the bus gets free. The lowest address wins, as on the wires (3.1.8 there); for the same address the
//!   earlier request, and then the name of the port.
//! - **One request for each port.** A second one ends as `queue_full` one smallest delay later. A port is busy until its request has ended, whoever
//!   ends it: also one that was asked with the plug out, or that a pulled plug took away, which the side of the part ends at the time of
//!   [`Line::unanswered`]. To be back on the bus in the meantime does not free it. A loss of power does.
//! - **Nobody has the address:** `no_address` after 11 periods.
//! - **The device does not answer,** because it has crashed, has no power, is unplugged, or the wires were cut or got stuck in the middle:
//!   `device_silent` when the answer would have ended without holding. If that moment is over, or nearer than the smallest delay of the link, the
//!   smallest delay after the change.
//! - **Cut or stuck** when a request begins: `bus_stuck` after 11 periods. Those that wait go one after the other.
//! - **The asker goes away:** its request is dropped at once and the bus is free.
//!
//! Not modelled: a byte that is wrong, addresses of 10 bits, a device that asks by itself, and time limits of the asker.

use crate::common::{self, Contact, number};
use mm_contract::{
    BusRole, ChangeError, Counters, Delivery, Dropped, Item, Leg, Line, Link, LinkChange, LinkError, LinkFacts, LinkSpec, Offer, OfferedRequest, OfferedResponse, PortName,
    PortSpec, Report, Request, Response, Sent, Status, Unanswered, Value, What, Why,
};
use mm_types::{BitRate, Count, Seed, Time, TooLate, span};
use std::collections::BTreeMap;

const BEGIN: u64 = 1;
/// The address with its bit for reading or writing, or a byte; and the bit that says "taken".
const BYTE: u64 = 9;
const STOP: u64 = 1;
/// The largest address of 7 bits.
const LARGEST_ADDRESS: u16 = 0x7f;

/// As [`make`](crate::make).
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], _seed: &Seed) -> Result<Box<dyn Link>, String> {
    Ok(Box::new(Bus::new(spec, ends)?))
}

struct Bus {
    /// `the I2C bus sensors`, for sentences.
    link: String,
    smallest: u64,
    cut: bool,
    stuck: bool,
    /// In the order of their names.
    ends: Vec<End>,
    /// At most one for each port.
    waiting: Vec<Ask>,
    runs: Option<Exchange>,
    /// The requests that were refused, by rising time.
    refused: Vec<(Time, usize, Count)>,
    /// The end of a request that the link gives itself, and that is said in this instant.
    says: Option<Report>,
    drops: Vec<Dropped>,
    count: u64,
    delivered: u64,
    lost: u64,
}

struct End {
    name: PortName,
    contact: Contact,
    does: Does,
    /// Until when a request of this port goes on that is no longer here, because its plug was out.
    alone_until: Option<Time>,
}

impl End {
    /// The link has nothing more to do with a request of this port, and the side of the part ends it.
    fn goes_on_alone(&mut self, t: Time) {
        if let Does::Asks { unanswered, .. } = &self.does {
            self.alone_until = Some(later(t, unanswered.no_address.ns()));
        }
    }
}

enum Does {
    Asks { clock: BitRate, unanswered: Unanswered },
    Answers { address: u16, delay: u64 },
}

struct Ask {
    n: Count,
    from: usize,
    offered: Time,
    request: OfferedRequest,
}

/// The request that has the bus.
struct Exchange {
    ask: Ask,
    starts: Time,
    state: State,
}

enum State {
    /// On its way to this device. `ends` is without holding. `silent`: whatever happens now, no answer will come, and this is the first moment at
    /// which the asker can be told about the change that took it away.
    Asking {
        device: usize,
        understood: Time,
        ends: Time,
        silent: Option<Time>,
    },
    /// The device has the request. In this turn it answers or not.
    Heard {
        device: usize,
        ends: Time,
    },
    Answered {
        device: usize,
        at: Time,
        answer: OfferedResponse,
        unheld: Time,
        ends: Time,
    },
    /// Nobody will answer.
    Fails {
        ends: Time,
        status: Status,
    },
}

impl Exchange {
    fn next(&self) -> Time {
        match &self.state {
            State::Asking { understood, .. } => *understood,
            State::Heard { ends, .. } | State::Answered { ends, .. } | State::Fails { ends, .. } => *ends,
        }
    }

    fn device(&self) -> Option<usize> {
        match &self.state {
            State::Asking { device, .. } | State::Heard { device, .. } | State::Answered { device, .. } => Some(*device),
            State::Fails { .. } => None,
        }
    }

    /// From `t` on no answer of the device can reach the asker.
    fn silence(&mut self, t: Time, smallest: u64) {
        let ends = match &mut self.state {
            State::Asking { silent, .. } => {
                silent.get_or_insert(later(t, smallest));
                return;
            }
            State::Heard { ends, .. } => *ends,
            State::Answered { unheld, .. } => *unheld,
            State::Fails { .. } => return,
        };
        self.state = State::Fails { ends: ends.max(later(t, smallest)), status: Status::DeviceSilent };
    }
}

/// A moment that cannot be written lies behind the end of every run, and so does the last moment of all.
fn later(moment: Time, ns: u64) -> Time {
    moment.after(ns).unwrap_or(Time::MAX)
}

/// When a request that starts now is understood, and when it ends without holding.
fn times(starts: Time, request: &OfferedRequest, clock: BitRate) -> Result<(Time, Time), TooLate> {
    let (written, read) = (request.write.data.len() as u64, u64::from(request.read));
    let again = if written > 0 && read > 0 { BYTE } else { 0 };
    let understood = BEGIN + BYTE + BYTE * written + again;
    Ok((starts.after(span(understood, clock)?)?, starts.after(span(understood + BYTE * read + STOP, clock)?)?))
}

impl Bus {
    fn new(spec: &LinkSpec, ends: &[(PortName, PortSpec)]) -> Result<Bus, String> {
        let link = format!("the I2C bus {}", spec.name);
        common::refuse_the_unknown(spec, &link, &[])?;
        common::conditions(spec, &link, |_, _| Ok(false))?;
        let mut list: Vec<End> = vec![];
        for (name, port) in ends {
            let Some(Line::I2c(line)) = &port.line else { return Err(format!("{link} ends at {name}, which has no I2C settings")) };
            let does = match line.role {
                BusRole::Controller => match (line.clock, port.line.as_ref().and_then(Line::unanswered)) {
                    (Some(clock), Some(unanswered)) => Does::Asks { clock, unanswered },
                    _ => return Err(format!("{link}: {name} asks on this bus, but nobody gave it a clock")),
                },
                BusRole::Target => match line.address {
                    Some(address) if address <= LARGEST_ADDRESS => Does::Answers { address, delay: line.answer_delay_ns.get() },
                    Some(address) => return Err(format!("{link}: {name} has the address {address:#x}, and the largest one with 7 bits is {LARGEST_ADDRESS:#x}")),
                    None => return Err(format!("{link}: {name} answers on this bus, but it has no address")),
                },
                _ => return Err(format!("MechMesh cannot run {name} on {link} yet: it neither asks nor answers")),
            };
            if let Does::Answers { address: new, .. } = does {
                let same = list.iter().find(|e| matches!(e.does, Does::Answers { address, .. } if address == new));
                if let Some(same) = same {
                    return Err(format!("{link}: {} and {name} have the same address {new:#x}", same.name));
                }
            }
            list.push(End { name: name.clone(), contact: Contact::new(), does, alone_until: None });
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        if let Some(twice) = list.windows(2).find(|pair| pair[0].name == pair[1].name) {
            return Err(format!("{link} joins {} twice", twice[0].name));
        }
        Ok(Bus {
            link,
            smallest: spec.smallest_delay_ns.get(),
            cut: false,
            stuck: false,
            ends: list,
            waiting: vec![],
            runs: None,
            refused: vec![],
            says: None,
            drops: vec![],
            count: 0,
            delivered: 0,
            lost: 0,
        })
    }

    fn end(&self, port: &PortName) -> Option<usize> {
        self.ends.iter().position(|e| e.name == *port)
    }

    fn give_up(&mut self, n: Count, from: usize, why: Why) {
        self.lost += 1;
        self.drops.push(Dropped::new(n, self.ends[from].name.clone(), why));
    }

    fn response(&self, to: usize, id: Count, status: Status) -> Report {
        Report::new(self.ends[to].name.clone(), What::Response { id, status })
    }

    fn silence(&mut self, t: Time) {
        let smallest = self.smallest;
        if let Some(runs) = &mut self.runs {
            runs.silence(t, smallest);
        }
    }

    /// The plug or the power of this port is gone.
    fn gone(&mut self, t: Time, end: usize, why: Why) {
        if self.runs.as_ref().is_some_and(|r| r.device() == Some(end)) {
            self.silence(t);
        }
        let on_bus = self.runs.take_if(|r| r.ask.from == end).map(|r| r.ask.n);
        let waits = self.waiting.iter().find(|a| a.from == end).map(|a| a.n);
        self.waiting.retain(|a| a.from != end);
        for n in on_bus.into_iter().chain(waits) {
            self.give_up(n, end, why);
            self.ends[end].goes_on_alone(t);
        }
        if why == Why::NoPower {
            // A part that is started again knows nothing of what it asked before
            self.refused.retain(|r| r.1 != end);
            self.ends[end].alone_until = None;
        }
    }

    fn ask(&mut self, at: Time, from: usize, request: &OfferedRequest) -> Result<(), LinkError> {
        let Does::Asks { clock, unanswered } = &self.ends[from].does else {
            return Err(LinkError::AtFault { port: self.ends[from].name.clone(), why: "asked something, and this port only answers".into() });
        };
        // Every end that the link can say. If it has to wait first, a moment that cannot be written is behind the end of every run
        times(at, request, *clock)?;
        at.after(unanswered.no_address.ns())?;
        let refused = at.after(unanswered.queue_full.ns())?;
        let n = number(self.count);
        self.count += 1;
        let alone = self.ends[from].alone_until.is_some_and(|until| until > at);
        if !self.ends[from].contact.inside {
            self.give_up(n, from, Why::Cut);
            if !alone {
                self.ends[from].goes_on_alone(at);
            }
        } else if !self.ends[from].contact.powered() {
            self.give_up(n, from, Why::NoPower);
        } else if alone || self.waiting.iter().chain(self.runs.as_ref().map(|r| &r.ask)).any(|a| a.from == from) {
            self.give_up(n, from, Why::QueueFull);
            self.refused.push((refused, from, request.id));
        } else {
            self.waiting.push(Ask { n, from, offered: at, request: request.clone() });
        }
        Ok(())
    }

    fn answer(&mut self, at: Time, from: usize, answer: &OfferedResponse) -> Result<(), LinkError> {
        let fault = |why: String| Err(LinkError::AtFault { port: self.ends[from].name.clone(), why });
        let Does::Answers { delay, .. } = self.ends[from].does else { return fault("sent an answer, and this port only asks".into()) };
        let heard = self.runs.as_mut().and_then(|r| match r.state {
            State::Heard { device, ends } if device == from => Some((&r.ask.request, &mut r.state, ends)),
            _ => None,
        });
        let Some((request, state, unheld)) = heard else { return fault("sent an answer that no request waits for".into()) };
        let bytes = answer.data.data.len();
        if answer.id != request.id {
            return fault(format!("answered the request {}, but it was asked the request {}", answer.id.get(), request.id.get()));
        }
        match answer.status {
            Status::Ok if bytes as u64 == u64::from(request.read) => {}
            Status::Ok => return fault(format!("answered with {bytes} bytes, but the request reads {}", request.read)),
            Status::RefusedByte if bytes == 0 => {}
            Status::RefusedByte => return fault("refused a byte and sent data all the same".into()),
            _ => return fault("gave an answer that only the bus can give".into()),
        }
        let ends = later(unheld, answer.hold_ns.get().saturating_add(delay));
        *state = State::Answered { device: from, at, answer: answer.clone(), unheld, ends };
        Ok(())
    }
}

impl Link for Bus {
    fn facts(&self) -> LinkFacts {
        LinkFacts::new(self.smallest)
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        let end = self.end(from).ok_or_else(|| LinkError::NotMyPort(from.clone()))?;
        match item {
            Offer::Request(request) => self.ask(at, end, request),
            Offer::Response(answer) => self.answer(at, end, answer),
            _ => Err(LinkError::AtFault { port: from.clone(), why: "sent something that is neither a request nor an answer, and an I2C bus carries only these".into() }),
        }
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        if self.runs.is_some() {
            return;
        }
        // Ports stand in the order of their names
        let claim = |a: &Ask| (a.request.address, a.offered);
        let Some(first) = (0..self.waiting.len()).min_by_key(|i| (claim(&self.waiting[*i]), self.waiting[*i].from)) else { return };
        let ask = self.waiting.remove(first);
        let mut tied: Vec<usize> = self.waiting.iter().filter(|a| claim(a) == claim(&ask)).map(|a| a.from).collect();
        tied.sort_unstable();
        // Only a port that asks can wait
        let Does::Asks { clock, unanswered } = &self.ends[ask.from].does else { return };
        let (understood, ends) = times(t, &ask.request, *clock).unwrap_or((Time::MAX, Time::MAX));
        let device = self.ends.iter().position(|e| matches!(e.does, Does::Answers { address, .. } if address == ask.request.address));
        let fails = |status| State::Fails { ends: later(t, unanswered.no_address.ns()), status };
        let state = match device {
            _ if self.cut || self.stuck => fails(Status::BusStuck),
            None => fails(Status::NoAddress),
            Some(device) => State::Asking { device, understood, ends, silent: None },
        };
        let item = Item::Request(Request::new(ask.request.clone(), t, understood));
        let legs = device.map(|d| Leg::new(self.ends[d].name.clone(), understood)).into_iter().collect();
        let mut sent = Sent::new(ask.n, self.ends[ask.from].name.clone(), item, legs);
        sent.tied_with = tied.into_iter().map(|i| self.ends[i].name.clone()).collect();
        out.push(sent);
        self.runs = Some(Exchange { ask, starts: t, state });
    }

    fn next(&self) -> Option<Time> {
        self.runs.as_ref().map(Exchange::next).into_iter().chain(self.refused.first().map(|r| r.0)).min()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        let Some(mut runs) = self.runs.take_if(|r| r.next() == t) else { return };
        let (n, from) = (runs.ask.n, runs.ask.from);
        match runs.state {
            State::Asking { device, ends, silent, .. } => {
                let there = &self.ends[device];
                runs.state = if silent.is_none() && there.contact.hears(t) {
                    let item = Item::Request(Request::new(runs.ask.request.clone(), runs.starts, t));
                    out.push(Delivery::new(n, self.ends[from].name.clone(), there.name.clone(), runs.ask.offered, vec![item], vec![]));
                    State::Heard { device, ends }
                } else {
                    State::Fails { ends: ends.max(silent.unwrap_or(ends)), status: Status::DeviceSilent }
                };
                self.runs = Some(runs);
            }
            State::Answered { device, at, answer, .. } => {
                self.delivered += 1;
                let item = Item::Response(Response::new(answer, runs.starts, t));
                out.push(Delivery::new(n, self.ends[device].name.clone(), self.ends[from].name.clone(), at, vec![item], vec![]));
            }
            State::Heard { .. } => {
                self.lost += 1;
                self.says = Some(self.response(from, runs.ask.request.id, Status::DeviceSilent));
            }
            State::Fails { status, .. } => {
                self.lost += 1;
                self.says = Some(self.response(from, runs.ask.request.id, status));
            }
        }
    }

    fn report(&mut self, t: Time, out: &mut Vec<Report>) {
        out.extend(self.says.take());
        let now = self.refused.partition_point(|r| r.0 <= t);
        let refused: Vec<_> = self.refused.drain(..now).collect();
        out.extend(refused.into_iter().map(|(_, to, id)| self.response(to, id, Status::QueueFull)));
    }

    fn drops(&mut self, _t: Time, out: &mut Vec<Dropped>) {
        self.drops.sort_by_key(|d| d.n);
        out.append(&mut self.drops);
    }

    fn counters(&self) -> Counters {
        let in_flight = self.count - self.delivered - self.lost;
        Counters::new(number(self.delivered), number(self.lost), number(in_flight)).expect("fewer requests than 2^53")
    }

    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_change(change)?;
        match change {
            LinkChange::Cut => {
                self.cut = true;
                self.silence(t);
            }
            LinkChange::Restore => self.cut = false,
            LinkChange::Set { value, .. } => {
                self.stuck = *value == Value::Switch(true);
                if self.stuck {
                    self.silence(t);
                }
            }
            LinkChange::PortValue { port, value, .. } => {
                let new = common::delay(value, 0).map_err(ChangeError::new)?;
                if let Some(Does::Answers { delay, .. }) = self.end(port).map(|i| &mut self.ends[i].does) {
                    *delay = new;
                }
            }
            LinkChange::Plug { port, inside } => {
                if let Some(end) = self.end(port).filter(|i| self.ends[*i].contact.plug(*inside) && !inside) {
                    self.gone(t, end, Why::Cut);
                }
            }
            LinkChange::Power { port, on } => {
                if let Some(end) = self.end(port).filter(|i| self.ends[*i].contact.power(t, *on) && !on) {
                    self.gone(t, end, Why::NoPower);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let known = |port: &PortName| self.end(port).ok_or_else(|| common::no_such_port(&self.link, port));
        match change {
            LinkChange::Cut | LinkChange::Restore => Ok(()),
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => known(port).map(|_| ()),
            LinkChange::Set { key, value, from } if key == "stuck" => match (value, from) {
                (Value::Switch(_), None) => Ok(()),
                (Value::Switch(_), Some(_)) => Err(ChangeError::new(format!("{} is stuck as a whole, not for one port", self.link))),
                _ => Err(ChangeError::new(common::bad(&self.link, key, "it is true or false"))),
            },
            LinkChange::PortValue { port, key, value } if key == "answer_delay" => match self.ends[known(port)?].does {
                Does::Answers { .. } => common::delay(value, 0).map(|_| ()).map_err(|why| ChangeError::new(common::bad(&self.link, key, &why))),
                Does::Asks { .. } => Err(ChangeError::new(format!("{port} asks on {}, so it has no delay of an answer", self.link))),
            },
            LinkChange::Set { key, .. } | LinkChange::PortValue { key, .. } => Err(common::no_such_key(&self.link, key)),
            _ => Err(ChangeError::new(format!("{} cannot be changed in this way", self.link))),
        }
    }

    fn outputs(&self, _t: Time, out: &mut BTreeMap<String, Value>) {
        out.insert("up".into(), Value::Switch(!self.cut && !self.stuck));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::{Do, make, play, plug, port, power};
    use mm_contract::I2cLine;

    const MS: u64 = 1_000_000;

    fn ends() -> Vec<(&'static str, PortSpec)> {
        let line = |line| PortSpec::new("i2c", true, Some(Line::I2c(line)));
        vec![("a.i2c", line(I2cLine::controller(BitRate::new(400_000).unwrap()))), ("low.i2c", line(I2cLine::target(0x40)))]
    }

    /// Reads one byte: 1 + 9, then 9 + 1 periods of 2,500 ns.
    fn ask(id: u64) -> Do {
        Do::Offer("a.i2c", Offer::Request(OfferedRequest::new(number(id), 0x40, [], 1)))
    }

    fn holds(ns: u64) -> impl Fn(&Item) -> Option<Offer> {
        move |item| {
            let Item::Request(r) = item else { return None };
            let mut answer = OfferedResponse::new(r.id, Status::Ok, [7]);
            answer.hold_ns = number(ns);
            Some(Offer::Response(answer))
        }
    }

    fn run(list: Vec<(u64, Do)>) -> Vec<String> {
        play(&mut *make("i2c-bus", |_| {}, &ends()), list, holds(MS), 10 * MS)
    }

    #[test]
    fn a_change_while_the_device_holds() {
        // Without the change the answer would come at 1,050,000. Without holding it would have ended at 50,000, and that is over
        assert_eq!(run(vec![(0, ask(1))]), ["25000 low.i2c asks 1", "1050000 a.i2c answers 1 Ok"]);
        for change in [Do::Change(LinkChange::Cut), plug("low.i2c", false), power("low.i2c", false)] {
            assert_eq!(run(vec![(0, ask(1)), (500_000, change)]), ["25000 low.i2c asks 1", "501000 a.i2c says Response { id: Count(1), status: DeviceSilent }"]);
        }
    }

    #[test]
    fn an_asker_that_was_started_again_hears_nothing_of_before() {
        let list = vec![(0, ask(1)), (10_000, ask(2)), (10_500, power("a.i2c", false)), (10_600, power("a.i2c", true)), (20_000, ask(3))];
        assert_eq!(run(list), ["45000 low.i2c asks 3", "1070000 a.i2c answers 3 Ok"]);
    }

    #[test]
    fn two_devices_with_one_address_are_refused() {
        let mut ends: Vec<_> = ends().into_iter().map(|(name, spec)| (port(name), spec)).collect();
        ends.push((port("other.i2c"), ends[1].1.clone()));
        let spec = LinkSpec::new("link", "core/link", "i2c-bus", 1000_u32.into(), ends.iter().map(|e| e.0.clone()).collect());
        assert!(crate::make(&spec, &ends, &Seed::from(1)).is_err_and(|e| e.contains("same address")));
    }

    /// 11 periods are 27,500 ns. A request that the side of the part ends keeps the port busy, also when the plug is back.
    #[test]
    fn a_port_is_busy_until_its_request_has_ended() {
        let refused = |at: u64, id| format!("{at} a.i2c says Response {{ id: Count({id}), status: QueueFull }}");
        // Asked with the plug out at 100,000: it ends at 127,500. Or the plug took it away at 100,000
        let out = || vec![(90_000, plug("a.i2c", false)), (100_000, ask(1)), (110_000, plug("a.i2c", true))];
        let taken = || vec![(95_000, ask(1)), (100_000, plug("a.i2c", false)), (110_000, plug("a.i2c", true))];
        for begin in [out, taken] as [fn() -> Vec<(u64, Do)>; 2] {
            let with = |more: Vec<(u64, Do)>| run(begin().into_iter().chain(more).collect());
            assert_eq!(with(vec![(127_499, ask(2))]), [refused(128_499, 2)]);
            assert_eq!(with(vec![(127_500, ask(2))]), ["152500 low.i2c asks 2", "1177500 a.i2c answers 2 Ok"]);
            // A refused one does not make it longer, whoever refuses it
            assert_eq!(with(vec![(120_000, ask(2)), (127_500, ask(3))]), [refused(121_000, 2), "152500 low.i2c asks 3".into(), "1177500 a.i2c answers 3 Ok".into()]);
            let again = vec![(120_000, plug("a.i2c", false)), (121_000, ask(2)), (122_000, plug("a.i2c", true)), (127_500, ask(3))];
            assert_eq!(with(again), ["152500 low.i2c asks 3", "1177500 a.i2c answers 3 Ok"]);
            // A part that starts again knows nothing of it
            let restart = vec![(115_000, power("a.i2c", false)), (115_000, power("a.i2c", true)), (115_000, ask(3))];
            assert_eq!(with(restart), ["140000 low.i2c asks 3", "1165000 a.i2c answers 3 Ok"]);
        }
    }
}
