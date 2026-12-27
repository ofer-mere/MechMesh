//! What can be added to a project, and which values each thing can have: the form `library-1` of `proto/`.
//!
//! Nothing here knows a part, a link or a setting by its name. What a type can have comes from its definition, what a
//! port can have from the vocabulary, and what every thing can have from the schema of the project file.

use crate::checker::Checker;
use crate::files::is_in_part_folder;
use crate::library::{Library, is_readable_library};
use crate::model::{Libraries, MAX_ASSEMBLIES};
use crate::report::Report;
use crate::view::realism;
use mm_types::Value;
use mm_types::value::show_decimal;
use serde::Serialize;
use serde_json::Value as Json;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

/// Stands in a key for any one name.
const ANY: &str = "*";
/// The keys of a part that only some types have. Such a type says so itself, with its own choices.
const ONLY_SOME: [&str; 5] = ["version", "way", "start", "motion", "run"];
/// The one condition that every link has, so no link type lists it.
const CUT: &str = "cut";
/// The settings of a port whose values a definition can list, and the fact that lists them. The first two are speeds.
const LISTS: [(&str, &str); 4] = [("baud", "speeds"), ("bitrate", "speeds"), ("protocol", "protocols"), ("address", "addresses")];

static COMMON: LazyLock<Json> = LazyLock::new(|| schema(include_str!("../../../format/schema/common.schema.json")));
pub(crate) static PROJECT: LazyLock<Json> = LazyLock::new(|| schema(include_str!("../../../format/schema/project.schema.json")));

fn schema(text: &str) -> Json {
    serde_json::from_str(text).expect("a built-in schema file is valid JSON")
}

/// Why a question about a project has no answer. `code` is a fixed word for programs.
#[derive(Debug, Serialize)]
pub struct Refused {
    pub code: &'static str,
    pub text: String,
}

impl Refused {
    pub(crate) fn new(code: &'static str, text: impl Into<String>) -> Refused {
        Refused { code, text: text.into() }
    }
}

/// What a panel needs to draw one input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Field {
    pub key: Vec<String>,
    pub help: Option<String>,
    pub kind: String,
    /// An example of a unit that fits.
    pub unit: Option<String>,
    pub default: Option<String>,
    pub least: Option<String>,
    pub most: Option<String>,
    pub choices: Vec<String>,
    pub needed: bool,
}

/// The fields that do not depend on the type of the thing.
#[derive(Debug, Serialize)]
pub(crate) struct General {
    pub project: Vec<Field>,
    pub body: Vec<Field>,
    pub part: Vec<Field>,
    pub port: Vec<Field>,
    pub link: Vec<Field>,
}

#[derive(Serialize)]
struct Class<'v> {
    id: &'v str,
    name: &'v str,
    text: &'v str,
    line: &'v str,
    shows_realism: bool,
}

#[derive(Serialize)]
struct PortOfType {
    name: String,
    count: Option<u32>,
    r#type: Option<String>,
    class: Option<String>,
    fields: Vec<Field>,
}

#[derive(Serialize)]
struct PartType<'d> {
    r#type: String,
    name: &'d str,
    summary: Option<&'d str>,
    maker: Option<&'d str>,
    kind: &'d str,
    group: &'static str,
    placeholder_values: bool,
    realism: Json,
    ports: Vec<PortOfType>,
    fields: Vec<Field>,
}

#[derive(Serialize)]
struct LinkType<'d> {
    r#type: String,
    name: &'d str,
    summary: Option<&'d str>,
    maker: Option<&'d str>,
    shape: &'d str,
    placeholder_values: bool,
    realism: Json,
    fields: Vec<Field>,
}

#[derive(Serialize)]
struct Offer<'d> {
    form: &'static str,
    classes: Vec<Class<'d>>,
    parts: Vec<PartType<'d>>,
    links: Vec<LinkType<'d>>,
    fields: General,
}

/// The answer to a question about a project: `{"ok": …}` or `{"error": …}`, on one line.
pub(crate) fn answer(result: Result<impl Serialize, Refused>) -> String {
    let (word, body) = match result {
        Ok(ok) => ("ok", serde_json::to_string(&ok)),
        Err(refused) => ("error", serde_json::to_string(&refused)),
    };
    format!("{{\"{word}\":{}}}", body.expect("plain data can always be written as JSON"))
}

/// A value as a person types it. A list has no brackets.
pub(crate) fn typed(value: &Value) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Dec(d) => show_decimal(d),
        Value::Text(text) => text.clone(),
        Value::List(list) => list.iter().map(typed).collect::<Vec<_>>().join(", "),
        Value::Map(map) => map.iter().map(|(key, value)| format!("{key}: {}", typed(value))).collect::<Vec<_>>().join(", "),
    }
}

fn typed_json(value: &Json) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

fn names(key: &[&str]) -> Vec<String> {
    key.iter().map(ToString::to_string).collect()
}

/// A plain field without limits.
fn plain(key: Vec<String>, kind: &str) -> Field {
    Field { key, help: None, kind: kind.to_string(), unit: None, default: None, least: None, most: None, choices: Vec::new(), needed: false }
}

/// What the schema of the project file does not say about a key: the kind of its text, or the quantity of its numbers.
/// The schema only says "a number with a unit". Without a line here such a key still has a field, without a unit.
const MORE: [(&str, &[&str], &str); 19] = [
    ("project", &["world", "origin", "latitude"], "angle"),
    ("project", &["world", "origin", "longitude"], "angle"),
    ("project", &["world", "origin", "altitude"], "length"),
    ("project", &["world", "sky", ANY], "file"),
    ("project", &["world", "wind"], "speed"),
    ("project", &["world", "temperature"], "temperature"),
    ("project", &["world", "pressure"], "pressure"),
    ("project", &["world", "magnetic_field"], "magnetic-field"),
    ("project", &["time", ANY], "time"),
    ("body", &["mass"], "mass"),
    ("body", &["model"], "file"),
    ("body", &["attached_to"], "body"),
    ("part", &["body"], "body"),
    ("part", &["start_offset"], "time"),
    ("body", &["at"], "length"),
    ("body", &["size"], "length"),
    ("part", &["at"], "length"),
    ("port", &["at"], "length"),
    ("any", &["facing", ANY], "angle"),
];

fn more(group: &str, key: &[String]) -> Option<&'static str> {
    let is = |wanted: &[&str]| wanted.len() == key.len() && wanted.iter().zip(key).all(|(w, k)| *w == ANY || w == k);
    MORE.iter().find(|(of, wanted, _)| (*of == group || *of == "any") && is(wanted)).map(|(_, _, what)| *what)
}

/// Follow `$ref` to the piece of the common schema that it names. The description at the place of the `$ref` counts first.
fn follow(schema: &'static Json) -> (&'static Json, Option<&'static str>, Option<&'static str>) {
    let (mut at, mut name, mut help) = (schema, None, schema["description"].as_str());
    while let Some((_, target)) = at["$ref"].as_str().and_then(|r| r.split_once("#/$defs/")) {
        at = &COMMON["$defs"][target];
        name = Some(target);
        help = help.or(at["description"].as_str());
    }
    (at, name, help)
}

fn way_field(d: &Value) -> Option<Field> {
    let ways = d.map("ways");
    let choices = ways.keys().cloned().chain(["none".to_string()]).collect();
    (!ways.is_empty()).then(|| Field { choices, default: d.get("default_way").map(typed), ..plain(names(&["way"]), "choice") })
}

fn help_of(object: &str, key: &str) -> Option<String> {
    follow(&COMMON["$defs"][object]["properties"][key]).2.map(str::to_string)
}

/// What a person loads into this type of part, one value each. Programs and the files of a computer are lists, not values.
fn payload_fields(d: &Value) -> Vec<Field> {
    let payload = d.map("payload");
    let default_way = d.text("default_way");
    let mut out = Vec::new();
    if let Some(image) = payload.get("image") {
        out.push(Field { help: help_of("run", "image"), needed: image.as_str() == Some("required"), ..plain(names(&["run", "image"]), "text") });
    }
    if d.map("ways").values().any(|way| way.flag("gpu")) {
        out.push(Field { help: help_of("run", "gpu"), choices: names(&["true"]), ..plain(names(&["run", "gpu"]), "switch") });
    }
    for (name, slot) in payload.get("files").and_then(Value::as_map).into_iter().flatten() {
        let help = slot.str("help").map(str::to_string);
        out.push(Field { help, needed: slot.strings("needed_by").contains(&default_way), ..plain(names(&["run", "files", name]), "file") });
    }
    out
}

/// All definitions of these libraries that `wanted` lets through, with the type as the project writes it, sorted by it.
pub(crate) fn types_of(libraries: &Libraries, wanted: impl Fn(&Value) -> bool) -> impl Iterator<Item = (String, (&Arc<Value>, &Arc<Library>))> {
    let all = libraries.iter().flat_map(|(alias, library)| library.defs.iter().map(move |(id, d)| (format!("{alias}/{id}"), (d, library))));
    let mut out: Vec<_> = all.filter(|(_, (d, _))| wanted(d)).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter()
}

/// The first word of each key that a single copy of a counted part can have.
pub(crate) fn keys_of_a_copy() -> Vec<String> {
    COMMON["$defs"]["copy"]["properties"].as_object().into_iter().flat_map(|keys| keys.keys().cloned()).collect()
}

impl Checker {
    /// The base unit of a quantity.
    fn unit_of(&self, quantity: &str) -> Option<String> {
        self.quantities.map(quantity).get("base").map(Value::show)
    }

    /// All single values in one object of the schema, also those in objects inside it. Tables with free names are left out.
    fn walk(&self, group: &str, schema: &'static Json, key: &mut Vec<String>, needed: bool, out: &mut Vec<Field>) {
        let is_required = |name: &str| schema["required"].as_array().is_some_and(|all| all.iter().any(|r| r == name));
        for (name, inner) in schema["properties"].as_object().into_iter().flatten() {
            key.push(name.clone());
            let needed = needed && is_required(name);
            let (at, defined, help) = follow(inner);
            if at["properties"].is_object() && defined != Some("motion") {
                self.walk(group, at, key, needed, out);
            } else if let Some(field) = self.leaf(group, at, defined, key) {
                out.push(Field { help: help.map(str::to_string), default: inner.get("default").map(typed_json), needed, ..field });
            }
            key.pop();
        }
    }

    /// One value of the schema. Nothing for a table, a list of names, and what no person sets.
    fn leaf(&self, group: &str, at: &Json, defined: Option<&str>, key: &[String]) -> Option<Field> {
        let more = more(group, key);
        let with_unit = |kind: &str| Field { unit: more.and_then(|quantity| self.unit_of(quantity)), ..plain(key.to_vec(), kind) };
        let three = || at["type"] == "array" && at["minItems"] == 3 && at["maxItems"] == 3;
        let mut field = match (defined, at["type"].as_str()) {
            (Some("quantity" | "quantityOrRate"), _) => with_unit("quantity"),
            (Some("position"), _) => with_unit("position"),
            _ if three() => with_unit("position"),
            // `fixed`, or the name of the part that moves it.
            (Some("motion"), _) => plain(key.to_vec(), "mover"),
            _ if at["enum"].is_array() => Field { choices: at["enum"].as_array().into_iter().flatten().map(typed_json).collect(), ..plain(key.to_vec(), "choice") },
            _ if at["const"].is_boolean() => Field { choices: vec![at["const"].to_string()], ..plain(key.to_vec(), "switch") },
            (_, Some("boolean")) => plain(key.to_vec(), "switch"),
            (_, Some("integer")) => plain(key.to_vec(), "whole"),
            (_, Some("number")) => plain(key.to_vec(), "number"),
            (_, Some("string")) => plain(key.to_vec(), more.unwrap_or("text")),
            _ => return None,
        };
        field.least = at.get("minimum").map(typed_json);
        field.most = at.get("maximum").map(typed_json);
        Some(field)
    }

    /// A value that a definition or the vocabulary describes, with `type`, `default`, `min`, `max` and `choices`.
    fn described(&self, key: Vec<String>, spec: &Value) -> Field {
        let type_ = spec.text("type");
        let is_quantity = self.units.is_quantity(type_);
        let text = |name: &str| spec.get(name).map(typed);
        Field {
            help: spec.str("help").map(str::to_string),
            unit: if type_ == "position" { self.unit_of("length") } else { self.unit_of(type_) },
            default: text("default"),
            least: text("min"),
            most: text("max"),
            choices: spec.list("choices").iter().map(typed).collect(),
            needed: !spec.has("default") && !spec.flag("optional") && !spec.flag("unknown"),
            ..plain(key, if is_quantity { "quantity" } else { type_ })
        }
    }

    /// The fields that every thing of a kind can have.
    pub(crate) fn general_fields(&self, libraries: &Libraries) -> General {
        let of = |group: &str, schema: &'static Json| {
            let mut out = Vec::new();
            self.walk(group, schema, &mut Vec::new(), true, &mut out);
            out
        };
        let defs = &COMMON["$defs"];
        let mut port = of("port", &defs["portKeys"]);
        // The schema says too little about some of them to make a field.
        let of_schema = defs["portKeys"]["properties"].as_object().into_iter().flat_map(|keys| keys.keys());
        let missing: Vec<&String> = of_schema.filter(|name| port.iter().all(|field| field.key[0] != **name)).collect();
        port.extend(missing.into_iter().map(|name| plain(names(&[name]), "text")));
        for field in &mut port {
            // The vocabulary knows more about a setting of a port than the schema.
            if let Some(spec) = self.vocab.map("port_settings").get(&field.key[0]) {
                *field = Field { help: field.help.take(), needed: false, ..self.described(field.key.clone(), spec) };
            }
        }
        let mut link = of("link", &defs["link"]);
        // The other conditions stand at the types that have them.
        link.retain(|field| field.key[0] == CUT || !self.vocab.map("conditions").contains_key(&field.key[0]));
        for field in &mut link {
            if let Some(spec) = field.key.get(1).and_then(|name| self.vocab.map("port_settings").get(name)).filter(|_| field.key.len() == 2) {
                *field = Field { help: field.help.take(), needed: false, ..self.described(field.key.clone(), spec) };
            }
        }
        link.extend(self.vocab.map("conditions").get(CUT).map(|spec| self.condition(names(&["from", ANY, CUT]), spec, None)));
        // One of these keys holds the type, and which one follows from the type.
        let shapes: Vec<&str> = defs["link"]["oneOf"].as_array().into_iter().flatten().filter_map(|one| one["required"][0].as_str()).collect();
        link.retain(|field| field.key != ["way"] && !shapes.contains(&field.key[0].as_str()));
        let mut part = of("part", &defs["component"]);
        part.retain(|field| !ONLY_SOME.contains(&field.key[0].as_str()));
        let types = types_of(libraries, |d| d.text("kind") == "link").map(|(name, _)| name).collect();
        link.insert(0, Field { choices: types, needed: true, ..plain(names(&["type"]), "choice") });
        General { project: of("project", &PROJECT), body: of("body", &defs["body"]), part, port, link }
    }

    fn condition(&self, key: Vec<String>, spec: &Value, facts: Option<&Value>) -> Field {
        let default = facts.and_then(|facts| facts.get("default")).map(typed);
        Field { help: facts.and_then(|facts| facts.str("help")).map(str::to_string), default, needed: false, ..self.described(key, spec) }
    }

    /// The fields that this type of part has, beside the general ones or in place of them.
    pub(crate) fn part_fields(&self, d: &Value) -> Vec<Field> {
        let mut out: Vec<Field> = d.map("settings").iter().map(|(name, spec)| self.described(names(&["settings", name]), spec)).collect();
        if d.has("versions") {
            let help = d.map("versions").iter().map(|(name, version)| format!("{name}: {}", version.text("help"))).collect::<Vec<_>>().join(". ");
            out.push(Field { help: Some(help), choices: d.map("versions").keys().cloned().collect(), needed: true, ..plain(names(&["version"]), "choice") });
            // A version can add settings, or change them.
            for (name, spec) in d.map("versions").values().flat_map(|version| version.map("settings")) {
                if !d.map("settings").contains_key(name) && out.iter().all(|field| field.key != ["settings", name.as_str()]) {
                    out.push(self.described(names(&["settings", name]), spec));
                }
            }
        }
        if d.text("kind") == "assembly" {
            if d.map("bodies").values().any(|body| body.str("motion") == Some("free")) {
                out.push(Field { help: help_of("component", "motion"), needed: true, ..plain(names(&["motion"]), "mover") });
            }
            return out;
        }
        out.extend(way_field(d));
        out.extend(payload_fields(d));
        if d.has("starts") {
            out.push(Field { choices: d.list("starts").iter().map(typed).collect(), default: d.list("starts").first().map(typed), ..plain(names(&["start"]), "choice") });
        }
        out
    }

    /// The fields about which this port says more than the general ones: its usual value, or the values that it can have.
    fn port_fields(&self, port: &Value) -> Vec<Field> {
        let Some(type_) = self.port_type(port.text("type")) else { return Vec::new() };
        let mut out = Vec::new();
        if type_.has("roles") {
            // Without `roles` the definition has fixed the role.
            let default = port.get("role").map(typed);
            let choices: Vec<String> = if port.has("roles") { port.list("roles").iter().map(typed).collect() } else { default.iter().cloned().collect() };
            out.push(Field { needed: default.is_none(), default, choices, ..plain(names(&["role"]), "choice") });
        }
        for key in type_.strings("settings") {
            let Some(spec) = self.vocab.map("port_settings").get(key) else { continue };
            let general = Field { needed: false, ..self.described(names(&[key]), spec) };
            let mut own = general.clone();
            own.default = port.get(key).map(typed);
            own.needed = own.default.is_none() && type_.strings("needs").contains(&key) && !port.strings("unknown").contains(&key);
            if let Some((_, list)) = LISTS.iter().find(|(setting, list)| *setting == key && port.has(list)) {
                own.choices = port.list(list).iter().map(typed).collect();
            }
            if let ([low, high], true) = (port.list("speed_range"), LISTS[..2].iter().any(|(setting, _)| *setting == key)) {
                (own.least, own.most) = (Some(typed(low)), Some(typed(high)));
            }
            if own != general {
                out.push(own);
            }
        }
        out
    }

    /// The fields that this type of link has, beside the general ones.
    pub(crate) fn link_fields(&self, d: &Value) -> Vec<Field> {
        let mut out: Vec<Field> = d.map("settings").iter().map(|(name, spec)| self.described(names(&["settings", name]), spec)).collect();
        for (name, spec) in self.vocab.map("conditions") {
            let Some(facts) = d.map("conditions").get(name) else { continue };
            out.push(self.condition(names(&[name]), spec, Some(facts)));
            if d.text("shape") != "bus" {
                out.push(Field { default: None, ..self.condition(names(&["from", ANY, name]), spec, Some(facts)) });
            }
        }
        out.extend(way_field(d));
        out
    }

    /// The facts of a port of a definition. An assembly hands on a port of a part inside.
    fn port_of<'d>(&self, d: &'d Value, library: &'d Arc<Library>, name: &str, depth: usize) -> Option<&'d Value> {
        if d.text("kind") != "assembly" {
            let is_copy = |base: &String| name.strip_prefix(base.as_str()).is_some_and(|number| number.parse::<u32>().is_ok());
            let ports = d.map("ports");
            return ports.get(name).or_else(|| ports.iter().find(|(base, port)| port.has("count") && is_copy(base)).map(|(_, port)| port));
        }
        let (part, port) = d.map("ports").get(name)?.as_str()?.rsplit_once('.')?;
        let (mut d, mut library) = (d, library);
        let mut steps = part.split('/').peekable();
        while let Some(step) = steps.next() {
            let parts = d.map("components");
            // For a counted name its first copy stands: all copies have the same ports.
            let component = parts.get(step).or_else(|| parts.get(step.trim_end_matches(|c: char| c.is_ascii_digit())))?;
            let made = component.map("has_ports").get(port).filter(|_| steps.peek().is_none());
            if made.is_some() {
                return made;
            }
            let (alias, id) = component.text("type").split_once('/')?;
            library = if alias == "this" { library } else { library.others.get(alias)? };
            d = library.defs.get(id)?;
        }
        if depth == 0 { None } else { self.port_of(d, library, port, depth - 1) }
    }

    fn ports_of(&self, d: &Value, library: &Arc<Library>) -> Vec<PortOfType> {
        let is_assembly = d.text("kind") == "assembly";
        let describe = |name: &String, port: Option<&Value>| PortOfType {
            name: name.clone(),
            count: port.filter(|_| !is_assembly).and_then(|port| port.get("count")?.as_int()).and_then(|n| u32::try_from(n).ok()),
            r#type: port.and_then(|port| port.str("type")).map(str::to_string),
            class: port.and_then(|port| self.port_type(port.text("type"))?.str("class")).map(str::to_string),
            // What an assembly hands on is set at the part inside.
            fields: port.filter(|_| !is_assembly).map(|port| self.port_fields(port)).unwrap_or_default(),
        };
        d.map("ports").keys().map(|name| describe(name, self.port_of(d, library, name, MAX_ASSEMBLIES))).collect()
    }

    /// One word for a list of parts. It comes from facts of the definition, never from its name.
    /// `motion` is for the parts that say where a body is: a written path, or an outside program.
    fn group(&self, d: &Value, ports: &[PortOfType], joined: &HashSet<&str>) -> &'static str {
        let kind_of = |way: &str| d.map("ways").get(way).map_or("", |way| way.text("kind"));
        let payload = d.map("payload");
        // Files that a way needs to run the user's code, and not only a recording to play.
        let is_code = |file: &Value| file.strings("needed_by").into_iter().any(|way| matches!(kind_of(way), "program" | "stepped"));
        let runs_code =
            payload.get("programs").and_then(Value::as_bool) == Some(true) || payload.get("files").and_then(Value::as_map).is_some_and(|files| files.values().any(is_code));
        let moves = d.map("ways").get(d.text("default_way")).and_then(|way| way.str("moves"));
        let types: Vec<&Value> = ports.iter().filter_map(|port| self.port_type(port.r#type.as_deref()?)).collect();
        let class_of = |type_: &Value| self.vocab.map("classes").get(type_.text("class"));
        let is_quiet = |type_: &Value| class_of(type_).is_some_and(|class| class.text("line") == "quiet");
        // Something that no link type joins, such as the antenna of a GPS, only listens to the world.
        let is_radio = |type_: &&Value| class_of(type_).is_some_and(|class| class.flag("wireless")) && joined.contains(type_.text("medium"));
        let carries = types.iter().filter(|type_| !is_quiet(type_)).count();
        let has_many = ports.iter().any(|port| port.count.is_some() && d.strings("one_network").contains(&port.name.as_str()));
        if d.text("kind") == "assembly" {
            "assemblies"
        } else if runs_code {
            "computers"
        } else if moves.is_some_and(|moves| moves != "nothing") {
            "motion"
        } else if d.has("writes") {
            "actuators"
        } else if types.iter().any(is_radio) {
            "radios"
        } else if d.has("reads") {
            "sensors"
        } else if has_many || carries > 1 {
            "network"
        } else if carries == 0 && !types.is_empty() {
            "supply"
        } else {
            "others"
        }
    }

    fn offer<'d>(&'d self, libraries: &'d Libraries) -> Offer<'d> {
        let common = |d: &'d Value| (d.text("name"), d.str("summary"), d.str("maker"), d.flag("placeholder_values"), realism(d.str("default_way"), d));
        let joins = |d: &'d Value| d.strings("joins").into_iter().chain(d.map("sides").values().flat_map(|side| side.strings("joins")));
        let joined: HashSet<&str> = types_of(libraries, |d| d.text("kind") == "link").flat_map(|(_, (d, _))| joins(d)).collect();
        let parts = types_of(libraries, |d| d.text("kind") != "link" && !d.flag("base_only")).map(|(type_, (d, library))| {
            let (name, summary, maker, placeholder_values, realism) = common(d);
            let ports = self.ports_of(d, library);
            let group = self.group(d, &ports, &joined);
            PartType { r#type: type_, name, summary, maker, kind: d.text("kind"), group, placeholder_values, realism, ports, fields: self.part_fields(d) }
        });
        let links = types_of(libraries, |d| d.text("kind") == "link").map(|(type_, (d, _))| {
            let (name, summary, maker, placeholder_values, realism) = common(d);
            LinkType { r#type: type_, name, summary, maker, shape: d.text("shape"), placeholder_values, realism, fields: self.link_fields(d) }
        });
        let classes = self.vocab.map("classes").iter();
        let classes = classes.map(|(id, c)| Class { id, name: c.text("name"), text: c.text("text"), line: c.text("line"), shows_realism: c.flag("shows_realism") });
        Offer { form: "library-1", classes: classes.collect(), parts: parts.collect(), links: links.collect(), fields: self.general_fields(libraries) }
    }

    /// The project file that `path` means: a file, or a folder with a `project.yaml`. The error is a plain sentence.
    pub(crate) fn project_file(&self, path: &Path) -> Result<PathBuf, String> {
        let is_folder = path.is_dir();
        let path = if is_folder { path.join("project.yaml") } else { path.to_path_buf() };
        let file = self.show(&path);
        match self.look(&path).is_some_and(|_| !path.is_dir()) {
            true => Ok(path),
            false if is_folder => Err(format!("this folder has no project.yaml: {}", file.trim_end_matches("project.yaml"))),
            false => Err(format!("there is no such file: {file}")),
        }
    }

    /// Everything that can be added to the project in `path`, and the values that each thing can have, as `library-1`.
    ///
    /// Returns the answer and whether it is one. The outer error is a plain sentence: there is no project.
    pub fn library_answer(&mut self, path: &Path) -> Result<(String, bool), String> {
        let path = self.project_file(path)?;
        let project = match self.project_in(&path)? {
            Ok(project) => project,
            Err(refused) => return Ok((answer(Err::<(), _>(refused)), false)),
        };
        let beside = path.parent().unwrap_or(&path).to_path_buf();
        let mut libraries = Libraries::new();
        for (alias, source) in project.map("libraries") {
            if let Some(source) = source.as_str().filter(|source| is_readable_library(alias, source)) {
                let folder = self.library_folder(source, &beside);
                libraries.insert(alias.clone(), self.library(&folder, &mut Report::new()));
            }
        }
        Ok((answer(Ok(self.offer(&libraries))), true))
    }

    /// The project in this file. The inner error is an answer for a program, the outer one says that this is no project.
    pub(crate) fn project_in(&self, path: &Path) -> Result<Result<Value, Refused>, String> {
        let mut report = Report::new();
        let Some((project, _)) = self.read(path, &mut report).filter(|(data, _)| is_in_part_folder(path) || self.has_kind_of_its_name(path, data, &mut Report::new())) else {
            let why = report.items().first().map_or("it is no project", |finding| finding.message.as_str());
            return Ok(Err(Refused::new("unreadable", format!("{} cannot be read: {why}", self.show(path)))));
        };
        if project.text("kind") != "project" {
            return Err(format!("{} is a file of kind {}, not a project", self.show(path), project.text("kind")));
        }
        Ok(Ok(project))
    }
}
