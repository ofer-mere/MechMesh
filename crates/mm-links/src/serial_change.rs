//! What can change on a serial cable while it works, and what that does to the bytes on it.
//!
//! - **A byte counts as offered when its first bit starts on the wire** (rule 2), also if it was written long before. So a new loss counts for the
//!   bytes that start from now on, and the bytes of one write can lie before and after a cut.
//! - **Cut, or a plug pulled out:** in both directions what has not arrived is lost, and every byte that starts until the cable is whole. The ports do
//!   not notice, so they go on sending.
//! - **The delay** of a piece is that of its first bit. Nothing overtakes, also when the delay gets shorter.
//! - **The sender loses its power:** a piece whose last bit has left arrives, all other bytes are lost. What the port sends after it got its
//!   power again does not wait for them.
//! - **The receiver gets its power:** it takes each byte whose first bit reaches it later, also out of the middle of a piece. How long a piece is, is a
//!   choice of MechMesh and no fact of the cable.
//! - Every byte that is lost has a `tx`, and an `rx` that says so at the moment at which it would have arrived. This cable never drops.

use crate::common;
use crate::serial_wire::{Loss, SerialWire};
use mm_contract::{ChangeError, LinkChange, PortName, Value};
use mm_types::Time;

impl SerialWire {
    /// Every byte that has started and has not arrived is lost, and what starts from now on follows the state of the cable.
    fn broken_or_whole(&mut self, t: Time, was_whole: bool) {
        let whole = self.whole();
        if whole == was_whole {
            return;
        }
        for way in &mut self.ways {
            way.now_on(t, Loss { whole, ..way.loss() });
            if !whole {
                way.broken_at = t;
                way.going.iter_mut().for_each(|g| g.lose());
            }
        }
    }

    pub(crate) fn whole(&self) -> bool {
        !self.cut && self.contacts.iter().all(|c| c.inside)
    }

    fn port(&self, port: &PortName) -> Option<usize> {
        self.ways.iter().position(|w| w.from == *port)
    }

    pub(crate) fn apply(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError> {
        self.can_apply(change)?;
        let was_whole = self.whole();
        match change {
            LinkChange::Cut => self.cut = true,
            LinkChange::Restore => self.cut = false,
            LinkChange::Plug { port, inside } => {
                if let Some(i) = self.port(port) {
                    self.contacts[i].plug(*inside);
                }
            }
            LinkChange::Power { port, on } => {
                if let Some(i) = self.port(port).filter(|i| self.contacts[*i].power(t, *on) && !on) {
                    self.ways[i].die();
                }
            }
            LinkChange::Set { key, value, from } => {
                let from = common::sender(&self.link, from.as_ref())?;
                for way in self.ways.iter_mut().filter(|w| from.is_none_or(|from| w.from == *from)) {
                    if key == "delay" {
                        way.delay = self.smallest + common::delay(value, self.smallest).map_err(ChangeError::new)?;
                    } else {
                        let share = common::share(value).map_err(ChangeError::new)?;
                        way.now_on(t, Loss { share, ..way.loss() });
                    }
                }
            }
            _ => {}
        }
        self.broken_or_whole(t, was_whole);
        Ok(())
    }

    pub(crate) fn can_apply(&self, change: &LinkChange) -> Result<(), ChangeError> {
        let known = |port: &PortName| self.port(port).map(|_| ()).ok_or_else(|| common::no_such_port(&self.link, port));
        match change {
            LinkChange::Cut | LinkChange::Restore => Ok(()),
            LinkChange::Plug { port, .. } | LinkChange::Power { port, .. } => known(port),
            LinkChange::Set { key, value, from } => {
                common::sender(&self.link, from.as_ref())?.map_or(Ok(()), known)?;
                self.value(key, value).map_err(|why| ChangeError::new(common::bad(&self.link, key, &why)))
            }
            LinkChange::PortValue { key, .. } => Err(common::no_such_key(&self.link, key)),
            _ => Err(ChangeError::new(format!("{} cannot be changed in this way", self.link))),
        }
    }

    fn value(&self, key: &str, value: &Value) -> Result<(), String> {
        match key {
            "delay" => common::delay(value, self.smallest).map(|_| ()),
            "loss" => common::share(value).map(|_| ()),
            _ => Err("a serial cable has only a delay and a loss that can change during a run".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::play::{Do, make, play, plug, power, set};
    use mm_contract::{Line, Link, LinkChange, Offer, Parity, PortSpec, SerialLine, Value};

    /// 1,000,000 bit/s: a byte of 10 bits has 10,000 ns.
    fn cable() -> Box<dyn Link> {
        let line = || PortSpec::new("uart", true, Some(Line::Serial(SerialLine::new(1_000_000, 8, Parity::None, 2, 1_000_000_u32.into()).unwrap())));
        make("serial-wire", |_| {}, &[("a.uart", line()), ("b.uart", line())])
    }

    fn whole(ns: u32) -> Value {
        ns.into()
    }

    fn run(list: Vec<(u64, Do)>) -> (Vec<String>, u64) {
        let mut link = cable();
        let lines = play(&mut *link, list, |_| None, 1_000_000_000);
        assert_eq!(link.counters().in_flight.get(), 0);
        (lines, link.counters().delivered.get())
    }

    fn text(from: &'static str, data: &[u8]) -> Do {
        Do::Offer(from, Offer::bytes(data))
    }

    /// What the port sends after its restart does not wait for the bytes that it never got rid of.
    #[test]
    fn after_a_power_loss_the_port_begins_anew() {
        let (lines, good) = run(vec![(0, text("a.uart", &[1, 2, 3])), (5_000, power("a.uart", false)), (6_000, power("a.uart", true)), (6_000, text("a.uart", &[9]))]);
        assert_eq!(good, 1);
        assert!(lines.contains(&"17000 b.uart [9]".to_string()), "{lines:?}");
    }

    #[test]
    fn a_delay_that_no_run_can_wait_for() {
        let mut link = cable();
        let list = vec![(0, text("a.uart", &[1, 2])), (1_000, set("delay", whole(500_000_000)))];
        // The first bit was sent before the change
        assert_eq!(play(&mut *link, list, |_| None, 1_000_000_000).len(), 1);
    }

    /// The plug of either end breaks both directions.
    #[test]
    fn one_plug_breaks_both_ways() {
        let list = vec![
            (0, text("a.uart", &[1])),
            (0, text("b.uart", &[2])),
            (5_000, plug("b.uart", false)),
            (6_000, plug("b.uart", true)),
            (50_000, Do::Change(LinkChange::Restore)),
            (50_000, text("a.uart", &[3])),
        ];
        assert_eq!(run(list).0, ["11000 b.uart lost", "11000 a.uart lost", "61000 b.uart [3]"]);
    }

    /// Five bytes in one piece; the first bits reach the other end at 1,000, 11,000, 21,000, 31,000 and 41,000.
    #[test]
    fn a_receiver_that_starts_inside_a_piece() {
        let after = |off, on| run(vec![(0, text("a.uart", &[1, 2, 3, 4, 5])), (off, power("b.uart", false)), (on, power("b.uart", true))]);
        assert_eq!(after(100, 999), (vec!["51000 b.uart [1, 2, 3, 4, 5]".to_string()], 5));
        assert_eq!(after(100, 1_000), (vec!["51000 b.uart [2, 3, 4, 5]".to_string()], 4));
        assert_eq!(after(22_000, 30_999), (vec!["51000 b.uart [4, 5]".to_string()], 2));
        assert_eq!(after(22_000, 31_000), (vec!["51000 b.uart [5]".to_string()], 1));
        assert_eq!(after(22_000, 41_000), (vec!["51000 b.uart lost".to_string()], 0));
    }

    /// Byte 3 is lost by luck or by the start, never counted twice.
    #[test]
    fn a_start_inside_a_piece_that_has_lost_bytes() {
        let mut link = cable();
        let half = set("loss", Value::Decimal(mm_types::ExactDecimal::try_from("0.5".parse::<mm_types::Decimal>().unwrap()).unwrap()));
        let list = vec![(0, half), (0, text("a.uart", &[7; 50])), (100_000, power("b.uart", false)), (200_000, power("b.uart", true))];
        play(&mut *link, list, |_| None, 1_000_000_000);
        let c = link.counters();
        assert_eq!((c.sent.get(), c.in_flight.get()), (50, 0));
        assert!((1..30).contains(&c.delivered.get()), "{c:?}");
    }
}
