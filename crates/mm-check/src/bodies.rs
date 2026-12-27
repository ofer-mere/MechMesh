//! Bodies: who moves them, what they carry, and which part needs one.

use crate::fit::way_name;
use crate::model::{Body, Model, Motion, Part};
use crate::place::Thing;
use crate::report::{Level, Report};
use indexmap::IndexMap;
use mm_types::Value;
use std::collections::{BTreeSet, HashSet};

/// The bodies that each part moves.
type Moved<'m> = IndexMap<String, Vec<&'m str>>;

/// Is there an entry with this name in `joints` or `frames`? They are a list of names, or a map with facts for each name.
fn names_one(group: Option<&Value>, name: &str) -> bool {
    match group {
        Some(Value::Map(entries)) => entries.contains_key(name),
        Some(Value::List(entries)) => entries.iter().any(|e| e.as_str() == Some(name)),
        _ => false,
    }
}

impl Model<'_> {
    /// The full name of the part that moves this body. Nothing if it is fixed.
    pub(crate) fn motion(&self, body: &Body) -> Option<String> {
        match &body.motion {
            Motion::Fixed => None,
            Motion::By(name) => Some(format!("{}{name}", body.prefix)),
            Motion::Free => match self.moved_by.get(&body.prefix) {
                Some(Some(Motion::By(name))) => Some(name.clone()),
                _ => None,
            },
        }
    }

    /// The part that moves this body, if there is one. A body that is `fixed` on another one moves with it.
    fn mover(&self, name: &str) -> Option<String> {
        let mut seen = HashSet::new();
        let mut name = name.to_string();
        while seen.insert(name.clone()) {
            let body = self.bodies.get(&name)?;
            if let Some(mover) = self.motion(body) {
                return Some(mover);
            }
            name = format!("{}{}", body.prefix, body.facts.str("attached_to")?);
        }
        None
    }

    /// Is each body moved by one part that can do it, and is every place that a body names there?
    pub(crate) fn check_bodies(&self, report: &mut Report) {
        let mut moved = Moved::new();
        let work = &self.checker.work;
        for (name, body) in &self.bodies {
            work.begin(|| format!("the body {name}"));
            let places = body.facts.map("joints").len() + body.facts.map("frames").len();
            if !work.look(1 + places) {
                return;
            }
            self.check_body(name, body, &mut moved, report);
            if work.is_over() {
                return;
            }
        }
        for (path, part) in &self.parts {
            self.check_place(path, part, &moved, report);
        }
    }

    fn check_body<'m>(&'m self, name: &'m str, body: &Body, moved: &mut Moved<'m>, report: &mut Report) {
        if body.motion == Motion::Free && matches!(self.moved_by.get(&body.prefix), Some(None | Some(Motion::Free))) {
            let assembly = body.prefix.trim_end_matches('/');
            let message = format!("nobody says who moves its body '{name}'. Write motion: {{ by: <the part that moves it> }} on this assembly, or motion: fixed");
            self.error(report, "motion-source", Thing::Part(assembly), message);
        }
        self.check_body_values(name, &body.facts, report);
        if let Some(by) = self.motion(body) {
            match self.parts.get(&by) {
                None if self.is_lost_part(&by) => {}
                None => self.error(report, "motion-source", Thing::Body(name), format!("is moved by '{by}', which does not exist")),
                Some(part) if part.moves() == "nothing" => {
                    let message = format!("is moved by {by}, but {} with way '{}' does not compute motion", part.def.text("id"), way_name(&part.way));
                    self.error(report, "motion-source", Thing::Body(name), message);
                }
                Some(part) => {
                    let is_named_inside = match body.motion {
                        Motion::By(_) => self.is_alone || !body.prefix.is_empty(),
                        _ => self.moved_from_inside.contains(&body.prefix),
                    };
                    if is_named_inside && part.moves() != "one-body" {
                        let message = format!(
                            "is moved by {by}, which can move many bodies, and an assembly cannot bring such a part: two robots could then never push each other. Write motion: free. The project names the part that moves it"
                        );
                        self.error(report, "assembly-motion", Thing::Body(name), message);
                    }
                    moved.entry(by.clone()).or_default().push(name);
                    let is_physics = !part.def.strings("reads").is_empty() && part.def.map("ports").is_empty();
                    if !body.facts.has("mass") && !body.facts.has("model") && is_physics {
                        self.note(report, "body-mass", Thing::Body(name), format!("has no 'mass' and no 'model', so {by} must invent how heavy it is"));
                    }
                }
            }
            if let Some(carrier_body) = body.facts.str("attached_to") {
                if let Some(carrier) = self.mover(&format!("{}{carrier_body}", body.prefix)).filter(|c| *c != by) {
                    let message =
                        format!("is moved by {by}, but it rides on {carrier_body}, which is moved by {carrier}. Joined bodies push on each other, so one part must move both");
                    self.error(report, "joined-bodies", Thing::Body(name), message);
                }
            }
        }
        let mut seen: HashSet<String> = [name.to_string()].into_iter().collect();
        let mut carrier = body.facts.str("attached_to");
        while let Some(up) = carrier {
            // A name is written out and looked up for each step of the way (measured: about 0.3 millionths of a second).
            if !self.checker.work.spend(20) {
                return;
            }
            let up = format!("{}{up}", body.prefix);
            let Some(next) = self.bodies.get(&up).filter(|_| !seen.contains(&up)) else {
                self.error(report, "attached-to", Thing::Body(name), format!("'{up}' does not exist or is a circle"));
                break;
            };
            carrier = next.facts.str("attached_to");
            seen.insert(up);
        }
    }

    /// Mass, size, joints and frames: units, and names that belong together.
    fn check_body_values(&self, name: &str, facts: &Value, report: &mut Report) {
        if let Some(value) = facts.get("mass") {
            self.check_quantity(report, Thing::Body(name), "mass", value, "mass", None);
        }
        if let Some(Err(e)) = facts.get("size").map(|size| self.checker.check_size(size)) {
            self.error(report, "bad-value", Thing::Body(name), format!("size: {e}"));
        }
        for group in ["joints", "frames"] {
            for (entry, place) in facts.map(group) {
                for problem in self.checker.place_problems(place) {
                    self.error(report, "bad-value", Thing::Body(name), format!("{group}.{entry}.{problem}"));
                }
                if let Some(Err(e)) = place.get("radius").map(|radius| self.checker.measure(radius, "joint-radius")) {
                    self.error(report, "bad-value", Thing::Body(name), format!("{group}.{entry}.radius: {e}"));
                }
            }
        }
        for problem in self.checker.place_problems(facts) {
            self.error(report, "bad-value", Thing::Body(name), problem);
        }
        for (frame, place) in facts.map("frames") {
            if let Some(joint) = place.str("joint").filter(|j| !names_one(facts.get("joints"), j)) {
                self.error(report, "unknown-joint", Thing::Body(name), format!("frame {frame}: there is no joint '{joint}'"));
            }
        }
    }

    /// Where a part sits, and whether it needs a body or a joint.
    fn check_place(&self, path: &str, part: &Part, moved: &Moved, report: &mut Report) {
        let can = part.moves();
        let moves = moved.get(path).map_or(&[][..], Vec::as_slice);
        if can != "nothing" && moves.is_empty() && !self.lost_movers.contains(path) {
            let message = format!("computes motion with way '{}', but no body is moved by it. Name it in 'motion', or set its way to none", way_name(&part.way));
            self.error(report, "motion-source", Thing::Part(path), message);
        }
        if can == "one-body" && moves.len() > 1 {
            self.error(report, "motion-source", Thing::Part(path), format!("can move one body, but moves {}", moves.join(", ")));
        }
        if !moves.is_empty() && !part.def.map("ports").is_empty() {
            let message = "moves its body with physics inside its own program. A fault in a motor, battery or bus on the canvas will not change the motion";
            self.warning(report, "built-in-physics", Thing::Part(path), message);
        }
        let body = part.body.as_ref().and_then(|name| self.bodies.get(name));
        if let (Some(name), None) = (&part.body, body) {
            self.error(report, "unknown-body", Thing::Part(path), format!("there is no body '{name}'"));
        }
        let writes: BTreeSet<&str> = part.def.strings("writes").into_iter().chain(part.way_facts().strings("writes")).collect();
        let mut needs = writes.clone();
        needs.extend(part.def.strings("reads").into_iter().chain(part.way_facts().strings("reads")));
        let needs_joint = needs.iter().any(|word| word.starts_with("joint"));
        if part.body.is_none() && !needs.is_empty() && can == "nothing" && !part.is_off() {
            let needs: Vec<&str> = needs.into_iter().collect();
            self.error(report, "needs-body", Thing::Part(path), format!("uses {} from the world, so it must be on a body", needs.join(", ")));
        } else if part.body.is_none() {
            // One missing body is one mistake, also if both words need it.
            let words = [("joint", &part.joint), ("frame", &part.frame)];
            let on_it: Vec<String> = words.iter().filter_map(|(word, name)| Some(format!("{word} '{}'", name.as_ref().filter(|name| *name != "none")?))).collect();
            if !on_it.is_empty() {
                let have = if on_it.len() == 1 { "has" } else { "have" };
                self.warning(report, "needs-body", Thing::Part(path), format!("{} {have} no meaning, because the part is on no body", on_it.join(" and ")));
            }
        }
        for (word, name) in [("joint", &part.joint), ("frame", &part.frame)] {
            let (Some(name), Some(on), Some(body)) = (name, &part.body, body) else { continue };
            let is_on_a_bench = word == "joint" && name == "none";
            if !is_on_a_bench && !names_one(body.facts.get(&format!("{word}s")), name) {
                self.error(report, &format!("unknown-{word}"), Thing::Part(path), format!("body {on} has no {word} '{name}'"));
            }
        }
        if part.joint.as_deref().is_some_and(|joint| joint != "none") && body.is_some() && !needs_joint {
            let message = format!("stands at the joint '{}', but it neither drives nor measures one, so it moves nothing", part.joint.as_deref().unwrap_or(""));
            self.add_finding(report, Level::Notice, "moves-nothing", Thing::Part(path), message);
        }
        if part.joint.is_none() && ["joint_torque", "joint_velocity", "joint_position"].iter().any(|w| writes.contains(w)) {
            self.error(report, "needs-joint", Thing::Part(path), "drives a joint, so it needs 'joint'. On a bench without an arm, write joint: none");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    #[test]
    fn who_moves_what() {
        assert_eq!(
            project(
                "components: { p1: { type: lib/physics }, p2: { type: lib/physics }, s: { type: lib/switch } }
bodies: { a: { motion: { by: p1 }, mass: 1kg }, b: { motion: { by: s } }, c: { motion: { by: x } }, d: { motion: { by: p1 }, attached_to: e }, e: { motion: { by: p2 }, model: ./e.urdf } }"
            ),
            [
                "error[motion-source] p b: is moved by s, but switch with way 'model' does not compute motion",
                "error[motion-source] p c: is moved by 'x', which does not exist",
                "not-checked[body-mass] p d: has no 'mass' and no 'model', so p1 must invent how heavy it is",
                "error[joined-bodies] p d: is moved by p1, but it rides on e, which is moved by p2. Joined bodies push on each other, so one part must move both",
            ]
        );
    }

    #[test]
    fn places_of_parts() {
        let bodies = "bodies: { a: { motion: fixed, attached_to: b, joints: [left] }, b: { motion: fixed, attached_to: a, mass: 5V } }";
        assert_eq!(
            project(&format!(
                "components: {{ m: {{ type: lib/motor }}, m2: {{ type: lib/motor, body: a, joint: right }}, o: {{ type: lib/motor, body: c, joint: left }}, p: {{ type: lib/motor, body: a, joint: none }} }}\n{bodies}"
            )),
            [
                "error[attached-to] p a: 'a' does not exist or is a circle",
                "error[bad-value] p b: mass: '5V' is a voltage, but a mass is needed",
                "error[attached-to] p b: 'b' does not exist or is a circle",
                "error[needs-body] p m: uses joint_torque from the world, so it must be on a body",
                "error[needs-joint] p m: drives a joint, so it needs 'joint'. On a bench without an arm, write joint: none",
                "error[unknown-joint] p m2: body a has no joint 'right'",
                "error[unknown-body] p o: there is no body 'c'",
            ]
        );
    }
}
