//! What a person can do to a running system: the form `actions-1`, as `proto/actions.schema.json` describes it.
//!
//! The checker makes it, because it has the definitions. The session hands it on to a window. Nothing here computes anything.

use crate::Checker;
use crate::events::{never_right, not_built_condition};
use crate::in_run::InRun;
use crate::prepared::{Prepared, order_of};
use crate::system::Checked;
use crate::view::as_text;
use mm_contract::{Line, LinkSpec, PartSpec, Target, Value, Verb, WrittenEvent};
use mm_types::Value as Written;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A field that may be missing, but not `null`.
fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// `true` for what is left out.
fn none<T>(it: &Option<T>) -> bool {
    it.is_none()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionsForm {
    #[default]
    #[serde(rename = "actions-1")]
    One,
}

/// What a person can do to each thing while a run goes on. The checker makes it from the definitions; a window has no list of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actions {
    pub form: ActionsForm,
    /// In the order of the system view. A thing to which nothing can be done is not here.
    pub things: Vec<ThingActions>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThingActions {
    pub on: On,
    /// At least one.
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct On {
    pub kind: OnKind,
    /// The full name: `robot1/gps`, `robot1/gps.uart`.
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnKind {
    Part,
    Port,
    Link,
}

/// One thing to do. The call `act` gets [`event`](Action::event), with the text for `to` if there is a value, and with `for` if the person
/// wants it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Action {
    /// Verb and thing, ready to send: `cut` = `can`, or `set` = `can.delay`.
    pub event: WrittenEvent,
    /// The sentence for the button: "Cut the link".
    pub label: String,
    /// `for` and a time may be added.
    pub can_last: bool,
    /// Given exactly when the event is a `set`: what must be typed for `to`.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub value: Option<Field>,
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Action, D::Error> {
        let action = Action::deserialize(d)?;
        if action.event.contains_key("set") != action.value.is_some() {
            return Err(D::Error::custom("`value` is given exactly when the event is a `set`"));
        }
        Ok(action)
    }
}
impl Serialize for Action {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Action::serialize(self, s)
    }
}

/// What can be typed. Every value is as a person writes it, with its unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// The kind of quantity or value, in the words of the vocabulary: `time`, `share`, `switch`.
    pub kind: String,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub least: Option<String>,
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub most: Option<String>,
    /// Only one of these.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub choices: Option<Vec<String>>,
    /// The value at the beginning of the run.
    #[serde(default, deserialize_with = "given", skip_serializing_if = "none")]
    pub usual: Option<String>,
}

/// What can be typed for one thing that changes, and its value at the beginning.
struct Change {
    /// `can.delay`
    path: String,
    key: String,
    usual: String,
}

impl Checker {
    /// What a person can do to each thing of this run. `prepared`: from [`Checker::prepared`] with the same `checked`.
    ///
    /// Only what has an effect is offered: no power switch for a part that is silent, no plug of a port on which nothing travels, and no value
    /// that no link of this version can change. A value that counts for one sender alone (`can.from.drive.can.delay`) is not offered; an event can
    /// ask for it all the same.
    pub fn actions(&self, checked: &Checked, prepared: &Prepared) -> Actions {
        let mut out = Actions { form: ActionsForm::One, things: vec![] };
        let Some(flat) = &checked.system else { return out };
        let model = flat.model(self, &checked.file);
        let run = InRun { checker: self, flat, model: &model, no: vec![], notes: vec![] };
        let system = &prepared.system;
        let mut changes = run.changes(&system.parts, &system.links);
        let parts: HashMap<&str, &PartSpec> = system.parts.iter().map(|part| (part.name.as_str(), part)).collect();
        let links: HashMap<&str, &LinkSpec> = system.links.iter().map(|link| (link.name.as_str(), link)).collect();
        let power = || vec![plain("power_off", "Switch the power off", true), plain("power_on", "Switch the power on", false), plain("restart", "Restart", false)];
        let running = |name: &str| parts.get(name).is_some_and(|part| part.behaviour.is_some());
        let mut seen = HashSet::new();
        for placed in &flat.parts {
            let name = placed.name.as_str();
            // An assembly stands before the first part inside it, as in the system view
            if running(name) {
                for (slash, _) in name.match_indices('/') {
                    if seen.insert(&name[..slash]) {
                        out.add(OnKind::Part, &name[..slash], power());
                    }
                }
            }
            let Some(part) = parts.get(name) else { continue };
            if running(name) {
                let mut actions = power();
                actions.extend(run.sets(changes.remove(name)));
                out.add(OnKind::Part, name, actions);
            }
            for port in placed.is.ports.keys().filter(|port| part.ports.get(*port).is_some_and(|port| port.connected)) {
                let path = format!("{name}.{port}");
                let mut actions = vec![plain("unplug", "Pull the plug", true), plain("plug_in", "Put the plug back in", false)];
                if running(name) {
                    actions.extend(run.sets(changes.remove(&path)));
                }
                out.add(OnKind::Port, &path, actions);
            }
        }
        for name in flat.links.iter().map(|link| link.name.as_str()).filter(|name| links.contains_key(name)) {
            let mut actions = vec![plain("cut", "Cut the link", true), plain("restore", "Repair the link", false)];
            actions.extend(run.sets(changes.remove(name)));
            out.add(OnKind::Link, name, actions);
        }
        out
    }
}

impl Actions {
    /// `actions`: each event still without its thing, if it is no `set`.
    fn add(&mut self, kind: OnKind, path: &str, mut actions: Vec<Action>) {
        for action in &mut actions {
            action.event.values_mut().filter(|thing| thing.is_empty()).for_each(|thing| *thing = path.to_string());
        }
        self.things.push(ThingActions { on: On { kind, path: path.to_string() }, actions });
    }
}

fn plain(verb: &str, label: &str, can_last: bool) -> Action {
    Action { event: [(verb.to_string(), String::new())].into_iter().collect(), label: label.to_string(), can_last, value: None }
}

impl InRun<'_> {
    /// What can be set during the run, for each thing by its full name.
    fn changes(&self, parts: &[PartSpec], links: &[LinkSpec]) -> BTreeMap<String, Vec<Change>> {
        let mut out: BTreeMap<String, Vec<Change>> = BTreeMap::new();
        self.each_change(parts, links, |on, written, type_| {
            let (thing, key) = match &on {
                Target::Setting { part, key } | Target::Fault { part, key } => (part.clone(), key),
                Target::Port { port, key } => {
                    // The only value of a port that a link of this version can change
                    let answers = parts.binary_search_by(|part| part.name.as_str().cmp(port.part())).ok().and_then(|i| parts[i].ports.get(port.port()));
                    if key != "answer_delay" || !matches!(answers.and_then(|port| port.line.as_ref()), Some(Line::I2c(_))) {
                        return;
                    }
                    (port.to_string(), key)
                }
                Target::Link { link, key, .. } => (link.clone(), key),
                _ => return,
            };
            let key = key.clone();
            let usual = written.map(as_text).or_else(|| self.nothing_in_words(type_));
            let (path, _, _) = order_of(&Verb::Set { on, to: Value::Switch(false) });
            if let Some(usual) = usual {
                out.entry(thing).or_default().push(Change { path, key, usual });
            }
        });
        out
    }

    /// What a value is before anybody sets it, as a person writes it.
    fn nothing_in_words(&self, type_: &str) -> Option<String> {
        match type_ {
            "switch" => Some("false".to_string()),
            "whole" | "number" => Some("0".to_string()),
            _ => self.checker.units.quantity(type_).map(|quantity| format!("0{}", quantity.base)),
        }
    }

    fn sets(&self, changes: Option<Vec<Change>>) -> Vec<Action> {
        changes.into_iter().flatten().filter(|change| not_built_condition(&change.key).is_none()).filter_map(|change| self.set(change)).collect()
    }

    fn set(&self, change: Change) -> Option<Action> {
        let Change { path, key, usual } = change;
        let target = self.model.resolve(&path).ok()?;
        let type_ = target.type_.as_deref()?;
        let limit = |limit: &str| target.spec.as_ref().and_then(|spec| spec.get(limit)).filter(|value| never_right(self.checker, &key, value).is_none()).map(as_text);
        let choices: Vec<String> = target.spec.iter().flat_map(|spec| spec.list("choices")).map(as_text).collect();
        let mut label = format!("Set {}", key.replace('_', " "));
        if let Some(help) = self.help(&path, &key) {
            label = format!("{label}: {help}");
        }
        let value = Field {
            kind: if type_ == "ratio" { "share" } else { type_ }.to_string(),
            least: limit("min"),
            most: limit("max"),
            choices: Some(choices).filter(|choices| !choices.is_empty()),
            usual: Some(usual),
        };
        Some(Action { event: [("set".to_string(), path)].into_iter().collect(), label, can_last: true, value: Some(value) })
    }

    /// What the definition says about a setting, a condition or a fault.
    fn help(&self, path: &str, key: &str) -> Option<&str> {
        let name = path.strip_suffix(key)?.strip_suffix('.')?;
        let def: &Written = match self.model.links.get(name) {
            Some(link) => &link.def,
            None => &self.model.parts.get(name)?.def,
        };
        ["settings", "conditions", "faults"].iter().find_map(|group| def.map(group).get(key)?.str("help"))
    }
}
