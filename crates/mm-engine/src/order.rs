//! In which order the engine calls and visits.

use crate::Order;

/// Gives each group of parts or links the order in which it is called. A new shuffled order each time.
pub struct Caller {
    order: Order,
    /// How many orders were given so far.
    given: u64,
}

impl Caller {
    pub fn new(order: Order) -> Caller {
        Caller { order, given: 0 }
    }

    /// `group` stands in the order of names.
    pub fn arrange(&mut self, group: &mut [usize]) {
        match self.order {
            Order::ByName => (),
            Order::Reversed => group.reverse(),
            Order::Shuffled(number) => {
                self.given += 1;
                let mut state = mix(number) ^ self.given;
                for last in (1..group.len()).rev() {
                    state = mix(state);
                    // The rest is at most `last`, so it fits. It need not be spread quite evenly
                    group.swap(last, (state % (last as u64 + 1)) as usize);
                }
            }
        }
    }
}

/// One step of SplitMix64. This is no luck of the simulation: that comes from [`mm_types::Seed`] only.
fn mix(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn orders(order: Order, n: usize) -> Vec<Vec<usize>> {
        let mut caller = Caller::new(order);
        let mut given = || {
            let mut group: Vec<usize> = (0..4).collect();
            caller.arrange(&mut group);
            group
        };
        (0..n).map(|_| given()).collect()
    }

    #[test]
    fn three_kinds_of_order() {
        assert_eq!(orders(Order::ByName, 2), [[0, 1, 2, 3], [0, 1, 2, 3]]);
        assert_eq!(orders(Order::Reversed, 2), [[3, 2, 1, 0], [3, 2, 1, 0]]);
        let shuffled = orders(Order::Shuffled(1), 1000);
        assert_eq!(shuffled, orders(Order::Shuffled(1), 1000));
        assert_ne!(shuffled, orders(Order::Shuffled(2), 1000));
        assert_eq!(shuffled.into_iter().collect::<BTreeSet<_>>().len(), 24, "all orders of four come");
    }
}
