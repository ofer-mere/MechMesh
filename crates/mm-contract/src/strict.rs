//! Reading that refuses what serde would let through.

use mm_types::{LONGEST_RUN, Time};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, Visitor};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::marker::PhantomData;

/// A map in which every name stands once. Serde alone would keep the last one without a word.
pub fn map<'de, K: Deserialize<'de> + Ord + fmt::Debug, V: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<K, V>, D::Error> {
    struct Once<K, V>(PhantomData<(K, V)>);
    impl<'de, K: Deserialize<'de> + Ord + fmt::Debug, V: Deserialize<'de>> Visitor<'de> for Once<K, V> {
        type Value = BTreeMap<K, V>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a map from names to values")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut read: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some(name) = read.next_key::<K>()? {
                match out.entry(name) {
                    Entry::Occupied(e) => return Err(A::Error::custom(format!("{:?} is given twice", e.key()))),
                    Entry::Vacant(e) => e.insert(read.next_value()?),
                };
            }
            Ok(out)
        }
    }
    d.deserialize_map(Once(PhantomData))
}

/// A list of names, sorted, each once. Serde alone would sort them and drop the second one without a word.
pub fn names<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeSet<String>, D::Error> {
    let list = Vec::<String>::deserialize(d)?;
    if list.is_sorted_by(|a, b| a < b) { Ok(list.into_iter().collect()) } else { Err(D::Error::custom("these names must be sorted, and each may stand there once")) }
}

/// The words of an event, as [`Asked::written`](crate::Asked::written) has them.
pub fn words<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let words: BTreeMap<String, String> = map(d)?;
    match (words.is_empty(), words.contains_key("at")) {
        (true, _) => Err(D::Error::custom("the words of an event are empty")),
        (_, true) => Err(D::Error::custom("the words of an event are given without `at`")),
        _ => Ok(words),
    }
}

/// The end of a run: at most [`LONGEST_RUN`].
pub fn end<'de, D: Deserializer<'de>>(d: D) -> Result<Time, D::Error> {
    let end = Time::deserialize(d)?;
    if end <= LONGEST_RUN { Ok(end) } else { Err(D::Error::custom("a run can last at most 104 days")) }
}

/// A length of time that may not be 0.
pub fn above_zero<'de, D: Deserializer<'de>>(d: D) -> Result<Time, D::Error> {
    let time = Time::deserialize(d)?;
    if time > Time::ZERO { Ok(time) } else { Err(D::Error::custom("this time must be at least 1 ns")) }
}

/// A field that may be missing, but not `null`: there is one way to say "not given". Use it with `default`.
pub fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// The length of the network part of an address: 0 to 32.
pub fn prefix<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    match u8::deserialize(d)? {
        n @ 0..=32 => Ok(Some(n)),
        n => Err(D::Error::custom(format!("a prefix is from 0 to 32, not {n}"))),
    }
}

/// The number of a step of `over`: 1 to 100.
pub fn step<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    match u8::deserialize(d)? {
        n @ 1..=100 => Ok(n),
        n => Err(D::Error::custom(format!("a step is from 1 to 100, not {n}"))),
    }
}

/// For a field that is left out when it is false.
pub fn is_false(b: &bool) -> bool {
    !*b
}

/// For a field that is left out when it is true. Use it with `default = "strict::yes"`.
pub fn is_true(b: &bool) -> bool {
    *b
}

pub fn yes() -> bool {
    true
}

pub fn is_zero(n: &u32) -> bool {
    *n == 0
}
