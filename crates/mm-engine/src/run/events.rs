//! Step 1 of an instant: what somebody asked for happens. And the two ways into it from outside: the source of the events, and
//! [`Run::act`].

use super::{PartLife, Run, one_link_each};
use crate::{Progress, RunError};
use mm_contract::{Asked, Change, ChangeError, Does, Dropped, Event, EventRecord, EventSource, LinkError, PartChange, PortChange, Present, Record, Sink, Target, Value};
use mm_types::Time;
use std::collections::BTreeMap;

/// What of a part can be changed.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Thing {
    Setting(String),
    Fault(String),
    Plug(String),
    /// The port and the key.
    Port(String, String),
}

/// None for a kind of change that this engine does not know: it is told as it is, and never compared.
fn thing(change: &Change) -> Option<(Thing, Value)> {
    Some(match change.clone() {
        Change::Part(PartChange::Setting { key, value }) => (Thing::Setting(key), value),
        Change::Part(PartChange::Fault { key, value }) => (Thing::Fault(key), value),
        Change::Port { port, change: PortChange::Plug { inside } } => (Thing::Plug(port), Value::Switch(inside)),
        Change::Port { port, change: PortChange::Value { key, value } } => (Thing::Port(port, key), value),
        _ => return None,
    })
}

/// What is different at one part from the beginning of the run, for [`Start::changes`](mm_contract::Start::changes).
#[derive(Default)]
pub struct Differs {
    beginning: BTreeMap<Thing, Value>,
    /// Each thing once, in the order in which it was last changed.
    changes: Vec<Change>,
}

impl Differs {
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    fn note(&mut self, change: Change) {
        if let Some((thing_now, value)) = thing(&change) {
            self.changes.retain(|other| thing(other).is_none_or(|(other, _)| other != thing_now));
            // Every plug is inside at the beginning
            let inside = matches!(thing_now, Thing::Plug(_)) && value == Value::Switch(true);
            if inside || self.beginning.get(&thing_now) == Some(&value) {
                return;
            }
        }
        self.changes.push(change);
    }
}

impl<S: Sink> Run<S> {
    pub fn set_events(&mut self, events: Box<dyn EventSource>, present: &Present) {
        for (target, value) in &present.values {
            let (part, thing) = match target.clone() {
                Target::Setting { part, key } => (part, Thing::Setting(key)),
                Target::Fault { part, key } => (part, Thing::Fault(key)),
                Target::Port { port, key } => (port.part().to_string(), Thing::Port(port.port().into(), key)),
                // No part is told anything about a link
                _ => continue,
            };
            if let Some(part) = self.number(&part) {
                self.parts[part].differs.beginning.insert(thing, value.clone());
            }
        }
        self.events = Some(events);
    }

    pub fn act(&mut self, asked: Asked) -> Result<Time, ChangeError> {
        if self.next_time().is_none() {
            // Nobody else knows that a run has ended early, so the source is not asked
            return Err(ChangeError::new("the run is over then"));
        }
        let does = asked.verb.does();
        self.known(&does).map_err(ChangeError::new)?;
        does.for_links(&self.system).into_iter().try_for_each(|(link, change)| self.links[link].link.can_change(&change))?;
        let events = self.events.as_mut().ok_or_else(|| ChangeError::new("nothing can be changed in this run"))?;
        events.add(asked, self.last)
    }

    /// The error is a sentence.
    fn known(&self, does: &Does) -> Result<(), String> {
        let (what, name, known) = match does {
            Does::Link { link, .. } => ("link", link.clone(), self.system.links.iter().any(|l| l.name == *link)),
            Does::Part { part, .. } | Does::Power { part, .. } | Does::Restart { part } => ("part", part.clone(), self.number(part).is_some()),
            Does::Port { port, .. } => ("port", port.to_string(), self.system.port(port).is_some()),
            _ => return Ok(()),
        };
        if known { Ok(()) } else { Err(format!("there is no {what} {name}")) }
    }

    /// The whole of step 1. An error ends the run at once.
    pub(super) fn change(&mut self, now: Time, first: bool, progress: &mut Progress) -> Result<(), RunError> {
        let mut drops = vec![];
        let changed = self.change_all(now, first, progress, &mut drops);
        let written = self.put_drops(now, drops);
        changed.and(written)
    }

    fn change_all(&mut self, now: Time, first: bool, progress: &mut Progress, drops: &mut Vec<(usize, Dropped)>) -> Result<(), RunError> {
        if first {
            let off: Vec<String> = self.system.parts.iter().filter(|p| !p.powered).map(|p| p.name.clone()).collect();
            off.into_iter().try_for_each(|part| self.change_links(now, &Does::Power { part, on: false }, drops))?;
        }
        let Some(source) = self.events.as_mut().filter(|source| source.next() == Some(now)) else { return Ok(()) };
        let mut events = vec![];
        source.take(now, &mut progress.asked, &mut events);
        for asked in progress.asked.clone() {
            self.put(Record::Asked(asked))?;
        }
        events.into_iter().try_for_each(|event| self.apply(now, event, progress, drops))
    }

    fn apply(&mut self, now: Time, event: Event, progress: &mut Progress, drops: &mut Vec<(usize, Dropped)>) -> Result<(), RunError> {
        // Whoever made the source has looked at every name and every moment
        let wrong = |why: String| RunError::BadHost(format!("an event of {} ns cannot be: {why}", now.ns()));
        self.known(&event.does).map_err(wrong)?;
        if event.at != now {
            return Err(wrong(format!("its moment is {} ns", event.at.ns())));
        }
        let does = event.does.clone();
        let record = EventRecord::new(event);
        self.put(Record::Event(record.clone()))?;
        progress.events.push(record);
        match &does {
            Does::Power { part, on } => {
                let part = self.number(part).unwrap_or_default();
                if (self.parts[part].life != PartLife::Off) == *on {
                    return Ok(());
                }
                self.change_links(now, &does, drops)?;
                if *on { self.power_on(part) } else { self.power_off(part) }
            }
            Does::Restart { part } => {
                let part = self.number(part).unwrap_or_default();
                self.change_links(now, &does, drops)?;
                self.power_off(part);
                self.power_on(part);
            }
            Does::Part { part, change } => {
                self.change_links(now, &does, drops)?;
                self.tell(part, Change::Part(change.clone()));
            }
            Does::Port { port, change } => {
                self.change_links(now, &does, drops)?;
                self.tell(port.part(), Change::Port { port: port.port().into(), change: change.clone() });
            }
            _ => self.change_links(now, &does, drops)?,
        }
        Ok(())
    }

    /// Every link that this concerns hears it, and is then due in this instant.
    fn change_links(&mut self, now: Time, does: &Does, drops: &mut Vec<(usize, Dropped)>) -> Result<(), RunError> {
        let mut out = vec![];
        for (number, change) in does.for_links(&self.system) {
            let link = &mut self.links[number];
            if let Err(why) = link.link.change(now, &change) {
                let error = LinkError::ChangeRefused(why);
                link.error = Some(error.clone());
                return Err(RunError::Link { link: self.system.links[number].name.clone(), error });
            }
            link.link.drops(now, &mut out);
            drops.extend(one_link_each(number, &mut out));
            (link.next, link.due) = (link.link.next(), true);
        }
        Ok(())
    }

    /// The part is told in step 3, if it has a turn then, and at each later start as long as it is true.
    fn tell(&mut self, part: &str, change: Change) {
        if let Some(part) = self.number(part) {
            let part = &mut self.parts[part];
            part.differs.note(change.clone());
            part.changes.push(change);
        }
    }

    fn power_off(&mut self, part: usize) {
        self.forget(part);
        self.parts[part].life = PartLife::Off;
    }

    fn power_on(&mut self, part: usize) {
        self.parts[part].life = PartLife::with_power(&self.system.parts[part]);
    }
}
