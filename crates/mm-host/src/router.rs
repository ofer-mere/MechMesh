use mm_contract::{Host, PartId, Reply, ToPart};
use std::collections::BTreeMap;

/// Sends each message to the host of its part: some parts run in this process, others in children.
///
/// The seam for new ways to run a part. A board (milestone 5) is one more [`Host`] here.
#[derive(Default)]
pub struct Router {
    hosts: Vec<Box<dyn Host>>,
    of_part: BTreeMap<PartId, usize>,
}

impl Router {
    pub fn new() -> Router {
        Router::default()
    }

    /// Gives these parts to a host. A part that is given twice belongs to the later one.
    pub fn add(&mut self, parts: impl IntoIterator<Item = PartId>, host: Box<dyn Host>) {
        self.of_part.extend(parts.into_iter().map(|part| (part, self.hosts.len())));
        self.hosts.push(host);
    }
}

impl Host for Router {
    /// A part without a host gets no reply. The engine then reports a fault in MechMesh, which it is.
    fn exchange(&mut self, batch: Vec<ToPart>) -> Vec<Reply> {
        let mut batches: Vec<Vec<ToPart>> = self.hosts.iter().map(|_| vec![]).collect();
        for message in batch {
            if let Some(host) = self.of_part.get(&message.part()) {
                batches[*host].push(message);
            }
        }
        self.hosts.iter_mut().zip(batches).filter(|(_, batch)| !batch.is_empty()).flat_map(|(host, batch)| host.exchange(batch)).collect()
    }
}
