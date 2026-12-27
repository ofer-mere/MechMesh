//! A link that is wrong on purpose: a serial cable that says that it was cut and carries on. The test that breaks every link must find it. Only with the
//! feature `test-links`.

use crate::serial_wire::SerialWire;
use mm_contract::{ChangeError, Counters, Delivery, Link, LinkChange, LinkError, LinkFacts, LinkSpec, Offer, PortName, PortSpec, Sent, Value};
use mm_types::{Seed, Time};
use std::collections::BTreeMap;

/// As [`make`](crate::make).
pub fn make(spec: &LinkSpec, ends: &[(PortName, PortSpec)], seed: &Seed) -> Result<Box<dyn Link>, String> {
    Ok(Box::new(DeadCut(SerialWire::new(spec, ends, seed)?)))
}

struct DeadCut(SerialWire);

impl Link for DeadCut {
    fn facts(&self) -> LinkFacts {
        self.0.facts()
    }

    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError> {
        self.0.offer(at, from, item)
    }

    fn decide(&mut self, t: Time, out: &mut Vec<Sent>) {
        self.0.decide(t, out);
    }

    fn next(&self) -> Option<Time> {
        self.0.next()
    }

    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>) {
        self.0.deliver(t, out);
    }

    fn counters(&self) -> Counters {
        self.0.counters()
    }

    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        // The fault
        if matches!(change, LinkChange::Cut) { Ok(()) } else { self.0.change(t, change) }
    }

    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError> {
        self.0.can_change(change)
    }

    fn outputs(&self, t: Time, out: &mut BTreeMap<String, Value>) {
        self.0.outputs(t, out);
    }
}

#[cfg(test)]
mod tests {
    use crate::play::{Do, make, play};
    use mm_contract::{Line, LinkChange, Offer, Parity, PortSpec, SerialLine};

    /// It must stay wrong: this is what the test that breaks every link has to find.
    #[test]
    fn it_carries_on_after_a_cut() {
        let line = || PortSpec::new("uart", true, Some(Line::Serial(SerialLine::new(1_000_000, 8, Parity::None, 2, 1_000_000_u32.into()).unwrap())));
        let list = || vec![(0, Do::Change(LinkChange::Cut)), (10, Do::Offer("a.uart", Offer::bytes([1])))];
        let run = |behaviour: &str| play(&mut *make(behaviour, |_| {}, &[("a.uart", line()), ("b.uart", line())]), list(), |_| None, 1_000_000);
        assert_eq!((run("test-dead-cut"), run("serial-wire")), (vec!["11010 b.uart [1]".to_string()], vec!["11010 b.uart lost".to_string()]));
    }
}
