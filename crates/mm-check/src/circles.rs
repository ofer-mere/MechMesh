//! Circles of parts that pass frames on: a frame to everybody would go round for ever.

use crate::model::{Link, Model};
use crate::place::Thing;
use crate::report::Report;
use std::collections::HashMap;

/// Parts and links that are joined with each other. Each follows another one, and the one that follows itself stands for the group.
#[derive(Clone, Debug, Default)]
pub(crate) struct Joints<'m>(HashMap<&'m str, &'m str>);

impl<'m> Joints<'m> {
    fn head(&mut self, name: &'m str) -> &'m str {
        let mut at = name;
        loop {
            let next = *self.0.entry(at).or_insert(at);
            if next == at {
                break;
            }
            at = next;
        }
        // The next question is short then.
        self.0.insert(name, at);
        at
    }

    /// Join the two. Returns whether they were joined already.
    fn join(&mut self, a: &'m str, b: &'m str) -> bool {
        let (a, b) = (self.head(a), self.head(b));
        self.0.insert(b, a);
        a == b
    }
}

impl<'m> Model<'m> {
    /// The parts at this link that pass on what arrives, once for each of their ports.
    fn passing_on<'l>(&'l self, link: &'l Link) -> Vec<&'l str> {
        if !matches!(link.shape, "cable" | "bus") {
            return Vec::new();
        }
        let passes = |part: &str, port: &str| {
            let part = &self.parts[part];
            let port = &part.ports[port];
            !part.is_off() && self.type_of(port).str("class") == Some("frames") && part.def.strings("one_network").contains(&port.text("base"))
        };
        link.ends.iter().filter(|end| passes(&end.part, &end.port)).map(|end| end.part.as_str()).collect()
    }

    /// Every link that closes a circle. The others are joined first, in the order of the file.
    pub(crate) fn check_circles(&self, report: &mut Report) {
        let mut joints = Joints::default();
        for (path, link) in &self.links {
            if !self.checker.work.spend(link.ends.len() * 4) {
                return;
            }
            self.check_circle(path, link, &mut joints, report);
        }
    }

    /// The same for one link more, as if it were the last one. `there`: the name of a link that this one stands in for.
    pub(crate) fn check_one_circle(&self, path: &str, link: &Link, report: &mut Report) {
        if self.passing_on(link).len() < 2 {
            return;
        }
        let mut joints = Joints::default();
        let mut quiet = Report::new();
        for (other, link) in self.links.iter().filter(|(other, _)| *other != path) {
            if !self.checker.work.spend(link.ends.len() * 4) {
                return;
            }
            self.check_circle(other, link, &mut joints, &mut quiet);
        }
        self.check_circle(path, link, &mut joints, report);
    }

    fn check_circle<'l>(&'l self, path: &'l str, link: &'l Link, joints: &mut Joints<'l>, report: &mut Report) {
        let parts = self.passing_on(link);
        let Some((first, others)) = parts.split_first() else { return };
        let mut told = Vec::new();
        for part in others {
            if joints.join(first, part) && !told.contains(part) {
                told.push(part);
                let how = if first == part { format!("joins {part} with itself") } else { format!("joins {first} and {part}, which are joined already") };
                let message = format!("{how}. Both ends pass on what arrives, so a frame to everybody would go round for ever. Take one link of the circle away");
                self.error(report, "link-circle", Thing::Link(path), message);
            }
        }
    }
}
