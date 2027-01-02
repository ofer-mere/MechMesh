//! The block `contact`: a contact between two pins, as in a stop button or a limit switch.
//!
//! On its port `contact` it drives the level of the setting `closes_to` (`high` or `low`) while it is closed, and nothing (`open`) while it is
//! open. The setting `pressed` opens it, in the instant in which it changes. It has no rhythm, so its start offset changes nothing: a contact is
//! closed before anybody looks. It has no outputs and no faults, and it does not bounce.

use crate::common::{Settings, advanced, started, switch, text};
use mm_contract::{Advance, Change, Done, Level, Next, Offer, Part, PartChange, PartId, Refuse, Sending, Start, Turn};
use mm_types::Time;

const PORT: &str = "contact";

#[derive(Default)]
pub struct Contact {
    settings: Settings,
    /// What it drives now. None: it has said nothing yet.
    drives: Option<Level>,
}

impl Contact {
    fn change(&mut self, changes: &[Change]) {
        for change in changes {
            if let Change::Part(PartChange::Setting { key, value }) = change {
                self.settings.insert(key.clone(), value.clone());
            }
        }
    }

    fn turn(&mut self, part: PartId, now: Time) -> Result<Done, String> {
        let closed = match text(&self.settings, "closes_to")? {
            "high" => Level::High,
            "low" => Level::Low,
            other => return Err(format!("the setting closes_to must be high or low, not {other:?}")),
        };
        let level = if switch(&self.settings, "pressed")? { Level::Open } else { closed };
        let mut done = Done::new(part, Next::OnlyOnArrival);
        if self.drives != Some(level) {
            self.drives = Some(level);
            done.sent.push(Sending::new(PORT, now, Offer::level(level)));
        }
        Ok(done)
    }
}

impl Part for Contact {
    fn start(&mut self, start: &Start) -> Result<Turn, Refuse> {
        *self = Contact { settings: start.settings.clone(), drives: None };
        self.change(&start.changes);
        let done = if start.ports.contains_key(PORT) { self.turn(start.part, start.at) } else { Err(format!("this part needs a port called {PORT}")) };
        started(start, done)
    }

    fn advance(&mut self, advance: &Advance) -> Turn {
        self.change(&advance.changes);
        advanced(advance, self.turn(advance.part, advance.time))
    }
}
