//! The block `ethernet-switch`: it learns which address is behind which port, and forwards whole frames.
//!
//! **What it does with a frame,** in the instant of its arrival: the source is learned for the port on which the frame came; a later frame from
//! another port moves it. A known destination gets the frame on its port only, or nowhere if that is the port of the arrival. An unknown one, a
//! broadcast and a multicast go to all other ports, in the order of their names. It sends only to ports on which a link ends.
//!
//! **The table:** an entry counts while its last frame came less than the setting `forget_after` ago. With `table_size` entries nothing new is
//! learned; what is known stays and can move.
//!
//! Its output `dropped` is the number of frames that its own ports did not take, because too many were waiting there.
//!
//! **Not modelled:** the time that a switch needs itself, groups that are learned (every multicast goes everywhere), VLANs, and loops between
//! switches (no spanning tree).

use crate::common::{Settings, Shown, advanced, count, started, whole};
use mm_contract::{Advance, Change, Done, Item, Line, Next, Offer, Part, PartChange, Refuse, Sending, Start, TimedText, Turn, What};
use mm_types::Time;
use std::collections::BTreeMap;

type Mac = [u8; 6];

#[derive(Default)]
pub struct EthernetSwitch {
    settings: Settings,
    /// Those with a link, in the order of their names.
    ports: Vec<String>,
    table: BTreeMap<Mac, Entry>,
    forget_after: u64,
    table_size: u64,
    dropped: u64,
    shown: Shown,
}

struct Entry {
    port: String,
    heard: Time,
}

/// Destination and source. None: the frame is too short to have them.
fn addresses(frame: &[u8]) -> Option<(Mac, Mac)> {
    Some((*frame.first_chunk()?, *frame.get(6..)?.first_chunk()?))
}

/// Broadcast is one of these too.
fn is_group(address: &Mac) -> bool {
    address[0] & 1 == 1
}

impl EthernetSwitch {
    fn change(&mut self, changes: &[Change]) -> Result<(), String> {
        for change in changes {
            if let Change::Part(PartChange::Setting { key, value }) = change {
                self.settings.insert(key.clone(), value.clone());
            }
        }
        self.forget_after = whole(&self.settings, "forget_after")?;
        self.table_size = whole(&self.settings, "table_size")?;
        Ok(())
    }

    fn counts(forget_after: u64, entry: &Entry, now: Time) -> bool {
        now.ns() - entry.heard.ns() < forget_after
    }

    fn learn(&mut self, address: Mac, port: &str, now: Time) {
        if !self.table.contains_key(&address) && self.table.len() as u64 >= self.table_size {
            let forget_after = self.forget_after;
            self.table.retain(|_, entry| Self::counts(forget_after, entry, now));
            if self.table.len() as u64 >= self.table_size {
                return;
            }
        }
        self.table.insert(address, Entry { port: port.into(), heard: now });
    }

    fn forward(&mut self, from: &str, frame: &[u8], now: Time, done: &mut Done) {
        let Some((destination, source)) = addresses(frame) else {
            done.notes.push(TimedText::new(now, format!("a frame of {} bytes at {from} has no addresses and was dropped", frame.len())));
            return;
        };
        let known = self.table.get(&destination).filter(|entry| !is_group(&destination) && Self::counts(self.forget_after, entry, now));
        for port in self.ports.iter().filter(|port| *port != from && known.is_none_or(|entry| entry.port == **port)) {
            done.sent.push(Sending::new(port, now, Offer::ethernet(frame)));
        }
        // No station sends from the address of a group, so it must not take a place in the table
        if !is_group(&source) {
            self.learn(source, from, now);
        }
    }
}

impl Part for EthernetSwitch {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        *self = EthernetSwitch { settings: start.settings.clone(), ..EthernetSwitch::default() };
        self.ports = start.ports.iter().filter(|(_, port)| port.connected && matches!(port.line, Some(Line::Ethernet(_)))).map(|(name, _)| name.clone()).collect();
        let done = self.change(&start.changes).map(|()| {
            let mut done = Done::new(start.part, Next::OnlyOnArrival);
            self.shown.say(&mut done, start.at, "dropped", count(0));
            done
        });
        started(start, done)
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        if let Err(why) = self.change(&advance.changes) {
            return advanced(advance, Err(why));
        }
        let mut done = Done::new(advance.part, Next::OnlyOnArrival);
        for arrival in &advance.arrivals {
            match &arrival.item {
                Item::Ethernet(e) => self.forward(&arrival.port, &e.frame.data, advance.time, &mut done),
                Item::Report(What::QueueFull { count }) => self.dropped = self.dropped.saturating_add(count.get()),
                _ => {}
            }
        }
        self.shown.say(&mut done, advance.time, "dropped", count(self.dropped));
        advanced(advance, Ok(done))
    }
}
