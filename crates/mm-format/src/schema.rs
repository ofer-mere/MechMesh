//! The shape check: does a file have the keys and kinds of value that the format allows?
//!
//! The shapes are written as JSON Schema files (`format/schema/*.json`, draft
//! 2020-12), so that editors and other tools can use the same files. This module
//! evaluates exactly the keywords those files use. It is not a general JSON Schema
//! library: it knows no `format`, no `$dynamicRef`, no `prefixItems` and no
//! references to the network.
//!
//! The errors, their order and their wording follow the Python package
//! `jsonschema` (MIT licence), because the reference checker of MechMesh is built
//! on it and both must point at the same line of a file. Nothing is copied from
//! that package; the behaviour was rebuilt from its results.

use crate::strict::Step;
use mm_types::units::show_number;
use mm_types::value::quote;
use mm_types::{Decimal, Value};
use regex::Regex;
use serde_json::Value as Json;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::Mutex;

/// One thing that does not fit the shape.
#[derive(Clone, Debug)]
pub struct SchemaError {
    /// The schema keyword that failed, for example `required`.
    pub keyword: &'static str,
    /// Where in the data, counted from the value that was checked.
    pub path: Vec<Step>,
    pub message: String,
    /// For "none of these fit": why each alternative did not fit.
    pub context: Vec<SchemaError>,
    /// Does the value at least have the type that the failing schema asks for?
    matches_type: bool,
    /// Is a number with a point the only thing wrong here? `2.0` has the size of a whole number, but it is not one.
    is_point: bool,
}

/// The schema files, ready for use.
pub struct Schemas {
    docs: HashMap<String, Json>,
    patterns: Mutex<HashMap<String, Regex>>,
}

const FILES: [(&str, &str); 4] = [
    ("common", include_str!("../../../format/schema/common.schema.json")),
    ("definition", include_str!("../../../format/schema/definition.schema.json")),
    ("helper-files", include_str!("../../../format/schema/helper-files.schema.json")),
    ("project", include_str!("../../../format/schema/project.schema.json")),
];

impl Default for Schemas {
    fn default() -> Schemas {
        Schemas::built_in()
    }
}

impl Schemas {
    /// The schema files that are built into this program.
    pub fn built_in() -> Schemas {
        let docs = FILES.iter().map(|(name, text)| (name.to_string(), serde_json::from_str(text).expect("a built-in schema file is not valid JSON"))).collect();
        Schemas { docs, patterns: Mutex::new(HashMap::new()) }
    }

    /// Everything in `data` that does not fit the schema file `name` (`project`, `definition` or `helper-files`).
    pub fn errors(&self, name: &str, data: &Value) -> Vec<SchemaError> {
        let mut out = Vec::new();
        self.descend(name, &self.docs[name], data, &mut out);
        out
    }

    /// The errors a person should see: for each one, the most telling reason and its place.
    ///
    /// "This key was not expected" only repeats a mistake that another message explains,
    /// so those are shown only when there is nothing else.
    pub fn findings(&self, name: &str, data: &Value) -> Vec<(Vec<Step>, String)> {
        let found = self.errors(name, data);
        let shown: Vec<&SchemaError> = found.iter().filter(|e| e.keyword != "unevaluatedProperties").collect();
        let shown = if shown.is_empty() { found.iter().collect() } else { shown };
        shown
            .into_iter()
            .map(|e| {
                let (path, best) = best_match(e);
                (path, best.message.chars().take(200).collect())
            })
            .collect()
    }

    fn matches(&self, pattern: &str, text: &str) -> bool {
        let mut cache = self.patterns.lock().unwrap();
        if !cache.contains_key(pattern) {
            cache.insert(pattern.to_string(), Regex::new(pattern).unwrap_or_else(|e| panic!("a schema file holds a pattern that cannot be read: {pattern}: {e}")));
        }
        cache[pattern].is_match(text)
    }

    fn is_valid(&self, doc: &str, schema: &Json, instance: &Value) -> bool {
        let mut out = Vec::new();
        self.descend(doc, schema, instance, &mut out);
        out.is_empty()
    }

    /// Follow a `$ref`. Returns the document it points into and the schema there.
    fn resolve<'a>(&'a self, doc: &'a str, reference: &str) -> (&'a str, &'a Json) {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let doc = if file.is_empty() {
            doc
        } else {
            let name = file.trim_end_matches(".schema.json");
            self.docs.get_key_value(name).map(|(k, _)| k.as_str()).unwrap_or_else(|| panic!("a schema file refers to '{file}', which is not built in"))
        };
        let mut at = &self.docs[doc];
        for part in pointer.split('/').skip(1) {
            let part = part.replace("~1", "/").replace("~0", "~");
            at = at.get(&part).unwrap_or_else(|| panic!("a schema file refers to '{reference}', which does not exist"));
        }
        (doc, at)
    }

    /// Check `instance` against `schema`, and add what does not fit to `out`, with paths counted from `instance`.
    fn descend(&self, doc: &str, schema: &Json, instance: &Value, out: &mut Vec<SchemaError>) {
        let schema = match schema {
            Json::Bool(true) => return,
            Json::Bool(false) => {
                out.push(error("false", format!("False schema does not allow {}", instance.show_quoted()), false));
                return;
            }
            Json::Object(o) => o,
            _ => return,
        };
        let type_ok = schema.get("type").is_some_and(|t| type_names(t).iter().any(|name| is_type(instance, name)));
        // sub-checks add their errors here; each is one step deeper in the data or at the same place
        let mut nested: Vec<SchemaError> = Vec::new();
        macro_rules! fail {
            ($keyword:expr, $message:expr) => {
                nested.push(error($keyword, $message, type_ok))
            };
        }
        let object = instance.as_map();
        let shown = Shown(instance);
        for (keyword, rule) in schema {
            match keyword.as_str() {
                "$ref" => {
                    let (doc, target) = self.resolve(doc, rule.as_str().unwrap_or(""));
                    self.descend(doc, target, instance, &mut nested);
                }
                "type" => {
                    let names = type_names(rule);
                    if names.contains(&"integer") && is_whole_with_point(instance) && !names.contains(&"number") {
                        nested.push(point("type", instance, type_ok));
                    } else if !names.iter().any(|name| is_type(instance, name)) {
                        fail!("type", format!("{shown} is not of type {}", names.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", ")));
                    }
                }
                "const" => {
                    if is_whole_with_point(instance) && is_whole_number(rule) {
                        nested.push(point("const", instance, type_ok));
                    } else if !equal(instance, rule) {
                        fail!("const", format!("{} was expected", show_json(rule)));
                    }
                }
                "enum" => {
                    let all = rule.as_array().map_or(&[][..], Vec::as_slice);
                    if is_whole_with_point(instance) && all.iter().any(|each| is_whole_number(each) && equal(instance, each)) {
                        nested.push(point("enum", instance, type_ok));
                    } else if !all.iter().any(|each| equal(instance, each)) {
                        fail!("enum", format!("{shown} is not one of {}", show_json(rule)));
                    }
                }
                "pattern" => {
                    if let (Some(text), Some(pattern)) = (instance.as_str(), rule.as_str()) {
                        if !self.matches(pattern, text) {
                            fail!("pattern", format!("{shown} does not match {}", quote(pattern)));
                        }
                    }
                }
                "minLength" | "maxLength" => {
                    if let (Some(text), Some(limit)) = (instance.as_str(), rule.as_u64()) {
                        let length = text.chars().count() as u64;
                        if keyword == "minLength" && length < limit {
                            fail!("minLength", format!("{shown} {}", if limit == 1 { "should be non-empty" } else { "is too short" }));
                        } else if keyword == "maxLength" && length > limit {
                            fail!("maxLength", format!("{shown} {}", if limit == 0 { "is expected to be empty" } else { "is too long" }));
                        }
                    }
                }
                "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" => {
                    if let Some(order) = json_decimal(rule).and_then(|limit| compare(instance, &limit)) {
                        let limit_shown = show_json(rule);
                        match keyword.as_str() {
                            "minimum" if order.is_lt() => fail!("minimum", format!("{shown} is less than the minimum of {limit_shown}")),
                            "maximum" if order.is_gt() => fail!("maximum", format!("{shown} is greater than the maximum of {limit_shown}")),
                            "exclusiveMinimum" if order.is_le() => fail!("exclusiveMinimum", format!("{shown} is less than or equal to the minimum of {limit_shown}")),
                            "exclusiveMaximum" if order.is_ge() => fail!("exclusiveMaximum", format!("{shown} is greater than or equal to the maximum of {limit_shown}")),
                            _ => {}
                        }
                    }
                }
                "minItems" | "maxItems" => {
                    if let (Some(list), Some(limit)) = (instance.as_list(), rule.as_u64()) {
                        if keyword == "minItems" && (list.len() as u64) < limit {
                            fail!("minItems", format!("{shown} {}", if limit == 1 { "should be non-empty" } else { "is too short" }));
                        } else if keyword == "maxItems" && (list.len() as u64) > limit {
                            fail!("maxItems", format!("{shown} {}", if limit == 0 { "is expected to be empty" } else { "is too long" }));
                        }
                    }
                }
                "uniqueItems" => {
                    if let (Some(list), Some(true)) = (instance.as_list(), rule.as_bool()) {
                        let mut seen = HashSet::new();
                        if !list.iter().all(|each| seen.insert(identity(each))) {
                            fail!("uniqueItems", format!("{shown} has non-unique elements"));
                        }
                    }
                }
                "items" => {
                    if let Some(list) = instance.as_list() {
                        for (index, item) in list.iter().enumerate() {
                            self.below(doc, rule, item, Step::Index(index), &mut nested);
                        }
                    }
                }
                "minProperties" | "maxProperties" => {
                    if let (Some(map), Some(limit)) = (object, rule.as_u64()) {
                        if keyword == "minProperties" && (map.len() as u64) < limit {
                            fail!("minProperties", format!("{shown} {}", if limit == 1 { "should be non-empty" } else { "does not have enough properties" }));
                        } else if keyword == "maxProperties" && (map.len() as u64) > limit {
                            fail!("maxProperties", format!("{shown} {}", if limit == 0 { "is expected to be empty" } else { "has too many properties" }));
                        }
                    }
                }
                "required" => {
                    if let (Some(map), Some(names)) = (object, rule.as_array()) {
                        for name in names.iter().filter_map(Json::as_str) {
                            if !map.contains_key(name) {
                                fail!("required", format!("{} is a required property", quote(name)));
                            }
                        }
                    }
                }
                "dependentRequired" => {
                    if let (Some(map), Some(rules)) = (object, rule.as_object()) {
                        for (property, needs) in rules.iter().filter(|(property, _)| map.contains_key(property.as_str())) {
                            for each in needs.as_array().into_iter().flatten().filter_map(Json::as_str) {
                                if !map.contains_key(each) {
                                    fail!("dependentRequired", format!("{} is a dependency of {}", quote(each), quote(property)));
                                }
                            }
                        }
                    }
                }
                "dependentSchemas" => {
                    if let (Some(map), Some(rules)) = (object, rule.as_object()) {
                        for (_, dependency) in rules.iter().filter(|(property, _)| map.contains_key(property.as_str())) {
                            self.descend(doc, dependency, instance, &mut nested);
                        }
                    }
                }
                "properties" => {
                    if let (Some(map), Some(rules)) = (object, rule.as_object()) {
                        for (property, subschema) in rules {
                            if let Some(value) = map.get(property) {
                                self.below(doc, subschema, value, Step::Key(property.clone()), &mut nested);
                            }
                        }
                    }
                }
                "patternProperties" => {
                    if let (Some(map), Some(rules)) = (object, rule.as_object()) {
                        for (pattern, subschema) in rules {
                            for (key, value) in map {
                                if self.matches(pattern, key) {
                                    self.below(doc, subschema, value, Step::Key(key.clone()), &mut nested);
                                }
                            }
                        }
                    }
                }
                "propertyNames" => {
                    if let Some(map) = object {
                        for key in map.keys() {
                            self.descend(doc, rule, &Value::Text(key.clone()), &mut nested);
                        }
                    }
                }
                "additionalProperties" => {
                    if let Some(map) = object {
                        let known = schema.get("properties").and_then(Json::as_object);
                        let patterns: Vec<&str> = schema.get("patternProperties").and_then(Json::as_object).map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
                        let mut extras: Vec<&String> =
                            map.keys().filter(|k| !known.is_some_and(|p| p.contains_key(k.as_str())) && !patterns.iter().any(|p| self.matches(p, k))).collect();
                        if rule.is_object() {
                            for extra in extras {
                                self.below(doc, rule, &map[extra], Step::Key(extra.clone()), &mut nested);
                            }
                        } else if rule == &Json::Bool(false) && !extras.is_empty() {
                            extras.sort();
                            let joined = extras.iter().map(|e| quote(e)).collect::<Vec<_>>().join(", ");
                            if schema.contains_key("patternProperties") {
                                let mut sorted = patterns.clone();
                                sorted.sort();
                                let verb = if extras.len() == 1 { "does" } else { "do" };
                                fail!(
                                    "additionalProperties",
                                    format!("{joined} {verb} not match any of the regexes: {}", sorted.iter().map(|p| quote(p)).collect::<Vec<_>>().join(", "))
                                );
                            } else {
                                let verb = if extras.len() == 1 { "was" } else { "were" };
                                fail!("additionalProperties", format!("Additional properties are not allowed ({joined} {verb} unexpected)"));
                            }
                        }
                    }
                }
                "unevaluatedProperties" => {
                    if let Some(map) = object {
                        let evaluated: HashSet<String> = self.evaluated_keys(doc, &Json::Object(schema.clone()), instance).into_iter().collect();
                        let mut unevaluated: Vec<&String> = map.iter().filter(|(k, v)| !evaluated.contains(*k) && !self.is_valid(doc, rule, v)).map(|(k, _)| k).collect();
                        if !unevaluated.is_empty() {
                            let verb = if unevaluated.len() == 1 { "was" } else { "were" };
                            if rule == &Json::Bool(false) {
                                unevaluated.sort();
                                let joined = unevaluated.iter().map(|e| quote(e)).collect::<Vec<_>>().join(", ");
                                fail!("unevaluatedProperties", format!("Unevaluated properties are not allowed ({joined} {verb} unexpected)"));
                            } else {
                                let joined = unevaluated.iter().map(|e| quote(e)).collect::<Vec<_>>().join(", ");
                                fail!("unevaluatedProperties", format!("Unevaluated properties are not valid under the given schema ({joined} {verb} unevaluated and invalid)"));
                            }
                        }
                    }
                }
                "allOf" => {
                    for subschema in rule.as_array().into_iter().flatten() {
                        self.descend(doc, subschema, instance, &mut nested);
                    }
                }
                "anyOf" => {
                    let mut all = Vec::new();
                    let mut one_fits = false;
                    for subschema in rule.as_array().into_iter().flatten() {
                        let before = all.len();
                        self.descend(doc, subschema, instance, &mut all);
                        if all.len() == before {
                            one_fits = true;
                            break;
                        }
                    }
                    if !one_fits {
                        let mut e = error("anyOf", format!("{shown} is not valid under any of the given schemas"), type_ok);
                        e.context = all;
                        nested.push(e);
                    }
                }
                "oneOf" => {
                    let subschemas: Vec<&Json> = rule.as_array().into_iter().flatten().collect();
                    let mut all = Vec::new();
                    let mut first_valid = None;
                    for (index, subschema) in subschemas.iter().enumerate() {
                        let before = all.len();
                        self.descend(doc, subschema, instance, &mut all);
                        if all.len() == before {
                            first_valid = Some(index);
                            break;
                        }
                    }
                    match first_valid {
                        None => {
                            let mut e = error("oneOf", format!("{shown} is not valid under any of the given schemas"), type_ok);
                            e.context = all;
                            nested.push(e);
                        }
                        Some(first) => {
                            let mut more: Vec<&Json> = subschemas[first + 1..].iter().copied().filter(|s| self.is_valid(doc, s, instance)).collect();
                            if !more.is_empty() {
                                more.push(subschemas[first]);
                                let each = more.iter().map(|s| show_json(s)).collect::<Vec<_>>().join(", ");
                                nested.push(error("oneOf", format!("{shown} is valid under each of {each}"), type_ok));
                            }
                        }
                    }
                }
                "not" => {
                    if self.is_valid(doc, rule, instance) {
                        nested.push(error("not", format!("{shown} should not be valid under {}", show_json(rule)), type_ok));
                    }
                }
                "if" => {
                    if self.is_valid(doc, rule, instance) {
                        if let Some(then) = schema.get("then") {
                            self.descend(doc, then, instance, &mut nested);
                        }
                    } else if let Some(otherwise) = schema.get("else") {
                        self.descend(doc, otherwise, instance, &mut nested);
                    }
                }
                _ => {}
            }
            // keep the order in which the keywords stand in the schema
            out.append(&mut nested);
        }
    }

    /// Check a value one step deeper, and put that step in front of the paths of its errors.
    fn below(&self, doc: &str, schema: &Json, instance: &Value, step: Step, out: &mut Vec<SchemaError>) {
        let from = out.len();
        self.descend(doc, schema, instance, out);
        for e in &mut out[from..] {
            e.path.insert(0, step.clone());
        }
    }

    /// The keys of a map that some part of the schema has looked at.
    fn evaluated_keys(&self, doc: &str, schema: &Json, instance: &Value) -> Vec<String> {
        let (Some(schema), Some(map)) = (schema.as_object(), instance.as_map()) else {
            return Vec::new();
        };
        let mut keys = Vec::new();
        if let Some(reference) = schema.get("$ref").and_then(Json::as_str) {
            let (doc, target) = self.resolve(doc, reference);
            keys.extend(self.evaluated_keys(doc, target, instance));
        }
        if let Some(properties) = schema.get("properties").and_then(Json::as_object) {
            keys.extend(properties.keys().filter(|k| map.contains_key(k.as_str())).cloned());
        }
        for keyword in ["additionalProperties", "unevaluatedProperties"] {
            if let Some(subschema) = schema.get(keyword) {
                keys.extend(map.iter().filter(|(_, v)| self.is_valid(doc, subschema, v)).map(|(k, _)| k.clone()));
            }
        }
        if let Some(patterns) = schema.get("patternProperties").and_then(Json::as_object) {
            keys.extend(map.keys().filter(|k| patterns.keys().any(|p| self.matches(p, k))).cloned());
        }
        if let Some(rules) = schema.get("dependentSchemas").and_then(Json::as_object) {
            for (_, subschema) in rules.iter().filter(|(property, _)| map.contains_key(property.as_str())) {
                keys.extend(self.evaluated_keys(doc, subschema, instance));
            }
        }
        for keyword in ["allOf", "oneOf", "anyOf"] {
            for subschema in schema.get(keyword).and_then(Json::as_array).into_iter().flatten() {
                if self.is_valid(doc, subschema, instance) {
                    keys.extend(self.evaluated_keys(doc, subschema, instance));
                }
            }
        }
        if let Some(condition) = schema.get("if") {
            if self.is_valid(doc, condition, instance) {
                keys.extend(self.evaluated_keys(doc, condition, instance));
                if let Some(then) = schema.get("then") {
                    keys.extend(self.evaluated_keys(doc, then, instance));
                }
            } else if let Some(otherwise) = schema.get("else") {
                keys.extend(self.evaluated_keys(doc, otherwise, instance));
            }
        }
        keys
    }
}

fn error(keyword: &'static str, message: String, matches_type: bool) -> SchemaError {
    SchemaError { keyword, path: Vec::new(), message, context: Vec::new(), matches_type, is_point: false }
}

fn type_names(rule: &Json) -> Vec<&str> {
    match rule {
        Json::String(s) => vec![s.as_str()],
        Json::Array(a) => a.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    }
}

fn is_type(instance: &Value, name: &str) -> bool {
    match name {
        "object" => instance.is_map(),
        "array" => matches!(instance, Value::List(_)),
        "string" => matches!(instance, Value::Text(_)),
        "boolean" => matches!(instance, Value::Bool(_)),
        "number" => instance.is_number(),
        // A number written with a point is never a whole number, also `2.0`: the rules read whole numbers only.
        "integer" => matches!(instance, Value::Int(_)),
        _ => false,
    }
}

/// Is this a number such as `2.0`: the size of a whole number, but written with a point?
fn is_whole_with_point(instance: &Value) -> bool {
    matches!(instance, Value::Dec(d) if d.fract().is_zero())
}

/// Is this a number of a schema that is written without a point?
fn is_whole_number(number: &Json) -> bool {
    matches!(number, Json::Number(n) if !n.to_string().contains(['.', 'e', 'E']))
}

/// The error for `2.0` in the place of a whole number.
fn point(keyword: &'static str, instance: &Value, matches_type: bool) -> SchemaError {
    let whole = instance.as_decimal().map(|d| show_number(&d)).unwrap_or_default();
    let message = format!("{} must be a whole number, and a whole number is written without a point: {whole}", instance.show());
    SchemaError { is_point: true, ..error(keyword, message, matches_type) }
}

/// A number of a file against a limit of a schema. Nothing if the value is no number.
fn compare(instance: &Value, limit: &Decimal) -> Option<Ordering> {
    match (instance.as_decimal(), instance) {
        (Some(number), _) => Some(number.cmp(limit)),
        // Too large for a decimal, so it is beyond every limit.
        (None, Value::Int(n)) => Some(n.cmp(&0)),
        _ => None,
    }
}

/// A text that is the same for two values exactly when they are equal, so that a set can find the second one.
fn identity(value: &Value) -> String {
    match value {
        Value::Int(_) | Value::Dec(_) => value.as_decimal().map_or_else(|| value.show(), |d| show_number(&d)),
        Value::Bool(_) | Value::Text(_) => value.show_quoted(),
        Value::List(l) => format!("[{}]", l.iter().map(identity).collect::<Vec<_>>().join(",")),
        Value::Map(m) => {
            let mut entries: Vec<String> = m.iter().map(|(k, v)| format!("{}:{}", quote(k), identity(v))).collect();
            entries.sort_unstable();
            format!("{{{}}}", entries.join(","))
        }
    }
}

/// A value for a message. It is only written out when a message needs it, because that takes long for a large one.
struct Shown<'a>(&'a Value);

impl std::fmt::Display for Shown<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.show_quoted())
    }
}

fn json_decimal(number: &Json) -> Option<Decimal> {
    match number {
        Json::Number(n) => Decimal::from_str(&n.to_string()).or_else(|_| Decimal::from_scientific(&n.to_string())).ok(),
        _ => None,
    }
}

/// Is the value of a file equal to a value written in a schema?
fn equal(instance: &Value, other: &Json) -> bool {
    match (instance, other) {
        (Value::Bool(a), Json::Bool(b)) => a == b,
        (Value::Text(a), Json::String(b)) => a == b,
        (Value::Int(_) | Value::Dec(_), Json::Number(_)) => instance.as_decimal().is_some() && instance.as_decimal() == json_decimal(other),
        (Value::List(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b)),
        (Value::Map(a), Json::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|other| equal(v, other))),
        _ => false,
    }
}

/// A value of a schema for a message, written like the values of files.
fn show_json(value: &Json) -> String {
    match value {
        Json::Null => "None".to_string(),
        Json::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Json::Number(n) => {
            let text = n.to_string();
            match json_decimal(value) {
                Some(d) if text.contains(['.', 'e', 'E']) => mm_types::value::show_decimal(&d),
                Some(d) => show_number(&d),
                None => text,
            }
        }
        Json::String(s) => quote(s),
        Json::Array(a) => format!("[{}]", a.iter().map(show_json).collect::<Vec<_>>().join(", ")),
        Json::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", quote(k), show_json(v))).collect::<Vec<_>>().join(", ")),
    }
}

fn compare_paths(a: &[Step], b: &[Step]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let order = match (x, y) {
            (Step::Key(x), Step::Key(y)) => x.cmp(y),
            (Step::Index(x), Step::Index(y)) => x.cmp(y),
            (Step::Index(_), Step::Key(_)) => Ordering::Less,
            (Step::Key(_), Step::Index(_)) => Ordering::Greater,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

/// Which of two reasons tells more: deeper in the data first, then earlier, then "none of these fit"
/// before other keywords, then the one whose value at least has the right type.
fn relevance(a: &SchemaError, b: &SchemaError) -> Ordering {
    let weak = |e: &SchemaError| !matches!(e.keyword, "anyOf" | "oneOf");
    b.path.len().cmp(&a.path.len()).then_with(|| compare_paths(&a.path, &b.path)).then_with(|| weak(a).cmp(&weak(b))).then_with(|| (!a.matches_type).cmp(&!b.matches_type))
}

/// For "none of these fit", walk down to the reason that tells most. Returns its full path and the error.
fn best_match(top: &SchemaError) -> (Vec<Step>, &SchemaError) {
    let mut best = top;
    let mut path = top.path.clone();
    while !best.context.is_empty() {
        let mut sorted: Vec<&SchemaError> = best.context.iter().collect();
        sorted.sort_by(|a, b| relevance(a, b));
        // "Write 2 in place of 2.0" helps more than "none of these fit".
        if let Some(point) = sorted.iter().find(|e| e.is_point) {
            best = point;
            path.extend(best.path.iter().cloned());
            break;
        }
        // no single reason stands out: stay with "none of these fit"
        if sorted.len() >= 2 && relevance(sorted[0], sorted[1]) == Ordering::Equal {
            break;
        }
        best = sorted[0];
        path.extend(best.path.iter().cloned());
    }
    (path, best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strict::load;

    fn findings(name: &str, text: &str) -> Vec<String> {
        let (data, _) = load(text).unwrap();
        Schemas::built_in()
            .findings(name, &data)
            .into_iter()
            .map(|(path, message)| format!("{}: {message}", path.iter().map(Step::to_string).collect::<Vec<_>>().join(".")))
            .collect()
    }

    #[test]
    fn the_schema_files_are_built_in() {
        let s = Schemas::built_in();
        assert_eq!(s.docs.len(), 4);
        let (doc, target) = s.resolve("project", "common.schema.json#/$defs/name");
        assert_eq!(doc, "common");
        assert!(target.is_object());
    }

    #[test]
    fn a_missing_key_is_named() {
        let found = findings("project", "format: 1\nkind: project\n");
        assert!(found.iter().any(|f| f == ": 'name' is a required property"), "{found:?}");
    }

    fn definition(ports: &str) -> Vec<String> {
        findings("definition", &format!("format: 1\nkind: component\nid: a\nname: A\nsummary: B\nplaceholder_values: true\n{ports}\n"))
    }

    #[test]
    fn a_whole_number_has_no_point() {
        let message = |n: &str, whole: &str| format!("{n} must be a whole number, and a whole number is written without a point: {whole}");
        assert_eq!(definition("ports: { a: { type: can, count: 2 } }"), [""; 0]);
        assert_eq!(definition("ports: { a: { type: can, count: 2.0 } }"), [format!("ports.a.count: {}", message("2.0", "2"))]);
        assert_eq!(definition("ports: { a: { type: can, count: 2.5 } }"), ["ports.a.count: 2.5 is not of type 'integer'"]);
        // One of several forms, and a list of allowed numbers.
        assert_eq!(definition("ports: { a: { type: uart, baud: 9600.00 } }"), [format!("ports.a.baud: {}", message("9600.0", "9600"))]);
        assert_eq!(definition("ports: { a: { type: uart, address: 5.0 } }"), [format!("ports.a.address: {}", message("5.0", "5"))]);
        assert_eq!(
            definition(
                "ports: { a: { type: i2c, role: target, level: 3.3V } }\nregisters: { over: [a], style: chip, bytes_per_address: 2.0, map: { r: { address: 1, access: read } } }"
            ),
            [format!("registers.bytes_per_address: {}", message("2.0", "2"))]
        );
        // These may have a point.
        assert_eq!(definition("ports: { a: { type: uart, stop_bits: 1.0 } }\nsettings: { s: { type: number, default: 2.0 } }"), [""; 0]);
    }

    #[test]
    fn a_very_large_number_does_not_pass_a_limit() {
        let project = |count: &str| {
            let text = "format: 1\nkind: project\nname: x\nlibraries: { lib: ./lib }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\n";
            findings("project", &format!("{text}components: {{ a: {{ type: lib/a, count: {count} }} }}\n"))
        };
        let large = "1".repeat(35);
        assert_eq!(project("1000"), [""; 0]);
        assert_eq!(project(&large), [format!("components.a.count: {large} is greater than the maximum of 1000")]);
        assert_eq!(project(&format!("-{large}")), [format!("components.a.count: -{large} is less than the minimum of 1")]);
    }

    #[test]
    fn a_value_that_is_there_twice() {
        let world = |reads: &str| definition(&format!("ports: {{ a: {{ type: can }} }}\nreads: {reads}"));
        assert_eq!(world("[a, b]"), [""; 0]);
        assert_eq!(world("[a, b, a]"), ["reads: ['a', 'b', 'a'] has non-unique elements"]);
        let same = |a: &str, b: &str| identity(&load(a).unwrap().0) == identity(&load(b).unwrap().0);
        assert!(same("{ a: 1, b: [2.0] }", "{ b: [2], a: 1.0 }"));
        assert!(!same("1", "\"1\"") && !same("true", "1") && !same("[a, b]", "[\"a,b\"]"));
    }

    #[test]
    fn an_unknown_key_is_named() {
        let found = findings("project", "format: 1\nkind: project\nname: x\nlibraries: { lib: ./lib }\nworld: { start: \"2026-06-01T10:00:00Z\", seed: 1 }\ncomponentz: {}\n");
        assert!(found.iter().any(|f| f == ": 'componentz' does not match any of the regexes: '^x-'"), "{found:?}");
    }
}
