//! What several links do in the same way: whether a port is there, the values that a project or an event gives, and the numbers of a link.

use mm_contract::{ChangeError, LinkSpec, PortName, Report, Sender, Value, What};
use mm_types::{Count, LONGEST_RUN, Share, Time};
use std::collections::VecDeque;

/// Whether the plug of a port is inside and its part has power.
pub struct Contact {
    pub inside: bool,
    /// From when on it can hear a first bit. None: it has no power. It takes nothing in the instant in which the power comes.
    hears_from: Option<Time>,
}

impl Contact {
    /// As every port is before anybody says something else.
    pub fn new() -> Contact {
        Contact { inside: true, hears_from: Some(Time::ZERO) }
    }

    pub fn powered(&self) -> bool {
        self.hears_from.is_some()
    }

    /// Inside and with power.
    pub fn there(&self) -> bool {
        self.inside && self.powered()
    }

    /// Does it take an item whose first bit reaches it at `t`? To be asked when the item arrives: then a power that went in between counts too. A level
    /// has no length, so there `t` is the arrival. What a pulled plug loses is the link's own to remember.
    pub fn hears(&self, t: Time) -> bool {
        self.inside && self.hears_from.is_some_and(|from| from <= t)
    }

    /// False: it was like this already.
    pub fn plug(&mut self, inside: bool) -> bool {
        std::mem::replace(&mut self.inside, inside) != inside
    }

    /// False: it was like this already.
    pub fn power(&mut self, t: Time, on: bool) -> bool {
        let new = self.powered() != on;
        if new {
            self.hears_from = on.then(|| t.after(1).unwrap_or(Time::MAX));
        }
        new
    }
}

/// What a link will say to one port, by rising time.
pub struct Words(VecDeque<(Time, What)>);

impl Words {
    pub fn new() -> Words {
        Words(VecDeque::new())
    }

    /// Every word of a link comes the same time after its cause, so a later one never comes before this one. A moment that cannot be written lies
    /// behind the end of every run, and nothing is said then.
    pub fn add(&mut self, now: Time, after: u64, what: What) {
        self.0.extend(now.after(after).ok().map(|at| (at, what)));
    }

    /// One item more was refused: one report for each instant, with the sum.
    pub fn refused(&mut self, now: Time, after: u64) {
        let same = self.0.iter_mut().rev().take_while(|w| Ok(w.0) == now.after(after));
        let sum = same.filter_map(|w| if let What::QueueFull { count } = &mut w.1 { Some(count) } else { None }).next();
        match sum {
            Some(count) => *count = number(count.get() + 1),
            None => self.add(now, after, What::QueueFull { count: number(1) }),
        }
    }

    pub fn next(&self) -> Option<Time> {
        self.0.front().map(|w| w.0)
    }

    pub fn say(&mut self, t: Time, to: &PortName, out: &mut Vec<Report>) {
        while self.next() == Some(t) {
            out.extend(self.0.pop_front().map(|(_, what)| Report::new(to.clone(), what)));
        }
    }

    pub fn forget(&mut self) {
        self.0.clear();
    }
}

/// The value of `delay`, in nanoseconds, on top of the smallest delay of the link.
pub fn delay(value: &Value, smallest: u64) -> Result<u64, String> {
    let Value::Whole(ns) = value else { return Err("a delay must be a whole number of nanoseconds".into()) };
    let ns = u64::try_from(ns.get()).map_err(|_| "a delay cannot be below 0")?;
    // Both are at most 2^53, so the sum has room
    if smallest + ns > LONGEST_RUN.ns() { Err(format!("a delay of {} ns is longer than the longest run", smallest + ns)) } else { Ok(ns) }
}

/// The value of a share, such as `loss`.
pub fn share(value: &Value) -> Result<Share, String> {
    let Value::Decimal(share) = value else { return Err("a share must be given as an exact decimal, also 0 and 1".into()) };
    Share::new(*share).map_err(|e| e.to_string())
}

/// A sentence about a value that a link cannot use. `link`: `the signal wire stop_line`.
pub fn bad(link: &str, key: &str, why: &str) -> String {
    format!("{key:?} of {link} cannot be set to this: {why}")
}

/// Refuses what no link of this kind has: a setting that is not in `settings`, and ports that send again by themselves.
pub fn refuse_the_unknown(spec: &LinkSpec, link: &str, settings: &[&str]) -> Result<(), String> {
    if spec.sends_again {
        return Err(format!("MechMesh cannot run {link}: its definition says that the ports send again what a cut destroys, and this kind of link does not do that"));
    }
    unknown_settings(spec, link, settings)
}

pub fn unknown_settings(spec: &LinkSpec, link: &str, settings: &[&str]) -> Result<(), String> {
    match spec.settings.keys().find(|k| !settings.contains(&k.as_str())) {
        Some(unknown) => Err(format!("MechMesh cannot run the setting {unknown:?} of {link} yet")),
        None => Ok(()),
    }
}

/// Walks through the conditions of a project. `take` answers false for one that this kind of link does not have.
///
/// `cut: false` is how every link is. `cut: true` for a whole run is refused: an event at 0 says it better, and then the recording shows it.
pub fn conditions(spec: &LinkSpec, link: &str, mut take: impl FnMut(&str, &Value) -> Result<bool, String>) -> Result<(), String> {
    for (key, value) in &spec.conditions {
        match (key.as_str(), value) {
            ("cut", Value::Switch(false)) => {}
            ("cut", _) => return Err(format!("MechMesh cannot run {link} with \"cut\" as a condition yet: write an event that cuts it at 0s")),
            _ if take(key, value).map_err(|why| bad(link, key, &why))? => {}
            _ => return Err(format!("MechMesh cannot run the condition {key:?} of {link} yet")),
        }
    }
    Ok(())
}

pub fn no_such_port(link: &str, port: &PortName) -> ChangeError {
    ChangeError::new(format!("{port} is not joined to {link}"))
}

pub fn no_such_key(link: &str, key: &str) -> ChangeError {
    ChangeError::new(format!("{link} has nothing with the name {key:?} that can change during a run"))
}

/// The port of `from`, if a value counts for one sender only.
pub fn sender<'a>(link: &str, from: Option<&'a Sender>) -> Result<Option<&'a PortName>, ChangeError> {
    match from {
        None => Ok(None),
        Some(Sender::Port(port)) => Ok(Some(port)),
        Some(_) => Err(ChangeError::new(format!("{link} has no sides, so a value counts for one port or for all"))),
    }
}

/// The number of things on a link, or of one thing. There are always fewer of them than the 2^53 that can be written: each needs memory or
/// time.
pub fn number(n: u64) -> Count {
    Count::new(n).expect("fewer items than 2^53")
}

/// The same as an output.
pub fn whole(n: u64) -> Value {
    // At most 2^53, see `number`
    Value::try_from(n as i64).expect("fewer items than 2^53")
}
