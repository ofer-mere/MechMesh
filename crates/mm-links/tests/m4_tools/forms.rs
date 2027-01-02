//! What a part, a link and the engine say to each other about radios and services. **These forms are to come into `mm-contract`** with the number 2 of the
//! contract. Until they are there the rule tests carry them here, with the same names and fields, so that the tests could be written before any code.
//!
//! When `mm-contract` has them, this file becomes `pub use mm_contract::*` and the small functions at its end, which are the only places in the
//! tests that build one of these forms from its fields. [`real`] then is `mm_links::make`. No check changes.

use mm_contract::{ChangeError, Data, LinkChange, LinkFacts, PortName, Value};
use mm_types::{Count, Seed, Time};
use std::collections::BTreeMap;
use std::sync::Arc;

// ---- What is sent and what arrives --------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    Bytes(Data),
    Air(Transmission),
    Packet(PacketOffer),
}
/// One packet that a radio sends. The radio works the air time out, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transmission {
    pub data: Data,
    pub air_time_ns: Count,
}
/// One whole IP packet. `to` is the name of an end inside the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketOffer {
    pub data: Data,
    pub to: Option<String>,
}

/// `starts` and `ends` stand in every item: at the sender in a [`Sent`], at the receiver in a [`Delivery`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Bytes { data: Vec<u8>, starts: Time, ends: Time },
    Air { data: Data, starts: Time, ends: Time },
    Packet { data: Data, from: String, starts: Time, ends: Time },
}

// ---- What a port is -----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PortSpec {
    pub line: Option<Line>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Air(AirLine),
    Service(ServiceLine),
}
/// `must_match`: what has to be equal at two radios that understand each other, by its written name. The link knows no key of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirLine {
    pub frequency_hz: Count,
    pub bandwidth_hz: Option<Count>,
    pub must_match: BTreeMap<String, Value>,
}
/// The name of this end inside the service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceLine {
    pub name: String,
}

/// `sides`: the named sides of a service, empty for every other link. `from`: values for one direction, by the name of a side or a port.
#[derive(Clone, Debug)]
pub struct LinkSpec {
    pub behaviour: String,
    pub conditions: BTreeMap<String, Value>,
    pub ends: Vec<PortName>,
    /// From the definition of the link type. Only a service can have false
    pub keeps_order: bool,
    pub from: BTreeMap<String, BTreeMap<String, Value>>,
    pub name: String,
    pub sends_again: bool,
    pub settings: BTreeMap<String, Value>,
    pub sides: BTreeMap<String, Vec<PortName>>,
    pub smallest_delay_ns: Count,
}

/// Where the antenna of a port is, in whole nanometres.
pub trait Places: Send + Sync {
    fn place(&self, port: &PortName, t: Time) -> Result<[i64; 3], String>;
}

// ---- Questions ------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirQuestion {
    Energy,
    Frame,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerIs {
    Yes(bool),
    YouAreSending,
}

#[derive(Clone, Debug)]
pub struct Reach {
    pub ends: Vec<End>,
    pub pairs: Vec<Pair>,
}
#[derive(Clone, Debug)]
pub struct End {
    pub port: PortName,
    pub on: bool,
    pub group: u64,
    pub range_mm: u64,
}
#[derive(Clone, Debug)]
pub struct Pair {
    pub from: PortName,
    pub to: PortName,
    pub distance_mm: u64,
    pub hears: bool,
    /// None when it hears
    pub why: Option<Why>,
}

// ---- What a link says -----------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    QueueFull,
    Cut,
    NoPower,
    Loss,
    NotListening,
    OwnSending,
    Collision,
    SenderStopped,
    NoSuchEnd,
    SetDifferently,
    TooFar,
}
#[derive(Clone, Debug)]
pub struct Sent {
    pub n: u64,
    pub from: PortName,
    pub item: Item,
    /// Who it will reach, and when that is planned.
    pub legs: Vec<(PortName, Time)>,
    /// Ports that are set alike and out of range.
    pub too_far: Vec<PortName>,
}
#[derive(Clone, Debug)]
pub struct Delivery {
    pub n: u64,
    pub from: PortName,
    pub to: PortName,
    pub sent_at: Time,
    /// None: it did not arrive, and `why` says all reasons in the order of the judgement.
    pub item: Option<Item>,
    pub why: Vec<Why>,
}
#[derive(Clone, Debug)]
pub struct Dropped {
    pub n: u64,
    pub from: PortName,
    pub why: Why,
}
/// `sent = delivered + lost + passed_by + in_flight`. `passed_by`: reached a port that is set so that it cannot take it; not a fault.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub delivered: u64,
    pub in_flight: u64,
    pub lost: u64,
    pub passed_by: u64,
    pub sent: u64,
}
#[derive(Clone, Debug)]
pub enum LinkError {
    AtFault { port: PortName, why: String },
    NoPlace { port: PortName, why: String },
}

/// The calls are those of `mm_contract::Link`, and its documentation says when each of them comes.
pub trait Link {
    fn facts(&self) -> LinkFacts;
    fn offer(&mut self, at: Time, from: &PortName, item: &Offer) -> Result<(), LinkError>;
    fn decide(&mut self, t: Time, out: &mut Vec<Sent>);
    fn next(&self) -> Option<Time>;
    fn deliver(&mut self, t: Time, out: &mut Vec<Delivery>);
    fn counters(&self) -> Counters;
    fn change(&mut self, t: Time, change: &LinkChange) -> Result<(), ChangeError>;
    fn can_change(&self, change: &LinkChange) -> Result<(), ChangeError>;
    /// What the link says by itself at `t`: the plug of this port is alive or dead. Radios and services never do.
    fn report(&mut self, t: Time, out: &mut Vec<(PortName, bool)>);
    fn drops(&mut self, t: Time, out: &mut Vec<Dropped>);
    fn outputs(&self, t: Time, out: &mut BTreeMap<String, Value>);
    /// Called after the arrivals of an instant and before its first offer.
    fn ask(&self, t: Time, port: &PortName, question: AirQuestion) -> Result<AnswerIs, LinkError>;
    fn reach(&self, t: Time) -> Option<Reach>;
}

pub type Made = Result<Box<dyn Link>, String>;
pub type Make<'a> = &'a dyn Fn(&LinkSpec, &[(PortName, PortSpec)], &Seed, Option<Arc<dyn Places>>) -> Made;

pub fn real(_: &LinkSpec, _: &[(PortName, PortSpec)], _: &Seed, _: Option<Arc<dyn Places>>) -> Made {
    unimplemented!("the contract has no forms for radios and services yet")
}

// ---- The only places that build a form -------------------------------------------------------------------------------------------------------

pub fn air_offer(data: &[u8], air_time_ns: u64) -> Offer {
    Offer::Air(Transmission { data: Data::new(data), air_time_ns: Count::new(air_time_ns).unwrap() })
}
pub fn packet_offer(data: Vec<u8>, to: Option<&str>) -> Offer {
    Offer::Packet(PacketOffer { data: Data::new(data), to: to.map(String::from) })
}
pub fn bytes_offer(data: &[u8]) -> Offer {
    Offer::Bytes(Data::new(data))
}
pub fn radio(frequency_hz: u64, bandwidth_hz: Option<u64>, must_match: &[(&str, Value)]) -> PortSpec {
    let must_match = must_match.iter().map(|(key, value)| (key.to_string(), value.clone())).collect();
    let bandwidth_hz = bandwidth_hz.map(|w| Count::new(w).unwrap());
    PortSpec { line: Some(Line::Air(AirLine { frequency_hz: Count::new(frequency_hz).unwrap(), bandwidth_hz, must_match })) }
}
pub fn service_end(name: &str) -> PortSpec {
    PortSpec { line: Some(Line::Service(ServiceLine { name: name.into() })) }
}
/// A port without facts of its own, as that of a USB cable.
pub fn plain_end() -> PortSpec {
    PortSpec { line: None }
}
pub fn link_spec(name: &str, behaviour: &str, smallest_delay_ns: u64, ends: Vec<PortName>) -> LinkSpec {
    LinkSpec {
        behaviour: behaviour.into(),
        conditions: BTreeMap::new(),
        ends,
        keeps_order: true,
        from: BTreeMap::new(),
        name: name.into(),
        sends_again: false,
        settings: BTreeMap::new(),
        sides: BTreeMap::new(),
        smallest_delay_ns: Count::new(smallest_delay_ns).unwrap(),
    }
}
