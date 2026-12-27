//! The changes done on the data in memory. The result is what the changed text must hold.
//!
//! Every path of one call means the data as it was before the call. So this file also knows where a thing
//! that was once at a path stands now, after items were removed and keys were renamed.

use crate::edit::{Change, Code};
use crate::strict::Step;
use mm_types::{Map, Value};
use std::collections::HashMap;

/// Why a change cannot be done on the data.
pub(crate) type Fault = (Code, String);

fn missing<T>(why: impl Into<String>) -> Result<T, Fault> {
    Err((Code::NoSuchPlace, why.into()))
}

fn cannot<T>(why: impl Into<String>) -> Result<T, Fault> {
    Err((Code::CannotEditHere, why.into()))
}

pub(crate) fn show(path: &[Step]) -> String {
    path.iter().map(Step::to_string).collect::<Vec<_>>().join(".")
}

/// Exactly equal: the same types, and the keys in the same order. `==` of `Value` allows more.
pub(crate) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Map(a), Value::Map(b)) => a.len() == b.len() && a.iter().zip(b).all(|((ka, va), (kb, vb))| ka == kb && same(va, vb)),
        (Value::List(a), Value::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b) && a == b,
    }
}

/// The top-level key behind which a new one stands: the nearest earlier one of `order` that is there.
/// Nothing if the new key comes first. A key that `order` does not know goes to the end.
pub(crate) fn behind(map: &Map, order: &[&str], new: &str) -> Option<usize> {
    match order.iter().position(|key| *key == new) {
        Some(mine) => order[..mine].iter().rev().find_map(|key| map.get_index_of(*key)),
        None => map.len().checked_sub(1),
    }
}

/// What became of the entries of one map or list since the call began. The words are those from before the call.
enum Moved {
    Items(Vec<Option<usize>>),
    Keys(HashMap<String, Option<String>>),
    /// The whole value was replaced.
    New,
}

pub(crate) struct Data<'a> {
    before: &'a Value,
    pub now: Value,
    /// By the path from before the call.
    moved: HashMap<Vec<Step>, Moved>,
    /// Without brackets around the whole file, a new top-level key has its place in the order of the schema.
    ordered: bool,
}

impl<'a> Data<'a> {
    pub fn new(before: &'a Value, ordered: bool) -> Data<'a> {
        Data { before, now: before.clone(), moved: HashMap::new(), ordered }
    }

    /// Where a path stands now, and the value that it had before the call.
    /// A key that was not there before the call, or that was removed since, is taken as it stands.
    fn find(&self, path: &[Step]) -> Result<(Vec<Step>, Option<&'a Value>), Fault> {
        let mut here = Some(self.before);
        let mut now = Vec::with_capacity(path.len());
        for (n, step) in path.iter().enumerate() {
            let moved = here.and_then(|_| self.moved.get(&path[..n]));
            if matches!(moved, Some(Moved::New)) {
                here = None;
            }
            let (step, next) = match (here, step) {
                (Some(Value::List(items)), Step::Index(n)) => {
                    let at = match moved {
                        Some(Moved::Items(places)) => places.get(*n).copied().flatten(),
                        _ => (*n < items.len()).then_some(*n),
                    };
                    let Some(at) = at else { return missing(format!("{} is not there", show(path))) };
                    (Step::Index(at), items.get(*n))
                }
                (Some(Value::Map(map)), Step::Key(key)) if map.contains_key(key) => match moved {
                    Some(Moved::Keys(names)) => match names.get(key) {
                        Some(Some(name)) => (Step::Key(name.clone()), map.get(key)),
                        Some(None) => (step.clone(), None),
                        None => (step.clone(), map.get(key)),
                    },
                    _ => (step.clone(), map.get(key)),
                },
                _ => (step.clone(), None),
            };
            now.push(step);
            here = next;
        }
        Ok((now, here))
    }

    fn at(&mut self, path: &[Step]) -> Option<&mut Value> {
        path.iter().try_fold(&mut self.now, |value, step| match (value, step) {
            (Value::Map(map), Step::Key(key)) => map.get_mut(key),
            (Value::List(items), Step::Index(n)) => items.get_mut(*n),
            _ => None,
        })
    }

    /// Do one change. Gives the same change back with the path as it stands just before it.
    pub fn apply(&mut self, change: &Change, order: &[&str]) -> Result<Change, Fault> {
        match change {
            Change::Put { at, value } => {
                let (now, old) = self.find(at)?;
                if now.is_empty() {
                    return cannot("the whole file cannot be replaced");
                }
                self.put(&now, value, order).ok_or_else(|| (Code::NoSuchPlace, format!("{} cannot be made: something on the way is not there or is no map", show(at))))?;
                if old.is_some() {
                    self.moved.insert(at.clone(), Moved::New);
                }
                Ok(Change::Put { at: now, value: value.clone() })
            }
            Change::Append { at, value } => {
                let (now, _) = self.find(at)?;
                let Some(Value::List(items)) = self.at(&now) else { return missing(format!("{} is no list", show(at))) };
                items.push(value.clone());
                Ok(Change::Append { at: now, value: value.clone() })
            }
            Change::Remove { at } => {
                let (now, old) = self.find(at)?;
                let (Some((last, above)), Some((last_now, above_now))) = (at.split_last(), now.split_last()) else { return cannot("the whole file cannot be removed") };
                let gone = match (self.at(above_now), last_now) {
                    (Some(Value::Map(map)), Step::Key(key)) => map.shift_remove(key).is_some(),
                    (Some(Value::List(items)), Step::Index(n)) if *n < items.len() => {
                        items.remove(*n);
                        true
                    }
                    _ => false,
                };
                if !gone {
                    return missing(format!("{} is not there", show(at)));
                }
                if old.is_some() {
                    self.moves(above, last, None);
                }
                Ok(Change::Remove { at: now })
            }
            Change::RenameKey { at, name } => {
                let (now, old) = self.find(at)?;
                let (Some((last, above)), Some((Step::Key(key), above_now))) = (at.split_last(), now.split_last()) else { return missing(format!("{} is no key", show(at))) };
                let Some(Value::Map(map)) = self.at(above_now) else { return missing(format!("{} is not there", show(at))) };
                let Some(index) = map.get_index_of(key) else { return missing(format!("{} is not there", show(at))) };
                if map.contains_key(name) {
                    return cannot(format!("there is already a key {name} beside {}", show(at)));
                }
                if let Some(value) = map.shift_remove(key) {
                    map.shift_insert(index, name.clone(), value);
                }
                if old.is_some() {
                    self.moves(above, last, Some(name));
                }
                Ok(Change::RenameKey { at: now, name: name.clone() })
            }
        }
    }

    /// Replace a value or make a key, with all maps above it that are missing.
    fn put(&mut self, path: &[Step], value: &Value, order: &[&str]) -> Option<()> {
        let ordered = self.ordered;
        let mut here = &mut self.now;
        for (n, step) in path.iter().enumerate() {
            here = match (here, step) {
                (Value::Map(map), Step::Key(key)) => {
                    if !map.contains_key(key) {
                        let index = if n == 0 && ordered { behind(map, order, key).map_or(0, |n| n + 1) } else { map.len() };
                        map.shift_insert(index, key.clone(), nested(&path[n + 1..], value)?);
                        return Some(());
                    }
                    map.get_mut(key)?
                }
                (Value::List(items), Step::Index(n)) => items.get_mut(*n)?,
                _ => return None,
            };
        }
        *here = value.clone();
        Some(())
    }

    /// Remember what became of an entry that was there before the call.
    fn moves(&mut self, above: &[Step], last: &Step, name: Option<&str>) {
        let length = match above.iter().try_fold(self.before, |value, step| match step {
            Step::Key(key) => value.get(key),
            Step::Index(n) => value.as_list()?.get(*n),
        }) {
            Some(Value::List(items)) => items.len(),
            _ => 0,
        };
        let moved = self.moved.entry(above.to_vec());
        match last {
            Step::Key(key) => {
                if let Moved::Keys(names) = moved.or_insert_with(|| Moved::Keys(HashMap::new())) {
                    names.insert(key.clone(), name.map(str::to_string));
                }
            }
            Step::Index(n) => {
                if let Moved::Items(places) = moved.or_insert_with(|| Moved::Items((0..length).map(Some).collect())) {
                    let gone = places.get_mut(*n).and_then(Option::take);
                    for place in places.iter_mut().flatten() {
                        *place -= usize::from(gone.is_some_and(|gone| *place > gone));
                    }
                }
            }
        }
    }
}

/// `value` inside one map for each key of `path`. Nothing if a step is a place in a list: a list is never made here.
pub(crate) fn nested(path: &[Step], value: &Value) -> Option<Value> {
    path.iter().rev().try_fold(value.clone(), |value, step| match step {
        Step::Key(key) => Some(Value::Map(Map::from_iter([(key.clone(), value)]))),
        Step::Index(_) => None,
    })
}

/// Must `a` be done before `b`, although it may have been given later? In one list the higher index comes
/// first, and what is added at its end comes last.
fn comes_first(a: &Change, b: &Change) -> bool {
    let (path_a, path_b) = (a.path(), b.path());
    let shared = path_a.iter().zip(path_b).take_while(|(a, b)| a == b).count();
    match (path_a.get(shared), path_b.get(shared)) {
        (Some(Step::Index(a)), Some(Step::Index(b))) => a > b,
        (Some(Step::Index(_)), None) => matches!(b, Change::Append { .. }),
        _ => false,
    }
}

/// The order in which the changes of one call are done: as given, except inside one list.
pub(crate) fn order_of_work(changes: &[Change]) -> Vec<usize> {
    let mut waits: Vec<usize> = changes.iter().map(|b| changes.iter().filter(|a| comes_first(a, b)).count()).collect();
    let mut left: Vec<usize> = (0..changes.len()).collect();
    let mut out = Vec::with_capacity(changes.len());
    while !left.is_empty() {
        let next = left.remove(left.iter().position(|n| waits[*n] == 0).unwrap_or(0));
        for n in &left {
            waits[*n] -= usize::from(comes_first(&changes[next], &changes[*n]));
        }
        out.push(next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strict::load;

    fn path(text: &str) -> Vec<Step> {
        text.split('.').map(|s| s.parse::<usize>().map_or_else(|_| s.into(), Step::Index)).collect()
    }
    fn remove(at: &str) -> Change {
        Change::Remove { at: path(at) }
    }
    fn put(at: &str, value: i128) -> Change {
        Change::Put { at: path(at), value: value.into() }
    }
    fn append(at: &str, value: i128) -> Change {
        Change::Append { at: path(at), value: value.into() }
    }
    fn rename(at: &str, name: &str) -> Change {
        Change::RenameKey { at: path(at), name: name.into() }
    }

    #[test]
    fn inside_one_list_the_highest_index_comes_first() {
        let changes = [append("l", 9), put("k", 1), remove("l.1"), put("l.3.x", 2), remove("m"), put("l.1.y.0", 3), put("l.1.y.2", 4)];
        assert_eq!(order_of_work(&changes), [1, 3, 2, 4, 6, 5, 0]);
        assert_eq!(order_of_work(&[put("a", 1), rename("a", "b"), put("b", 2)]), [0, 1, 2]);
    }

    /// The data after the changes, done in exactly this order.
    fn after(text: &str, changes: &[Change]) -> Result<String, Code> {
        let (before, _) = load(text).unwrap();
        let mut data = Data::new(&before, true);
        for change in changes {
            data.apply(change, &["l", "m"]).map_err(|(code, _)| code)?;
        }
        Ok(crate::write::value(&data.now, crate::strict::Style::Plain, true))
    }

    #[test]
    fn a_path_means_the_data_before_the_call() {
        let list = "l: [0, 1, 2, 3]\n";
        assert_eq!(after(list, &[remove("l.1"), remove("l.2")]).unwrap(), "{ l: [0, 3] }");
        assert_eq!(after(list, &[remove("l.1"), append("l", 4), put("l.3", 9)]).unwrap(), "{ l: [0, 2, 9, 4] }");
        assert_eq!(after(list, &[remove("l.1"), put("l.1", 9)]), Err(Code::NoSuchPlace));
        assert_eq!(after(list, &[remove("l.1"), remove("l.1")]), Err(Code::NoSuchPlace));
        assert_eq!(after(list, &[append("l", 4), put("l.4", 9)]), Err(Code::NoSuchPlace));
        let map = "a: { x: 1 }\nb: { z: 2 }\n";
        // The old and the new name both lead to the renamed entry.
        assert_eq!(after(map, &[rename("a", "c"), put("a.x", 5), put("c.z", 6)]).unwrap(), "{ c: { x: 5, z: 6 }, b: { z: 2 } }");
        assert_eq!(after(map, &[rename("a", "t"), rename("b", "a"), rename("t", "b")]).unwrap(), "{ b: { x: 1 }, a: { z: 2 } }");
        assert_eq!(after(map, &[remove("a"), put("a.w", 6)]).unwrap(), "{ b: { z: 2 }, a: { w: 6 } }");
        assert_eq!(after(map, &[rename("a", "b")]), Err(Code::CannotEditHere));
    }

    #[test]
    fn a_new_top_level_key_has_its_place() {
        assert_eq!(after("k: 1\nm: 2\n", &[put("l", 3)]).unwrap(), "{ l: 3, k: 1, m: 2 }");
        assert_eq!(after("l: 1\nk: 2\n", &[put("m", 3), put("x", 4)]).unwrap(), "{ l: 1, m: 3, k: 2, x: 4 }");
    }
}
