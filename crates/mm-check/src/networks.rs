//! Networks: ports that can exchange frames, and their IP addresses.

use crate::addresses::InterfaceAddress;
use crate::model::Model;
use crate::place::Thing;
use crate::report::Report;
use indexmap::IndexMap;
use mm_types::Value;
use std::net::IpAddr;

/// A port by the names of its part and itself.
type PortName<'m> = (&'m str, &'m str);

/// Groups of ports that are joined with each other, directly or through others.
#[derive(Default)]
struct Groups<'m> {
    /// Each port, in the order in which it was first named, with the position of the port that it follows.
    /// The one that follows itself stands for the group.
    follows: IndexMap<PortName<'m>, usize>,
}

impl<'m> Groups<'m> {
    fn head(&mut self, port: PortName<'m>) -> usize {
        let new = self.follows.len();
        let mut at = *self.follows.entry(port).or_insert(new);
        while self.follows[at] != at {
            at = self.follows[at];
        }
        at
    }

    /// Join all these ports into one group.
    fn join(&mut self, ports: &[PortName<'m>]) {
        let Some((first, others)) = ports.split_first() else { return };
        for port in others {
            // The first port is named first. The order decides which port a finding compares the others with.
            let head = self.head(*first);
            let other = self.head(*port);
            self.follows[other] = head;
        }
    }
}

impl Model<'_> {
    /// Join ports that can exchange frames, through switches and access points, and compare their IP addresses.
    pub(crate) fn check_networks(&self, report: &mut Report) {
        let mut groups = Groups::default();
        for link in self.links.values().filter(|l| l.shape != "service") {
            let ports: Vec<PortName> =
                link.ends.iter().filter(|e| self.has_setting(&self.parts[&e.part].ports[&e.port], "address")).map(|e| (e.part.as_str(), e.port.as_str())).collect();
            groups.join(&ports);
        }
        for (path, part) in &self.parts {
            let inside = part.def.strings("one_network");
            let ports: Vec<PortName> = part.ports.iter().filter(|(_, port)| inside.contains(&port.text("base"))).map(|(name, _)| (path.as_str(), name.as_str())).collect();
            groups.join(&ports);
        }
        let ports: Vec<PortName> = groups.follows.keys().copied().collect();
        let mut networks: IndexMap<usize, Vec<(Thing, InterfaceAddress)>> = IndexMap::new();
        for (part, port) in ports {
            // An address without a point is a node number or a bus address. One that is wrong was reported at its port.
            let written = self.parts[part].ports[port].get("address").and_then(Value::as_str).filter(|text| text.contains('.'));
            if let Some(address) = written.and_then(InterfaceAddress::parse) {
                networks.entry(groups.head((part, port))).or_default().push((Thing::Port(part, port), address));
            }
        }
        for network in networks.values() {
            self.compare_addresses(network, report);
        }
    }

    /// All addresses in one network: each only once, and all in one range.
    fn compare_addresses(&self, network: &[(Thing, InterfaceAddress)], report: &mut Report) {
        let mut seen: IndexMap<IpAddr, Thing> = IndexMap::new();
        for (name, address) in network {
            let ip = address.address;
            if let Some(first) = seen.get(&ip) {
                self.error(report, "ip-address-twice", *name, format!("{first} and {name} both use {ip}"));
            }
            seen.entry(ip).or_insert(*name);
        }
        let Some(((first_name, first), others)) = network.split_first() else { return };
        for (name, address) in others.iter().filter(|(_, a)| a.network() != first.network()) {
            let message = format!("{first_name} is {first} and {name} is {address}. They share a cable network but not an address range");
            self.error(report, "ip-networks-differ", *name, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::project;

    #[test]
    fn addresses_behind_a_switch() {
        let host = |address: &str| format!("{{ type: unknown, has_ports: {{ e: {{ type: 100base-tx, address: {address} }} }} }}");
        let lines = project(&format!(
            "components: {{ s: {{ type: lib/switch }}, a: {}, b: {}, c: {}, alone: {} }}
links: {{ l1: {{ cable: lib/patch, ports: [a.e, s.p1] }}, l2: {{ cable: lib/patch, ports: [b.e, s.p2] }}, l3: {{ cable: lib/patch, ports: [c.e, s.p3] }} }}",
            host("10.0.0.1/24"),
            host("10.0.0.1/255.255.255.0"),
            host("10.0.1.3/24"),
            host("10.0.0.1/8")
        ));
        assert_eq!(
            lines,
            [
                "error[ip-address-twice] p b.e: a.e and b.e both use 10.0.0.1",
                "error[ip-networks-differ] p c.e: a.e is 10.0.0.1/24 and c.e is 10.0.1.3/24. They share a cable network but not an address range",
            ]
        );
    }
}
