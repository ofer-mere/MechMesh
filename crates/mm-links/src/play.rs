//! A small engine for the unit tests of the links: it calls one link by the steps in the documentation of [`Link`] and writes down what it says.
//! The rule tests in `tests/` have a driver of their own, which checks much more.

use mm_contract::{Item, Level, Link, LinkChange, LinkError, LinkSpec, Offer, PortName, PortSpec, What};
use mm_types::{Seed, Time};

pub enum Do {
    Offer(&'static str, Offer),
    Change(LinkChange),
}

pub fn port(name: &str) -> PortName {
    PortName::try_from(name.to_string()).unwrap()
}

pub fn plug(name: &str, inside: bool) -> Do {
    Do::Change(LinkChange::Plug { port: port(name), inside })
}

pub fn power(name: &str, on: bool) -> Do {
    Do::Change(LinkChange::Power { port: port(name), on })
}

pub fn set(key: &str, value: mm_contract::Value) -> Do {
    Do::Change(LinkChange::Set { key: key.into(), value, from: None })
}

/// A link between these ports, with a smallest delay of 1,000 ns.
pub fn make(behaviour: &str, change: impl FnOnce(&mut LinkSpec), ends: &[(&str, PortSpec)]) -> Box<dyn Link> {
    let ends: Vec<_> = ends.iter().map(|(name, spec)| (port(name), spec.clone())).collect();
    let mut spec = LinkSpec::new("link", "core/link", behaviour, 1000_u32.into(), ends.iter().map(|(name, _)| name.clone()).collect());
    change(&mut spec);
    crate::make(&spec, &ends, &Seed::from(1)).unwrap()
}

fn words(item: &Item) -> String {
    match item {
        Item::Level(level) => word(*level).into(),
        Item::Bytes(b) => format!("{:?}", b.data),
        Item::Can(f) => format!("{:x}", f.id),
        Item::Ethernet(f) => format!("frame {}", f.frame.data[0]),
        Item::Request(r) => format!("asks {}", r.id.get()),
        Item::Response(r) => format!("answers {} {:?}", r.id.get(), r.status),
        other => format!("{other:?}"),
    }
}

fn word(level: Level) -> &'static str {
    match level {
        Level::High => "high",
        Level::Low => "low",
        _ => "open",
    }
}

/// Each arrival as `at port item`, each lost one as `at port lost`, each word of the link as `at port says ..`. The offers and changes must be in
/// the order of time, and for one moment the changes come first. `answer`: what a port offers in the instant of an arrival.
pub fn play(link: &mut dyn Link, list: Vec<(u64, Do)>, answer: impl Fn(&Item) -> Option<Offer>, end: u64) -> Vec<String> {
    let mut lines = vec![];
    let mut list = list.into_iter().peekable();
    loop {
        let wanted = link.next().map(Time::ns);
        let Some(now) = list.peek().map(|(at, _)| *at).into_iter().chain(wanted).min().filter(|now| *now <= end) else { return lines };
        let t = Time::new(now).unwrap();
        let mut offers = vec![];
        let mut due = wanted == Some(now);
        while let Some((_, what)) = list.next_if(|(at, _)| *at == now) {
            match what {
                Do::Offer(from, item) => offers.push((port(from), item)),
                Do::Change(change) => {
                    link.change(t, &change).unwrap();
                    link.drops(t, &mut vec![]);
                    due = true;
                }
            }
        }
        if due {
            let mut arrived = vec![];
            link.deliver(t, &mut arrived);
            for d in arrived {
                let items: Vec<_> = d.items.iter().map(words).collect();
                lines.push(format!("{now} {} {}", d.to, if items.is_empty() { "lost".into() } else { items.join(" + ") }));
                offers.extend(d.items.iter().filter_map(&answer).map(|offer| (d.to.clone(), offer)));
            }
            let mut said = vec![];
            link.report(t, &mut said);
            for r in said {
                let what = match r.what {
                    What::Level(level) => word(level).into(),
                    other => format!("{other:?}"),
                };
                lines.push(format!("{now} {} says {what}", r.to));
            }
            link.drops(t, &mut vec![]);
        }
        for (from, item) in offers {
            match link.offer(t, &from, &item) {
                Ok(()) => {}
                Err(LinkError::AtFault { why, .. }) => lines.push(format!("{now} {from} fault: {why}")),
                Err(e) => panic!("{e}"),
            }
        }
        link.decide(t, &mut vec![]);
        link.drops(t, &mut vec![]);
        assert!(link.next().is_none_or(|next| next > t), "the link wants a moment that is not later than {now}");
    }
}
