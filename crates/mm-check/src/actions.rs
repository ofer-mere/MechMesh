//! What a person can do to a running system: the form `actions-1`, as `proto/actions.schema.json` describes it.
//!
//! The checker makes it, because it has the definitions. The session hands it on to a window. Nothing here computes anything.

use mm_contract::WrittenEvent;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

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
