//! What a part said and what is not used yet: every entry waits for its own time (rule 14.6).

use crate::Window;
use mm_contract::{Done, Next, Offer, PartRecord, PartSpec, Sending, Value};
use mm_types::Time;
use std::collections::{BTreeMap, BTreeSet};

/// The entries of one part, each kind in the order in which the part gave them.
#[derive(Default)]
pub struct Held {
    sent: Vec<(Time, String, Offer)>,
    outputs: BTreeMap<(Time, String), Value>,
    text: Vec<(Time, String)>,
    notes: Vec<(Time, String)>,
    /// From these moments on an answer to something that it sent may reach it (rule 13.5). What has passed closes nothing.
    closed: Vec<Time>,
}

impl Held {
    /// Takes the entries of an answer that [`check`] has accepted. For one output at one moment the newer answer wins.
    pub fn add(&mut self, done: Done, now: Time, window: &Window) {
        self.closed.retain(|at| *at > now);
        self.closed.extend(done.sent.iter().filter_map(|s| closes(s, window)));
        self.sent.extend(done.sent.into_iter().map(|s| (s.at, s.port, s.item)));
        self.outputs.extend(done.outputs.into_iter().map(|o| ((o.at, o.name), o.value)));
        self.text.extend(done.text.into_iter().map(|t| (t.at, t.text)));
        self.notes.extend(done.notes.into_iter().map(|t| (t.at, t.text)));
    }

    fn times(&self) -> impl Iterator<Item = Time> {
        let lists = self.text.iter().chain(&self.notes).map(|(at, _)| *at);
        lists.chain(self.sent.iter().map(|(at, ..)| *at)).chain(self.outputs.keys().map(|(at, _)| *at))
    }

    /// The time of the first entry.
    pub fn next(&self) -> Option<Time> {
        self.times().min()
    }

    /// How many entries are for a later moment.
    pub fn after(&self, now: Time) -> usize {
        self.times().filter(|at| *at > now).count()
    }

    pub fn len(&self) -> usize {
        self.sent.len() + self.outputs.len() + self.text.len() + self.notes.len()
    }

    /// Takes out what the part puts out, prints and notes now. None if it does nothing of this.
    pub fn record(&mut self, now: Time, name: &str) -> Option<PartRecord> {
        let mut record = PartRecord::new(now, name);
        while let Some(first) = self.outputs.first_entry().filter(|e| e.key().0 == now) {
            let ((_, output), value) = first.remove_entry();
            record.outputs.insert(output, value);
        }
        record.text = take(&mut self.text, |(at, _)| *at == now).map(|(_, text)| text).collect();
        record.notes = take(&mut self.notes, |(at, _)| *at == now).map(|(_, text)| text).collect();
        let silent = record.outputs.is_empty() && record.text.is_empty() && record.notes.is_empty();
        (!silent).then_some(record)
    }

    /// Takes out what the part sends now, in sending order: the port and the item.
    pub fn sent(&mut self, now: Time) -> impl Iterator<Item = (String, Offer)> {
        take(&mut self.sent, |(at, ..)| *at == now).map(|(_, port, item)| (port, item))
    }
}

/// Takes out the entries for which this holds. Both parts keep their order.
fn take<T>(list: &mut Vec<T>, now: impl Fn(&T) -> bool) -> std::vec::IntoIter<T> {
    let (out, rest) = if list.iter().all(&now) { (std::mem::take(list), vec![]) } else { std::mem::take(list).into_iter().partition(now) };
    *list = rest;
    out.into_iter()
}

/// The first moment that a send closes: `echo` after it, and never the moment of the send itself.
fn closes(s: &Sending, window: &Window) -> Option<Time> {
    window.echo.get(&s.port).and_then(|echo| s.at.after(echo.get().max(1)).ok())
}

/// What breaks the contract in this answer, as a sentence for the report. The answer has no error. `held` is what the part said
/// before: a send closes the window for all entries, whatever answers they stand in.
pub fn check(held: &Held, done: &Done, part: &PartSpec, now: Time, window: &Window) -> Result<(), String> {
    if let Next::Wake(at) = done.next {
        if at <= now {
            return Err(format!("at {} ns it asked to be woken at {} ns. A wake time must be later than now", now.ns(), at.ns()));
        }
    }
    if let Some(sending) = done.sent.iter().find(|s| !part.ports.contains_key(&s.port)) {
        return Err(format!("it sent something on the port {:?}, which it does not have", sending.port));
    }
    let mut seen = BTreeSet::new();
    if let Some(output) = done.outputs.iter().find(|o| !seen.insert((o.at, &o.name))) {
        return Err(format!("it gave the output {:?} two values for {} ns", output.name, output.at.ns()));
    }
    let texts = done.text.iter().chain(&done.notes).map(|t| t.at);
    let moments = done.sent.iter().map(|s| s.at).chain(done.outputs.iter().map(|o| o.at)).chain(texts);
    let moments: Vec<Time> = moments.collect();
    moments.iter().try_for_each(|at| check_moment(*at, now, window))?;
    let before = held.closed.iter().copied().filter(|at| *at > now);
    if let Some(closed) = done.sent.iter().filter_map(|s| closes(s, window)).chain(before).min() {
        if let Some(at) = moments.into_iter().chain(held.times()).find(|at| *at >= closed) {
            return Err(format!("it said something for {} ns. After what it sent, an answer may reach it from {} ns on, so it had to stop before", at.ns(), closed.ns()));
        }
    }
    Ok(())
}

/// Every entry lies in the window (rule 13.5).
fn check_moment(at: Time, now: Time, window: &Window) -> Result<(), String> {
    if at < now {
        Err(format!("at {} ns it said something for {} ns, which has passed", now.ns(), at.ns()))
    } else if at >= window.until {
        Err(format!("at {} ns it said something for {} ns. It may go only to before {} ns", now.ns(), at.ns(), window.until.ns()))
    } else {
        Ok(())
    }
}
