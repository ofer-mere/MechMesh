//! Every place in the files of a project that names a thing.
//!
//! `rename` and `remove` both work from this one list, so they cannot disagree. A path under `set` of an assembly is not
//! in it: it counts from inside the assembly. Nor is the inner name of `robot5/gps`: only the first name belongs to the
//! project.

use super::names::{copies, copy_of, steps};
use super::scene::{Open, Scene, value_at};
use super::{Kind, Line, Refusal, UseLine};
use mm_format::Step;
use mm_types::Value;

/// In which file a place stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InFile {
    Project,
    Layout,
    /// `project.local.yaml` belongs to one PC. It is only read.
    Local,
}

/// What `remove` does with a place that names something that goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fix {
    /// This goes.
    Cut(Vec<Step>),
    /// An end of this link goes, and with it the link if it cannot live without.
    End(String),
    /// A body needs a motion, so it stands still from now on.
    Fixed(Vec<Step>),
    /// Reported, never changed.
    Keep,
}

/// One name in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Named {
    pub kind: Kind,
    pub word: String,
    /// Where it begins in the text.
    start: usize,
}

/// A place that names one or more things.
#[derive(Clone, Debug)]
pub(super) struct Use {
    pub file: InFile,
    pub at: Vec<Step>,
    /// The names stand in the key, not in the value.
    is_key: bool,
    /// The text of the key or the value.
    pub written: String,
    pub names: Vec<Named>,
    /// One sentence for a person.
    pub text: String,
    pub fix: Fix,
    /// Where the test stands that this test needs. A test is no thing with a name of its own here, so `names` is empty then.
    pub needs: Option<Vec<Step>>,
}

impl Use {
    pub(super) fn names_one_of(&self, kind: Kind, words: &[String]) -> bool {
        self.names.iter().any(|named| named.kind == kind && words.contains(&named.word))
    }

    /// The change that writes new names in the place of the old ones.
    pub(super) fn renamed(&self, kind: Kind, new: &dyn Fn(&str) -> Option<String>) -> Option<mm_format::edit::Change> {
        let mut text = self.written.clone();
        // From the last one to the first, so that the starts stay right.
        for named in self.names.iter().rev().filter(|named| named.kind == kind) {
            if let Some(name) = new(&named.word) {
                text.replace_range(named.start..named.start + named.word.len(), &name);
            }
        }
        let at = self.at.clone();
        (text != self.written).then(|| match self.is_key {
            true => mm_format::edit::Change::RenameKey { at, name: text },
            false => mm_format::edit::Change::Put { at, value: Value::from(text) },
        })
    }

    pub(super) fn line(&self, scene: &Scene) -> Line {
        let (file, line) = scene.place_of(self.file, &self.at);
        Line { file, line, text: self.text.clone() }
    }

    pub(super) fn use_line(&self, scene: &Scene) -> UseLine {
        let Line { file, line, text } = self.line(scene);
        UseLine { file, line, text, goes: self.fix != Fix::Keep }
    }
}

/// Where the names stand.
enum Written<'t> {
    Key(&'t str),
    Value(&'t str),
}

struct List<'v> {
    project: &'v Value,
    uses: Vec<Use>,
}

/// The first name of a text: up to the first mark that no name can hold.
fn first_word(text: &str) -> &str {
    let end = text.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')).unwrap_or(text.len());
    &text[..end]
}

impl List<'_> {
    fn part_or_link(&self, word: &str) -> Kind {
        let is_part = self.project.map("components").contains_key(word) || copy_of(self.project, word).is_some();
        if !is_part && self.project.map("links").contains_key(word) { Kind::Link } else { Kind::Part }
    }

    /// All names in a path such as `gps.uart.baud`, `bodies.robot.moved` or `cable.from.gps.uart.loss`.
    fn in_path(&self, path: &str) -> Vec<Named> {
        let word = first_word(path);
        let rest = &path[word.len()..];
        if rest.starts_with('/') {
            return vec![Named { kind: Kind::Part, word: word.to_string(), start: 0 }];
        }
        match word {
            "" | "world" | "time" => Vec::new(),
            "bodies" => {
                let start = word.len() + 1;
                let body = path.get(start..).map_or("", first_word);
                if body.is_empty() { Vec::new() } else { vec![Named { kind: Kind::Body, word: body.to_string(), start }] }
            }
            _ => {
                let kind = self.part_or_link(word);
                let mut names = vec![Named { kind, word: word.to_string(), start: 0 }];
                // The sender of one direction: a port, or the side of a service, which has no second name.
                if let Some(sender) = rest.strip_prefix(".from.").filter(|sender| kind == Kind::Link && sender.split('.').count() > 2) {
                    names.push(Named { kind: Kind::Part, word: first_word(sender).to_string(), start: word.len() + ".from.".len() });
                }
                names
            }
        }
    }

    fn add(&mut self, file: InFile, at: Vec<Step>, written: Written, names: Vec<Named>, text: String, fix: Fix) {
        if !names.is_empty() {
            let (is_key, written) = match written {
                Written::Key(text) => (true, text.to_string()),
                Written::Value(text) => (false, text.to_string()),
            };
            self.uses.push(Use { file, at, is_key, written, names, text, fix, needs: None });
        }
    }

    /// A value that is a path.
    fn path(&mut self, at: Vec<Step>, path: &str, text: String, fix: Fix) {
        self.add(InFile::Project, at, Written::Value(path), self.in_path(path), text, fix);
    }

    /// A text that is one name and nothing else.
    fn name(&mut self, at: Vec<Step>, kind: Kind, name: &str, text: String, fix: Fix) {
        self.add(InFile::Project, at, Written::Value(name), vec![Named { kind, word: name.to_string(), start: 0 }], text, fix);
    }

    fn links(&mut self) {
        for (link, facts) in self.project.map("links") {
            let at = |more: &[Step]| [&steps(&["links", link]), more].concat();
            let shape = crate::wiring::SHAPES.into_iter().find(|shape| facts.has(shape)).unwrap_or("link");
            let mut end = |at: Vec<Step>, port: &Value| {
                let port = port.as_str().unwrap_or("");
                self.path(at, port, format!("the {shape} {link} ends at {port}"), Fix::End(link.clone()));
            };
            match facts.get("ports") {
                Some(Value::List(ports)) => ports.iter().enumerate().for_each(|(n, port)| end(at(&["ports".into(), n.into()]), port)),
                Some(Value::Map(sides)) => {
                    for (side, ports) in sides {
                        for (n, port) in ports.as_list().unwrap_or(&[]).iter().enumerate() {
                            end(at(&["ports".into(), side.as_str().into(), n.into()]), port);
                        }
                    }
                }
                _ => {}
            }
            for sender in facts.map("from").keys().filter(|sender| sender.contains('.')) {
                let here = at(&["from".into(), sender.as_str().into()]);
                self.add(
                    InFile::Project,
                    here.clone(),
                    Written::Key(sender),
                    self.in_path(sender),
                    format!("the {shape} {link} has values for what {sender} sends"),
                    Fix::Cut(here),
                );
            }
        }
    }

    fn flows(&mut self) {
        for (flow, facts) in self.project.map("flows") {
            let whole = steps(&["flows", flow]);
            for key in ["from", "to"] {
                let path = facts.text(key);
                self.path(steps(&["flows", flow, key]), path, format!("the flow {flow} goes {key} {path}"), Fix::Cut(whole.clone()));
            }
            for (n, link) in facts.strings("over").into_iter().enumerate() {
                let at = [steps(&["flows", flow, "over"]), vec![n.into()]].concat();
                self.path(at.clone(), link, format!("the flow {flow} goes over {link}"), Fix::Cut(at));
            }
        }
    }

    fn bodies_and_parts(&mut self) {
        let mover = |facts: &Value| facts.map("motion").get("by").and_then(Value::as_str).map(str::to_string);
        for (part, facts) in self.project.map("components") {
            let at = |more: &[&str]| [&steps(&["components", part]), &steps(more)[..]].concat();
            if let Some(body) = facts.str("body") {
                self.name(at(&["body"]), Kind::Body, body, format!("{part} is on the body {body}"), Fix::Cut(at(&["body"])));
            }
            if let Some(by) = mover(facts) {
                self.name(at(&["motion", "by"]), Kind::Part, &by, format!("{part} is moved by {by}"), Fix::Cut(at(&["motion"])));
            }
            for (entry, does) in facts.map("stand_in") {
                if let Some(to) = does.get("ethernet").and_then(|frame| frame.str("to")) {
                    let text = format!("the entry {entry} in the list of {part} sends to {to}");
                    self.path(at(&["stand_in", entry, "ethernet", "to"]), to, text, Fix::Cut(at(&["stand_in", entry])));
                }
            }
            for (copy, own) in facts.map("copies") {
                let here = at(&["copies", copy]);
                let named = vec![Named { kind: Kind::Part, word: copy.clone(), start: 0 }];
                self.add(InFile::Project, here.clone(), Written::Key(copy), named, format!("{copy} has values of its own"), Fix::Cut(here));
                if let Some(body) = own.str("body") {
                    let here = at(&["copies", copy, "body"]);
                    self.name(here.clone(), Kind::Body, body, format!("{copy} is on the body {body}"), Fix::Cut(here));
                }
            }
        }
        for (body, facts) in self.project.map("bodies") {
            let at = |more: &[&str]| [&steps(&["bodies", body]), &steps(more)[..]].concat();
            if let Some(by) = mover(facts) {
                self.name(at(&["motion", "by"]), Kind::Part, &by, format!("the body {body} is moved by {by}"), Fix::Fixed(at(&["motion"])));
            }
            if let Some(carrier) = facts.str("attached_to") {
                self.name(at(&["attached_to"]), Kind::Body, carrier, format!("the body {body} is attached to {carrier}"), Fix::Cut(at(&["attached_to"])));
            }
        }
    }

    fn variants(&mut self) {
        for (variant, changes) in self.project.map("variants") {
            for (path, value) in changes.as_map().into_iter().flatten() {
                let at = steps(&["variants", variant, path]);
                self.add(InFile::Project, at.clone(), Written::Key(path), self.in_path(path), format!("the variant {variant} sets {path}"), Fix::Cut(at.clone()));
                // The mover of a body inside an assembly counts from there.
                if let Some(by) = value.str("by").filter(|_| !path.contains('/')) {
                    self.name([at.clone(), steps(&["by"])].concat(), Kind::Part, by, format!("in the variant {variant}, {by} moves something"), Fix::Cut(at));
                }
            }
        }
    }

    fn tests(&mut self, above: &[Step], tests: &Value, of: &str) {
        for (test, facts) in tests.as_map().into_iter().flatten() {
            if let Some(path) = facts.str("check") {
                let at = [above, &[test.as_str().into()]].concat();
                self.path([&at[..], &["check".into()]].concat(), path, format!("the test {test}{of} checks {path}"), Fix::Cut(at));
            }
            for (n, need) in facts.strings("needs").into_iter().enumerate() {
                // One of the same scenario comes first, then one of the project.
                let needed = if tests.has(need) { [above, &[need.into()]].concat() } else { steps(&["tests", need]) };
                let whole = [above, &[test.as_str().into()]].concat();
                self.uses.push(Use {
                    file: InFile::Project,
                    at: [&whole[..], &["needs".into(), n.into()]].concat(),
                    is_key: false,
                    written: need.to_string(),
                    names: Vec::new(),
                    text: format!("the test {test}{of} needs the test {need}"),
                    fix: Fix::Cut(whole),
                    needs: Some(needed),
                });
            }
        }
    }

    fn scenarios(&mut self) {
        const NAME_THINGS: [&str; 10] = ["set", "cut", "restore", "power_off", "power_on", "stop", "start", "restart", "unplug", "plug_in"];
        for (scenario, facts) in self.project.map("scenarios") {
            let at = |more: &[Step]| [&steps(&["scenarios", scenario]), more].concat();
            for (n, event) in facts.list("events").iter().enumerate() {
                for verb in NAME_THINGS {
                    if let Some(path) = event.str(verb) {
                        let whole = at(&["events".into(), n.into()]);
                        let text = format!("event {} of the scenario {scenario}: {verb} {path}", n + 1);
                        self.path([&whole[..], &[verb.into()]].concat(), path, text, Fix::Cut(whole));
                    }
                }
            }
            for (n, path) in facts.strings("expect_crash").into_iter().enumerate() {
                let here = at(&["expect_crash".into(), n.into()]);
                self.path(here.clone(), path, format!("in the scenario {scenario}, {path} may crash"), Fix::Cut(here));
            }
            if let Some(tests) = facts.get("tests") {
                self.tests(&at(&["tests".into()]), tests, &format!(" of the scenario {scenario}"));
            }
        }
        if let Some(tests) = self.project.get("tests") {
            self.tests(&steps(&["tests"]), tests, "");
        }
    }

    fn accepted(&mut self) {
        for (n, entry) in self.project.list("accepted").iter().enumerate() {
            let place = entry.text("at");
            let word = first_word(place);
            // A finding about a body has only its name as the place.
            let is_body = self.part_or_link(word) == Kind::Part
                && !self.project.map("components").contains_key(word)
                && copy_of(self.project, word).is_none()
                && self.project.map("bodies").contains_key(word);
            let names = if is_body { vec![Named { kind: Kind::Body, word: word.to_string(), start: 0 }] } else { self.in_path(place) };
            let whole: Vec<Step> = vec!["accepted".into(), n.into()];
            self.add(
                InFile::Project,
                [&whole[..], &["at".into()]].concat(),
                Written::Value(place),
                names,
                format!("the finding {} at {place} is accepted", entry.text("rule")),
                Fix::Cut(whole),
            );
        }
    }

    fn drawing(&mut self, layout: &Value) {
        for (group, kind) in [("components", Kind::Part), ("links", Kind::Link)] {
            for name in layout.map(group).keys() {
                let at = steps(&[group, name]);
                let named = vec![Named { kind, word: name.clone(), start: 0 }];
                self.add(InFile::Layout, at.clone(), Written::Key(name), named, format!("the place of {name} in the drawing"), Fix::Cut(at));
            }
        }
    }

    fn local(&mut self, local: &Value) {
        for port in local.map("real_ports").keys() {
            let at = steps(&["real_ports", port]);
            self.add(InFile::Local, at, Written::Key(port), self.in_path(port), format!("{port} is joined to a real device on this PC"), Fix::Keep);
        }
    }
}

/// All of them, in the order of the table in the design: first the project, then the files beside it.
pub(super) fn all(project: &Value, layout: &Value, local: &Value) -> Vec<Use> {
    let mut list = List { project, uses: Vec::new() };
    list.links();
    list.flows();
    list.bodies_and_parts();
    list.variants();
    list.scenarios();
    list.accepted();
    list.drawing(layout);
    list.local(local);
    list.uses
}

/// The names under which others know this thing: for a counted part also each copy.
pub(super) fn words(project: &Value, kind: Kind, name: &str) -> Vec<String> {
    let more = if kind == Kind::Part { copies(project, name) } else { Vec::new() };
    std::iter::once(name.to_string()).chain(more).collect()
}

impl Scene<'_> {
    /// Every place that names something, in all files of the project.
    pub(super) fn uses(&self) -> Result<Vec<Use>, Refusal> {
        Ok(all(&self.project.data, &self.layout()?.data, &self.local.data))
    }

    fn file(&self, file: InFile) -> Option<&Open> {
        match file {
            InFile::Project => Some(&self.project),
            InFile::Layout => self.layout().ok(),
            InFile::Local => Some(&self.local),
        }
    }

    pub(super) fn place_of(&self, file: InFile, at: &[Step]) -> (String, usize) {
        self.file(file).map_or((String::new(), 1), |open| (open.name.clone(), open.line(at)))
    }

    /// The sentence that comments and scripts keep the old name, if there may be one in them. The lines are those of the
    /// files before the whole request, as in the list of what is gone.
    pub(super) fn what_was_not_changed(&self, words: &[String]) -> Option<String> {
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let is_named = |text: &str| text.split(|c| !is_word(c)).any(|word| words.iter().any(|name| name == word));
        let lines = |of: &Open| -> Vec<usize> {
            let text = of.text.as_deref().unwrap_or("").replace("\r\n", "\n");
            // A `#` in a quoted text counts too: a line too many does no harm.
            let numbered = text.split(['\n', '\r']).enumerate().filter(|(_, line)| line.split_once('#').is_some_and(|(_, comment)| is_named(comment)));
            numbered.map(|(n, _)| of.first_line(n + 1)).collect()
        };
        let project = &self.project.data;
        let mut scripts: Vec<usize> = Vec::new();
        let mut script = |at: Vec<Step>| scripts.extend(value_at(project, &at).map(|_| self.project.first_line(self.project.line(&at))));
        let of_tests = |tests: &Value| tests.as_map().into_iter().flatten().map(|(name, _)| name.clone()).collect::<Vec<_>>();
        project.get("tests").map(of_tests).into_iter().flatten().for_each(|test| script(steps(&["tests", &test, "script"])));
        for (name, scenario) in project.map("scenarios") {
            script(steps(&["scenarios", name, "script"]));
            scenario.get("tests").map(of_tests).into_iter().flatten().for_each(|test| script(steps(&["scenarios", name, "tests", &test, "script"])));
        }
        let numbers = |mut all: Vec<usize>| {
            all.sort_unstable();
            all.dedup();
            let word = if all.len() == 1 { "line" } else { "lines" };
            format!("{word} {}", all.iter().map(usize::to_string).collect::<Vec<_>>().join(", "))
        };
        let mut places = Vec::new();
        for open in [Some(&self.project), self.layout().ok()].into_iter().flatten() {
            let found = lines(open);
            if !found.is_empty() {
                places.push(format!("a comment has the name in {} of {}", numbers(found), open.name));
            }
        }
        if !scripts.is_empty() {
            places.push(format!("a script may have it, see {} of {}", numbers(scripts), self.project.name));
        }
        (!places.is_empty()).then(|| format!("Comments and scripts were not changed: {}.", places.join("; ")))
    }
}

/// `body` of a part that is on a body, for the keys that mean nothing without it.
pub(super) fn needs_the_body(project: &Value, body_key: &[Step]) -> Vec<Vec<Step>> {
    let Some((_, part)) = body_key.split_last() else { return Vec::new() };
    let keys = ["joint", "frame"].map(|key| [part, &[Step::from(key)]].concat());
    keys.into_iter().filter(|at| value_at(project, at).is_some()).collect()
}
