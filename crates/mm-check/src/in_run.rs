//! How a part, a port and a link of a checked project look in a run: every value in the form that the engine, the links and the parts read.
//!
//! **Nothing that a project says is left out without a word.** What no run can do yet becomes a sentence in [`InRun::no`]. What a run does not
//! simulate, but what does not change the exchange of data either, becomes one in [`InRun::notes`].

use crate::addresses::InterfaceAddress;
use crate::checker::Checker;
use crate::links::{LeftOut, NOT_BUILT_SIGNALS};
use crate::model::{Link, Model, Part};
use crate::stand_in::mac_of;
use crate::system::{Flat, Placed, declared};
use crate::view::as_text;
use crate::wording::names;
use mm_contract::{
    Access, BehaviourRef, BreakTest, ByteOrder, CanLine, Code, EthernetLine, I2cLine, LARGEST_START_OFFSET_NS, Line, LinkSpec, MessageSpec, Parity, PartSpec, Payload, PinRole,
    PortName, PortSpec, Pull, Register, Registers, Rises, SerialLine, SignalLine, Slow, StandInDoes, Step, StopsAt, Unmapped, Value, ValueFrom,
};
use mm_types::{BitRate, Count, Decimal, Map, Seed, Time, Value as Written};
use std::collections::{BTreeMap, BTreeSet};

/// The longest piece on a serial wire, if no protocol asks for less (exact rule 5.5): 1 ms.
const LONGEST_PIECE_NS: u64 = 1_000_000;
/// So many bytes of the waiting line of a CAN port does each frame take, whatever it holds. The vocabulary of ports says so.
const CAN_FRAME_BYTES: u64 = 16;
/// So many frames can wait in a CAN port of which nobody says it. Measured in an experiment on one computer with Linux: there the 15th was refused.
const USUAL_CAN_QUEUE: u32 = 14;

/// The settings of a port that change nothing in a run yet. A part that has one is named.
const NOT_SIMULATED: [&str; 3] = ["flow_control", "receive_buffer", "latency_timer"];
/// The same, for the kinds of port that do not use them.
const NOT_SIMULATED_ON_SOME: [&str; 4] = ["send_queue", "timeout", "answer_delay", "answer_spread"];
/// The checker uses these, and nearly every definition gives some. So only a value that the project itself writes is named.
const NOT_SIMULATED_IF_THE_PROJECT_SAYS_IT: [&str; 6] = ["accepts_level", "address", "device", "level", "sends", "terminator"];

/// Makes the parts and links of a run.
pub(crate) struct InRun<'w> {
    pub checker: &'w Checker,
    pub flat: &'w Flat,
    /// The same system as `flat`, for what only a model can answer.
    pub model: &'w Model<'w>,
    /// Everything that stands in the way of a run. Plain sentences.
    pub no: Vec<String>,
    /// What the user should know about this run. Plain sentences.
    pub notes: Vec<String>,
}

impl<'w> InRun<'w> {
    pub(crate) fn refuse(&mut self, what: &str, why: impl AsRef<str>) {
        self.no.push(format!("{what}: {}. MechMesh cannot run this yet", why.as_ref()));
    }

    /// All parts and all links on which something can travel, each sorted by name.
    pub(crate) fn parts_and_links(&mut self, seed: &Seed) -> (Vec<PartSpec>, Vec<LinkSpec>) {
        let flat = self.flat;
        let mut parts: Vec<_> = flat.parts.iter().collect();
        parts.sort_by(|a, b| a.name.cmp(&b.name));
        let behaviours: Vec<_> = parts.iter().map(|part| self.behaviour(part)).collect();
        let mut links = Vec::new();
        for link in &flat.links {
            let Some(why) = self.model.left_out(&link.name, &link.is) else {
                links.push(link);
                continue;
            };
            self.notes.push(match why {
                LeftOut::Power | LeftOut::OnlyChecked => format!("{}: {} is only for the checker. No data travels on it", link.name, link.type_),
                LeftOut::NobodyRuns => format!("{}: no part on it runs, so nothing travels on it", link.name),
            });
            let is_cut = |conditions: &Map| conditions.get("cut").and_then(Written::as_bool) == Some(true);
            if is_cut(&link.is.conditions) || link.is.from.values().filter_map(Written::as_map).any(is_cut) {
                let instead = if why == LeftOut::Power {
                    ", and no power flows in a run. Switch the parts off by name, with 'powered: false'"
                } else {
                    ", and nothing travels on it in a run. Leave that out"
                };
                self.no.push(format!("{}: it begins cut{instead}", link.name));
            }
        }
        links.sort_by(|a, b| a.name.cmp(&b.name));
        let connected: BTreeSet<(&str, &str)> = links.iter().flat_map(|link| &link.is.ends).map(|end| (end.part.as_str(), end.port.as_str())).collect();
        let parts: Vec<PartSpec> = parts.into_iter().zip(behaviours).map(|(part, behaviour)| self.part(part, behaviour, &connected, seed)).collect();
        self.tell_no_limit(&parts);
        let links = links.into_iter().map(|link| self.link(link)).collect();
        (parts, links)
    }

    /// A missing length of a waiting line is no number that MechMesh makes up (decided on 2 January 2027). But the user should know it.
    fn tell_no_limit(&mut self, parts: &[PartSpec]) {
        let is_open = |port: &PortSpec| port.connected && matches!(&port.line, Some(Line::Ethernet(line)) if line.queue_bytes.is_none());
        let runs = parts.iter().filter(|part| part.behaviour.is_some());
        let open: Vec<String> = runs.flat_map(|part| part.ports.iter().filter(|(_, port)| is_open(port)).map(|(port, _)| format!("{}.{port}", part.name))).collect();
        if !open.is_empty() {
            self.notes
                .push(format!("nobody says how many bytes can wait to be sent at {} (send_queue), so there is no limit, and nothing is lost there for want of room", names(open)));
        }
    }

    /// What the project says about its world and no part of this version can ask for.
    pub(crate) fn tell_world(&mut self) {
        // Every project must give the first two, and the third is for the checker
        let unused = |key: &&String| !["start", "seed", "radio_region"].contains(&key.as_str()) && !key.starts_with("x-");
        let unused: Vec<&String> = self.flat.project.map("world").keys().filter(unused).collect();
        if !unused.is_empty() {
            self.notes.push(format!("no part can ask the world for its {} yet, so what the project says about that changes nothing in a run", names(unused)));
        }
    }

    // ---- parts

    fn part(&mut self, part: &'w Placed<Part>, behaviour: Option<BehaviourRef>, connected: &BTreeSet<(&str, &str)>, seed: &Seed) -> PartSpec {
        let (name, is, d) = (&part.name, &part.is, &part.is.def);
        let runs = behaviour.is_some();
        let mut spec = PartSpec::new(name.as_str(), part.type_.as_str(), behaviour);
        spec.powered = part.written.get("powered").and_then(Written::as_bool) != Some(false);
        for (setting, value) in &is.settings {
            match self.value(value, d.map("settings").get(setting).map_or("", |facts| facts.text("type"))) {
                Ok(value) => drop(spec.settings.insert(setting.clone(), value)),
                Err(why) if runs => self.refuse(&format!("{name}.{setting}"), why),
                Err(_) => {}
            }
        }
        // The link compares these, so it must hear when one of them changes
        for (setting, facts) in d.map("settings").iter().filter(|(_, facts)| facts.has("must_match_on") && !facts.flag("fixed_in_run")) {
            let hears = |port: &&String| connected.contains(&(name.as_str(), port.as_str())) && self.model.counts_on(&is.ports[*port], facts, "must_match_on");
            let ports: Vec<PortName> = is.ports.keys().filter(hears).filter_map(|port| PortName::new(name, port).ok()).collect();
            if !ports.is_empty() {
                spec.link_settings.insert(setting.clone(), ports);
            }
        }
        if runs {
            spec.payload = self.payload(name, is);
            for (group, message) in d.map("messages") {
                if let Some(message) = self.message(name, group, message, &is.settings, d) {
                    spec.messages.insert(group.clone(), message);
                }
            }
        }
        for (port, facts) in &is.ports {
            let joined = connected.contains(&(name.as_str(), port.as_str()));
            let line = self.line(name, port, facts, spec.payload.as_ref()).unwrap_or_else(|why| {
                // What is wrong with a port that is on no link changes nothing
                if joined {
                    self.refuse(&format!("{name}.{port}"), why);
                }
                None
            });
            if joined && runs {
                self.tell_not_simulated(part, port, facts, line.as_ref());
            }
            let mut port_spec = PortSpec::new(facts.text("type"), joined, line);
            port_spec.protocol = protocol(facts).map(str::to_string);
            spec.ports.insert(port.clone(), port_spec);
        }
        spec.start_offset = self.start_offset(part, seed);
        spec
    }

    fn tell_not_simulated(&mut self, part: &'w Placed<Part>, port: &str, facts: &Written, line: Option<&Line>) {
        let class = self.model.type_of(facts).text("class");
        let own = part.written.map("ports").get(port);
        let counts = |key: &str| match line {
            Some(Line::Can(_)) => key == "send_queue",
            Some(Line::Ethernet(_)) => matches!(key, "send_queue" | "address"),
            Some(Line::I2c(_)) => matches!(key, "answer_delay" | "address"),
            _ => false,
        };
        let always = NOT_SIMULATED.iter().chain(&NOT_SIMULATED_ON_SOME).copied();
        let own = NOT_SIMULATED_IF_THE_PROJECT_SAYS_IT.into_iter().filter(|key| class != "power" && own.is_some_and(|own| own.has(key)));
        for key in always.chain(own).filter(|key| !counts(key)) {
            if let Some(value) = facts.get(key).filter(|value| value.as_str() != Some("none")) {
                self.notes.push(format!("{}.{port}: {key} ({}) is not simulated yet", part.name, as_text(value)));
            }
        }
    }

    /// Which code the part runs. None: it is silent, or it was refused.
    fn behaviour(&mut self, part: &'w Placed<Part>) -> Option<BehaviourRef> {
        let (name, is) = (&part.name, &part.is);
        let Some(library) = &part.library else {
            self.notes.push(format!("{name} has only ports and no behaviour, so it is silent"));
            return None;
        };
        if is.is_off() {
            self.notes.push(format!("{name} is left out of this run (way: none), so it is silent"));
            return None;
        }
        // It has no code of its own: the record of positions follows the path, and the part itself gets no message
        if self.model.path_file(is).is_some() {
            return None;
        }
        if let Some(start) = part.written.str("start").filter(|start| *start != "cold") {
            self.refuse(name, format!("it makes a {start} start"));
        }
        if is.run.truthy() {
            self.refuse(name, "it runs programs of the user");
            return None;
        }
        let Some(way) = &is.way else {
            if is.def.map("ways").is_empty() {
                self.notes.push(format!("{name} has no behaviour, so it is silent. Only the checker uses it"));
            } else {
                self.refuse(name, format!("nobody says how {} is run: its definition has no default way", part.type_));
            }
            return None;
        };
        let facts = is.way_facts();
        if facts.text("kind") != "model" {
            self.refuse(name, format!("the way {way:?} is of the kind {:?}, and only models can run", facts.text("kind")));
            return None;
        }
        if facts.has("code") {
            self.refuse(name, format!("its model needs the extra file {:?}", facts.text("code")));
            return None;
        }
        let behaviour = facts.text("behaviour");
        let Some((home, how)) = declared(library, "behaviours", behaviour) else {
            self.refuse(name, format!("no library has the behaviour {behaviour:?}"));
            return None;
        };
        let code = if how.flag("builtin") {
            Code::BuiltIn
        } else if how.has("launch") {
            // Whoever starts the code looks at its files, and the checker never does
            Code::Files { sha256: String::new() }
        } else {
            self.refuse(name, format!("the code of the behaviour {behaviour:?} does not exist yet"));
            return None;
        };
        Some(BehaviourRef::new(self.checker.library_name(home), behaviour, code))
    }

    /// A value of the project in the form that a part or a link gets.
    pub(crate) fn value(&self, value: &Written, type_: &str) -> Result<Value, String> {
        let is_known = self.checker.units.is_quantity(type_) || matches!(type_, "whole" | "number" | "switch" | "text" | "file" | "choice" | "address");
        if is_known { self.checker.value_in_run(value, type_) } else { Err(format!("a part cannot get a setting of the type {type_:?}")) }
    }

    fn payload(&self, name: &str, part: &Part) -> Option<Payload> {
        if let Some(entries) = self.model.stand_in_entries(name, part) {
            return Some(Payload::StandIn { entries });
        }
        part.def.get("registers").map(|registers| Payload::Registers(registers_in_run(registers)))
    }

    fn message(&mut self, part: &str, group: &str, message: &Written, settings: &Map, d: &Written) -> Option<MessageSpec> {
        let place = format!("{part}, message {group}");
        let [port] = message.strings("over")[..] else {
            self.refuse(&place, "it goes over several ports");
            return None;
        };
        let mut spec = MessageSpec::new(port, message.text("protocol"));
        for (name, rate) in message.map("sends") {
            let setting = rate.as_str().and_then(|rate| rate.strip_prefix("settings."));
            if let Some("on-request" | "on-change") = rate.as_str() {
                self.refuse(&place, format!("{name} is sent {}", rate.show()));
                continue;
            }
            // An optional setting without a value: this message has no rhythm
            let Some(rate) = setting.map_or(Some(rate), |setting| settings.get(setting)) else {
                self.refuse(&place, format!("nobody says how often {name} is sent"));
                continue;
            };
            let type_ = setting.and_then(|setting| d.map("settings").get(setting)).map_or("frequency", |facts| facts.text("type"));
            match self.value(rate, type_) {
                Ok(Value::Decimal(rate)) if type_ == "frequency" => drop(spec.sends.insert(name.clone(), rate)),
                Ok(_) => self.refuse(&place, format!("the rate of {name} is not a frequency")),
                Err(why) => self.refuse(&place, why),
            }
        }
        Some(spec)
    }

    /// What the project says for this part or for all, or else a small time from the seed (exact rule 10.4).
    fn start_offset(&mut self, part: &'w Placed<Part>, seed: &Seed) -> Time {
        let own = part.written.get("start_offset");
        if let Some(written) = own.or_else(|| self.flat.project.map("time").get("start_offset")) {
            return self.time(written).unwrap_or_else(|why| {
                self.refuse(&format!("{}.start_offset", part.name), why);
                Time::ZERO
            });
        }
        let draw = seed.for_part(&part.name, "start_offset", 0).expect("the name of the draw is right");
        Time::new(draw.below(LARGEST_START_OFFSET_NS.into())).expect("10 ms is a time")
    }

    /// A time of the file in whole nanoseconds.
    pub(crate) fn time(&self, written: &Written) -> Result<Time, String> {
        let ns = self.checker.units.nanoseconds(written)?;
        u64::try_from(ns).ok().and_then(|ns| Time::new(ns).ok()).ok_or_else(|| format!("{} is not a time that can be used", written.show()))
    }

    // ---- ports

    /// The facts that only this kind of port has. None: the kind has none, or nobody gives the ones that it needs.
    fn line(&self, part: &str, name: &str, port: &Written, payload: Option<&Payload>) -> Result<Option<Line>, String> {
        let type_ = self.model.type_of(port);
        let has = |key: &str| self.model.has_setting(port, key);
        let medium = type_.text("medium");
        Ok(if has("baud") {
            self.serial(port)?.map(Line::Serial)
        } else if medium == "can" {
            self.can(port)?.map(Line::Can)
        } else if medium.starts_with("ethernet") {
            self.ethernet(&format!("{part}.{name}"), port, type_)?.map(Line::Ethernet)
        } else if medium == "i2c" {
            self.i2c(port)?.map(Line::I2c)
        } else if type_.text("class") == "signal" && !NOT_BUILT_SIGNALS.contains(&port.text("type")) {
            pin(name, port, payload).map(Line::Signal)
        } else {
            None
        })
    }

    /// A speed or a clock in whole bits a second.
    fn rate(&self, written: &Written, type_: &str) -> Result<u64, String> {
        let rate = self.checker.units.parse(written, type_)?.normalize();
        Some(rate)
            .filter(|rate| rate.scale() == 0)
            .and_then(|rate| u64::try_from(rate.mantissa()).ok())
            .ok_or_else(|| format!("{} cannot be used: only a whole number", written.show()))
    }

    fn bit_rate(&self, written: &Written, type_: &str) -> Result<BitRate, String> {
        BitRate::new(self.rate(written, type_)?).map_err(|e| e.to_string())
    }

    /// The bytes that can wait in a port. None: nobody says it.
    fn send_queue(&self, port: &Written) -> Result<Option<Count>, String> {
        let Some(written) = port.get("send_queue") else { return Ok(None) };
        let bytes = self.checker.units.parse(written, "data-size")?.normalize();
        let bytes = Some(bytes).filter(|bytes| bytes.scale() == 0).and_then(|bytes| Count::new(u64::try_from(bytes.mantissa()).ok()?).ok());
        bytes.map(Some).ok_or_else(|| format!("send_queue: {} is no whole number of bytes that can be used", written.show()))
    }

    /// None: nobody gave it a speed.
    fn serial(&self, port: &Written) -> Result<Option<SerialLine>, String> {
        let Some(written) = port.get("baud") else { return Ok(None) };
        let baud = self.rate(written, "data-rate").map_err(|_| format!("a speed of {} cannot be used", written.show()))?;
        let missing = |key: &str| port.get(key).or_else(|| self.checker.vocab.map("port_settings").get(key)?.get("if_missing"));
        let number = |key: &str| missing(key).and_then(Written::as_decimal).ok_or_else(|| format!("nobody says the {key}"));
        let bits = |n: Decimal| u8::try_from(n.normalize().mantissa()).ok().filter(|_| n.normalize().scale() == 0);
        let data_bits = bits(number("data_bits")?).ok_or("the data_bits must be a whole number")?;
        let stop_bits = number("stop_bits")?;
        let half_stop_bits = stop_bits.checked_add(stop_bits).and_then(bits).ok_or_else(|| format!("a serial port has 1, 1.5 or 2 stop bits, not {stop_bits}"))?;
        let parity = match missing("parity").and_then(Written::as_str) {
            Some("none") => Parity::None,
            Some("even") => Parity::Even,
            Some("odd") => Parity::Odd,
            other => return Err(format!("the parity {other:?} is not known")),
        };
        SerialLine::new(baud, data_bits, parity, half_stop_bits, self.longest_piece(port, baud)?).map(Some).map_err(|e| e.to_string())
    }

    /// The longest time that one piece may cover (exact rule 5.5): what the project says, or the smaller one of 1 ms and half of the
    /// pause that ends a message. The cable takes the smaller one of its two ends, and at least one byte.
    fn longest_piece(&self, port: &Written, baud: u64) -> Result<Count, String> {
        let time = |value: &Written| self.time(value).map(Time::ns);
        if let Some(written) = port.get("max_chunk") {
            return time(written).map(|ns| Count::new(ns).unwrap_or(Count::MAX));
        }
        let rule = protocol(port).and_then(|name| self.flat.protocol(name)).and_then(|facts| facts.get("pause_ends_message"));
        let pause = match (port.get("message_pause"), rule) {
            (Some(own), _) => Some(time(own)?),
            // One character is 10 bits on the wire, as the checker counts it
            (None, Some(rule)) if baud <= 19_200 => rule.get("characters").and_then(Written::as_decimal).and_then(|characters| {
                let ns = characters.checked_mul(Decimal::from(10_000_000_000u64))?.checked_div(Decimal::from(baud))?;
                ns.trunc().to_string().parse().ok()
            }),
            (None, Some(rule)) => rule.get("above_19200").map(time).transpose()?,
            (None, None) => None,
        };
        Ok(Count::new(pause.map_or(LONGEST_PIECE_NS, |pause| LONGEST_PIECE_NS.min(pause / 2))).unwrap_or(Count::MAX))
    }

    /// None: nobody gave it a speed.
    fn can(&self, port: &Written) -> Result<Option<CanLine>, String> {
        let Some(bitrate) = port.get("bitrate") else { return Ok(None) };
        let queue = self.send_queue(port)?.map_or(Count::from(USUAL_CAN_QUEUE), |bytes| Count::new(bytes.get() / CAN_FRAME_BYTES).unwrap_or(Count::ZERO));
        Ok(Some(CanLine::new(self.bit_rate(bitrate, "data-rate")?, queue)))
    }

    fn ethernet(&self, full_name: &str, port: &Written, type_: &Written) -> Result<Option<EthernetLine>, String> {
        let rate = port.get("speed").or_else(|| type_.get("rate").filter(|rate| rate.as_str() != Some("unknown")));
        let rate = rate.ok_or("nobody knows how fast this socket is. Write its speed, for example speed: 100Mbit/s")?;
        let mac = mac_of(full_name, port).map(|byte| format!("{byte:02x}")).join(":");
        let mut line = EthernetLine::new(self.bit_rate(rate, "data-rate")?, mac);
        // The number of the project, else that of the definition, else no limit: nobody invents one (decided on 2 January 2027)
        line.queue_bytes = self.send_queue(port)?;
        if let Some(written) = port.str("address") {
            let address = InterfaceAddress::parse(written).ok_or_else(|| format!("{written} is no IP address"))?;
            // The form has room for the size of an IPv4 network only
            line.prefix = u8::try_from(address.prefix).ok().filter(|_| address.address.is_ipv4() && written.contains('/'));
            line.address = Some(address.address.to_string());
        }
        line.gateway = port.str("gateway").map(str::to_string);
        Ok(Some(line))
    }

    /// None: nobody says whether it asks or answers.
    fn i2c(&self, port: &Written) -> Result<Option<I2cLine>, String> {
        // A clock that is not there is taken out again below. The form has no other way to be made
        let any = BitRate::new(1).map_err(|e| e.to_string())?;
        let mut line = match port.str("role") {
            Some("controller") => {
                let mut line = I2cLine::controller(any);
                line.clock = port.get("clock").map(|clock| self.bit_rate(clock, "frequency")).transpose()?;
                line
            }
            Some("target") => {
                let mut line = I2cLine::target(0);
                let number = |address: &Written| address.as_int().and_then(|n| u16::try_from(n).ok()).ok_or_else(|| format!("{} is no address of an I2C device", address.show()));
                line.address = port.get("address").map(number).transpose()?;
                line
            }
            _ => return Ok(None),
        };
        if let Some(delay) = port.get("answer_delay") {
            line.answer_delay_ns = Count::new(self.time(delay)?.ns()).unwrap_or(Count::MAX);
        }
        Ok(Some(line))
    }

    // ---- links

    fn link(&mut self, link: &'w Placed<Link>) -> LinkSpec {
        let (name, is, d) = (&link.name, &link.is, &link.is.def);
        let facts = is.way.as_ref().and_then(|way| d.map("ways").get(way));
        let behaviour = facts.map_or("", |facts| facts.text("behaviour"));
        let known = link.library.as_ref().and_then(|library| declared(library, "behaviours", behaviour)).map(|(_, how)| how);
        if is.way.as_deref() == Some("none") {
            self.refuse(name, "a link that is left out (way: none)");
        } else if facts.is_none() {
            self.refuse(name, format!("nobody says how {} is run", link.type_));
        } else if let Some(kind) = facts.map(|facts| facts.text("kind")).filter(|kind| *kind != "model") {
            self.refuse(name, format!("its way is of the kind {kind:?}, and only models can run"));
        } else if !known.is_some_and(|how| how.flag("builtin")) {
            let why = if known.is_some_and(|how| how.has("launch")) { "is no part of this program, and a link cannot bring its own code" } else { "does not exist yet" };
            self.refuse(name, format!("the code of the behaviour {behaviour:?} {why}"));
        }
        if !is.from.is_empty() {
            self.refuse(name, "it has conditions for one direction (from)");
        }
        let smallest = d.get("smallest_delay").and_then(|delay| self.time(delay).ok()).and_then(|delay| Count::new(delay.ns()).ok()).unwrap_or(Count::ZERO);
        if smallest == Count::ZERO {
            self.refuse(name, format!("{} has no delay (smallest_delay), and every link needs one", link.type_));
        }
        let ends: Vec<PortName> = is.ends.iter().filter_map(|end| PortName::new(&end.part, &end.port).map_err(|e| self.refuse(name, e.to_string())).ok()).collect();
        let mut spec = LinkSpec::new(name.as_str(), link.type_.as_str(), behaviour, smallest, ends);
        for (key, value) in is.conditions.iter().chain(default_conditions(is)) {
            match self.value(value, self.condition_type(key)) {
                Ok(value) => drop(spec.conditions.insert(key.clone(), value)),
                Err(why) => self.refuse(&format!("{name}.{key}"), why),
            }
        }
        for (key, value) in &is.settings {
            match self.value(value, d.map("settings").get(key).map_or("", |facts| facts.text("type"))) {
                Ok(value) => drop(spec.settings.insert(key.clone(), value)),
                Err(why) => self.refuse(&format!("{name}.{key}"), why),
            }
        }
        spec.sends_again = d.flag("sends_again");
        spec.break_test = d.get("break_test").and_then(|test| self.break_test(name, test, is));
        spec
    }

    pub(crate) fn condition_type(&self, key: &str) -> &'w str {
        self.checker.vocab.map("conditions").get(key).map_or("", |facts| facts.text("type"))
    }

    /// How a test can break this link. The checker has looked at the words.
    fn break_test(&mut self, name: &str, test: &Written, link: &Link) -> Option<BreakTest> {
        let mut out = BreakTest::new(test.text("shows"));
        if test.str("rises") == Some("at-cut-and-repair") {
            out.rises = Rises::AtCutAndRepair;
        }
        let Some(slow) = test.get("slow") else { return Some(out) };
        let to = slow.get("to")?;
        let written = to.as_str().map_or_else(|| to.show(), str::to_string);
        let (key, type_) = match (slow.str("set"), slow.str("each_port")) {
            (Some(key), _) => (key, link.def.map("faults").get(key).map_or_else(|| self.condition_type(key), |facts| facts.str("type").unwrap_or("switch"))),
            (None, key) => (key?, self.checker.vocab.map("port_settings").get(key?).map_or("", |facts| facts.text("type"))),
        };
        let to = self.value(to, type_).map_err(|why| self.refuse(&format!("{name}, break_test"), why)).ok()?;
        let key = key.to_string();
        out.slow = Some(if slow.has("set") {
            Slow::Set { key, to, written }
        } else {
            let has = |end: &&crate::model::End| self.model.parts.get(&end.part).and_then(|part| part.ports.get(&end.port)).is_some_and(|port| self.can_have(port, &key));
            let mut ports: Vec<PortName> = link.ends.iter().filter(has).filter_map(|end| PortName::new(&end.part, &end.port).ok()).collect();
            ports.sort();
            Slow::EachPort { key, to, written, ports }
        });
        Some(out)
    }

    /// Can this port have this value in a run? An I2C port that asks gives no answer, so it cannot be slow with one.
    pub(crate) fn can_have(&self, port: &Written, key: &str) -> bool {
        self.model.has_setting(port, key) && !(key == "answer_delay" && port.str("role") == Some("controller"))
    }
}

/// The conditions that only the definition of the link gives.
pub(crate) fn default_conditions(link: &Link) -> impl Iterator<Item = (&String, &Written)> {
    let all = link.def.map("conditions").iter().filter_map(|(key, facts)| Some((key, facts.get("default")?)));
    all.filter(|(key, _)| !link.conditions.contains_key(*key))
}

/// The protocol that a port speaks: the chosen one, or the only one that it knows.
fn protocol(port: &Written) -> Option<&str> {
    match (port.str("protocol").filter(|name| !name.is_empty()), &port.strings("protocols")[..]) {
        (Some(chosen), _) => Some(chosen),
        (None, [only]) => Some(*only),
        _ => None,
    }
}

/// None: nobody says whether it drives the wire or reads it. A pin that can do both drives it if the list of its computer sets a level there.
fn pin(name: &str, port: &Written, payload: Option<&Payload>) -> Option<SignalLine> {
    let drives =
        |payload: &Payload| matches!(payload, Payload::StandIn { entries } if entries.values().any(|entry| entry.port == name && matches!(entry.does, StandInDoes::Level(_))));
    let mut line = SignalLine::new(match port.str("role")? {
        "output" => PinRole::Output,
        "both" if payload.is_some_and(drives) => PinRole::Output,
        _ => PinRole::Input,
    });
    line.pull = port.str("pull").map(|pull| if pull == "up" { Pull::Up } else { Pull::Down });
    line.stops_at = port.str("stops_at").map(|level| if level == "high" { StopsAt::High } else { StopsAt::Low });
    Some(line)
}

/// The register map of a definition as the device gets it. What no run can do yet was refused by the checker.
fn registers_in_run(registers: &Written) -> Registers {
    let number = |of: &Written, key: &str| of.get(key).and_then(Written::as_int);
    let step = |key: &str| if registers.str(key) == Some("one") { Step::One } else { Step::Next };
    let register = |written: &Written| {
        let access = match written.text("access") {
            "read" => Access::Read,
            "write" => Access::Write,
            _ => Access::ReadWrite,
        };
        let address = number(written, "address").and_then(|n| u32::try_from(n).ok()).unwrap_or(u32::MAX);
        let mut out = Register::new(address, number(written, "size").map_or(1, |n| u8::try_from(n).unwrap_or(u8::MAX)), access);
        out.signed = written.flag("signed");
        out.reset = number(written, "reset").and_then(|n| Count::new(u64::try_from(n).ok()?).ok());
        out.scale = written.get("scale").and_then(Written::as_decimal).map(Into::into);
        out.from = written.str("from").and_then(|from| match from.split_once('.') {
            Some(("settings", key)) => Some(ValueFrom::Setting(key.to_string())),
            _ => (from == "code").then_some(ValueFrom::Code),
        });
        out
    };
    let map: BTreeMap<String, Register> = registers.map("map").iter().map(|(name, written)| (name.clone(), register(written))).collect();
    // Without a word every register has one byte, and then the order says nothing
    let order = if registers.str("byte_order") == Some("high-byte-first") { ByteOrder::HighByteFirst } else { ByteOrder::LowByteFirst };
    let mut out = Registers::new(registers.strings("over").into_iter().map(str::to_string).collect(), order, map);
    (out.reads, out.writes) = (step("reads"), step("writes"));
    out.bytes_per_address = number(registers, "bytes_per_address").and_then(|n| u8::try_from(n).ok()).unwrap_or(1);
    if registers.str("unmapped") == Some("zero") {
        out.unmapped = Unmapped::Zero;
    }
    out
}
