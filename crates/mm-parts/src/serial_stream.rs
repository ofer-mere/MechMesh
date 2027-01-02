//! The block `serial-stream`: it sends lines of text at a steady rate and counts what it receives.
//!
//! **What it sends.** Each entry of a message's `sends` is one rhythm. Its name is also the name of a text setting: the
//! message `line` sends the text of the setting `line` and a line feed, on the message's port. A message without such a
//! setting is refused at the start. This is a convention of this block; the project format has no key for the content
//! of a message yet.
//!
//! **Rhythm.** Beat `k` is at `begin + k / rate`, where `begin` is the moment of the start plus the start offset. Each beat
//! is computed from there, so no rounded period is ever added up. Beat 0 is at `begin` itself. After a later start the
//! rhythm begins anew. Every beat sends the whole line, also when the line is longer than the wire can carry before the
//! next beat: then the bytes wait in the link, as they would in a real port's buffer.
//!
//! **What it receives.** It counts the bytes and the lines. A line ends at a line feed. A line that arrives in several
//! pieces counts once. Its outputs are `bytes_received`, `lines_received` and `last_line`, and only those that changed
//! are put out. It answers no set-up language.

use mm_contract::{Advance, Arrival, CONTRACT, Done, Item, Next, Offer, Output, Part, Refuse, Sending, Start, TimedText, Turn, Value};
use mm_types::{Rhythm, Time};
use std::collections::BTreeMap;

/// The bytes of one unfinished line that are kept. A stream without a line feed must not fill the memory: what is beyond
/// is dropped from `last_line`, and still counted as bytes. The number is a choice.
const LONGEST_KEPT_LINE: usize = 1024;

#[derive(Default)]
pub struct SerialStream {
    beats: Vec<Beat>,
    /// The unfinished line of each port.
    partial: BTreeMap<String, Vec<u8>>,
    bytes: u64,
    lines: u64,
    last_line: Option<String>,
    /// What was put out last: bytes, lines, last line.
    said: (u64, u64, Option<String>),
}

/// One rhythm of one message.
struct Beat {
    port: String,
    data: Vec<u8>,
    rhythm: Rhythm,
    /// The number of the next beat.
    k: u64,
}

impl SerialStream {
    fn receive(&mut self, arrival: &Arrival, notes: &mut Vec<TimedText>, now: Time) {
        let data = match &arrival.item {
            Item::Bytes(b) => &b.data,
            _ => {
                notes.push(TimedText::new(now, format!("something that is not bytes arrived at {} and was ignored", arrival.port)));
                return;
            }
        };
        self.bytes = self.bytes.saturating_add(data.len() as u64);
        let partial = self.partial.entry(arrival.port.clone()).or_default();
        for &byte in data {
            if byte == b'\n' {
                self.lines = self.lines.saturating_add(1);
                self.last_line = Some(String::from_utf8_lossy(partial).into_owned());
                partial.clear();
            } else if partial.len() < LONGEST_KEPT_LINE {
                partial.push(byte);
            }
        }
    }

    /// Sends every beat that is due now and says when the next one is.
    fn turn(&mut self, now: Time, mut done: Done) -> Done {
        for beat in &mut self.beats {
            while beat.rhythm.beat(beat.k).is_some_and(|t| t <= now) {
                done.sent.push(Sending::new(beat.port.clone(), now, Offer::bytes(beat.data.clone())));
                beat.k += 1;
            }
        }
        // A rhythm with no further beat in this run answers None
        done.next = self.beats.iter().filter_map(|b| b.rhythm.beat(b.k)).min().map_or(Next::OnlyOnArrival, Next::Wake);
        done
    }

    fn outputs(&mut self, now: Time) -> Vec<Output> {
        let mut out = vec![];
        let count = |n: u64| Value::try_from(i64::try_from(n).unwrap_or(i64::MAX)).ok();
        if self.bytes != self.said.0 {
            out.extend(count(self.bytes).map(|v| Output::new(now, "bytes_received", v)));
        }
        if self.lines != self.said.1 {
            out.extend(count(self.lines).map(|v| Output::new(now, "lines_received", v)));
        }
        if self.last_line != self.said.2 {
            out.extend(self.last_line.clone().map(|v| Output::new(now, "last_line", Value::Text(v))));
        }
        self.said = (self.bytes, self.lines, self.last_line.clone());
        out
    }
}

impl Part for SerialStream {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        let refuse = |why: String| Refuse::new(start.part, why);
        if start.contract != CONTRACT {
            return Err(refuse(format!("this part speaks contract {CONTRACT}, not {}", start.contract)));
        }
        *self = SerialStream::default();
        let begin = start.at.after(start.start_offset.ns()).map_err(|e| refuse(e.to_string()))?;
        // Maps: the order of the beats is the order of the names, the same in every run
        for (group, message) in &start.messages {
            if !start.ports.contains_key(&message.port) {
                return Err(refuse(format!("the message {group} goes over the port {}, which this part does not have", message.port)));
            }
            for (name, rate) in &message.sends {
                let Some(Value::Text(text)) = start.settings.get(name) else {
                    return Err(refuse(format!("the message {name} of {group} needs a text setting called {name}: this block sends the text of that setting and a line feed")));
                };
                let rhythm = Rhythm::new(*rate, begin).map_err(|e| refuse(format!("the message {name} of {group}: {e}")))?;
                let mut data = text.clone().into_bytes();
                data.push(b'\n');
                self.beats.push(Beat { port: message.port.clone(), data, rhythm, k: 0 });
            }
        }
        Ok(Turn::Done(self.turn(start.at, Done::new(start.part, Next::OnlyOnArrival))))
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        let mut done = Done::new(advance.part, Next::OnlyOnArrival);
        for arrival in &advance.arrivals {
            self.receive(arrival, &mut done.notes, advance.time);
        }
        done.outputs = self.outputs(advance.time);
        Turn::Done(self.turn(advance.time, done))
    }
}
