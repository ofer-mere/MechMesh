//! What is refused before a run: a system that does not hold together.

use crate::CannotRun;
use mm_contract::{Link, PortName, System};
use mm_types::LONGEST_RUN;
use std::collections::BTreeMap;

/// The names of the ports of each part, in the order of [`System::parts`], and the number of the link that ends there.
pub type Ports = Vec<BTreeMap<String, (PortName, Option<usize>)>>;

pub fn system(system: &System, links: &[Box<dyn Link>]) -> Result<Ports, CannotRun> {
    let bad = |why: String| Err(CannotRun::BadSystem(why));
    let ports = connections(system)?;
    if system.end > LONGEST_RUN {
        return Err(CannotRun::TooLong);
    }
    let (parts, names): (Vec<_>, Vec<_>) = (system.parts.iter().map(|p| &p.name).collect(), system.links.iter().map(|l| &l.name).collect());
    for (what, names) in [("parts", &parts), ("links", &names)] {
        if let Some(pair) = names.windows(2).find(|pair| pair[0] >= pair[1]) {
            return bad(format!("the {what} {} and {} do not stand in the order of their names", pair[0], pair[1]));
        }
    }
    if links.len() != system.links.len() {
        return bad(format!("there are {} links for a system with {}", links.len(), system.links.len()));
    }
    if let Some(nobody) = system.expect_crash.iter().find(|name| !parts.contains(name)) {
        return bad(format!("{nobody} may crash, and there is no such part"));
    }
    let mut facts = links.iter().map(|link| link.facts().smallest_delay_ns);
    match system.links.iter().find(|spec| facts.next() == Some(0) || spec.smallest_delay_ns.get() == 0) {
        Some(spec) => Err(CannotRun::NoDelay { link: spec.name.clone() }),
        None => Ok(ports),
    }
}

/// [`LinkSpec::ends`](mm_contract::LinkSpec::ends) decides who is on a link. Refuses a system in which
/// [`PortSpec::connected`](mm_contract::PortSpec::connected) says something else, in which an end is no port, or in which
/// two ends are the same port: then nobody could say where an item goes.
pub fn connections(system: &System) -> Result<Ports, CannotRun> {
    let bad = |why: String| Err(CannotRun::BadSystem(why));
    let mut ends = BTreeMap::new();
    for (number, link) in system.links.iter().enumerate() {
        for end in &link.ends {
            if system.port(end).is_none() {
                return bad(format!("a link ends at {end}, and there is no such port"));
            }
            if ends.insert(end.clone(), number).is_some() {
                return bad(format!("two ends of links are at the port {end}"));
            }
        }
    }
    let mut ports = Ports::new();
    for part in &system.parts {
        let mut own = BTreeMap::new();
        for (name, port) in &part.ports {
            let Ok(full) = PortName::new(&part.name, name) else { return bad(format!("{}.{name} is not the full name of a port", part.name)) };
            let link = ends.get(&full).copied();
            if port.connected != link.is_some() {
                let (says, but) = if port.connected { ("connected", "no link ends there") } else { ("not connected", "a link ends there") };
                return bad(format!("the port {full} is marked as {says}, but {but}"));
            }
            own.insert(name.clone(), (full, link));
        }
        ports.push(own);
    }
    Ok(ports)
}
