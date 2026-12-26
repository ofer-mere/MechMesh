//! Reading that refuses what serde would let through.

use serde::de::{Deserialize, Deserializer, Error, MapAccess, Visitor};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;
use std::marker::PhantomData;

/// A map in which every name stands once. Serde alone would keep the last one without a word.
pub fn map<'de, V: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, V>, D::Error> {
    struct Once<V>(PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for Once<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a map from names to values")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut read: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some(name) = read.next_key::<String>()? {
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

/// A field that may be missing, but not `null`: there is one way to say "not given". Use it with `default`.
pub fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
