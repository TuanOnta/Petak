//! Where a single failure takes everything with it.

use std::{cmp::Reverse, collections::HashMap};

use crate::{
    graph::{Graph, Group, Ix},
    impact::Holds,
    types::{AssetType, KnownType, Shape},
};

/// Why a group fails as a whole when one thing fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// There is only one of it.
    Alone,
    /// There are several, but every one of them runs on this host.
    SameHost(Ix),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeakSpot {
    pub group: Ix,
    pub reason: Reason,
    pub holds: Holds,
}

/// Whether a group without members is one running thing. An Ingress or a volume claim is always there once, and that
/// says nothing. Of a workload without pods we do not know enough to say anything.
fn runs_by_itself(group: &Group) -> bool {
    let AssetType::Known(known) = &group.asset_type else { return false };
    match known.kubernetes_kind() {
        // Nothing starts such a pod again.
        Some(_) => *known == KnownType::Pod,
        None => match known.shape() {
            Shape::Work | Shape::Db | Shape::Cache | Shape::Queue | Shape::Vm => true,
            Shape::Net | Shape::Gate | Shape::Svc => false,
        },
    }
}

impl Graph {
    /// Groups that one failure takes down although others rely on them, the ones that hold up the most first.
    /// `holds` is what every group holds up, in the order of the groups.
    pub fn weak_spots(&self, holds: &[Holds]) -> Vec<WeakSpot> {
        // The only host of a group so far, and how many of its members run there. `None` when there are several hosts.
        let mut homes: HashMap<Ix, Option<(Ix, u32)>> = HashMap::new();
        for hosting in self.hostings() {
            let here = match hosting.hosts() {
                [host] => Some((*host, hosting.members)),
                [] | [_, _, ..] => None,
            };
            homes
                .entry(hosting.group)
                .and_modify(|known| {
                    *known = match (*known, here) {
                        (Some((one, members)), Some((other, more))) if one == other => Some((one, members + more)),
                        (Some(_) | None, Some(_) | None) => None,
                    }
                })
                .or_insert(here);
        }
        let mut spots: Vec<WeakSpot> = self
            .groups()
            .filter(|(_, group)| !group.is_missing())
            .filter_map(|(ix, group)| {
                let holds = holds.get(self.place(ix)).copied().filter(|holds| holds.groups > 0)?;
                let reason = match group.members {
                    0 => runs_by_itself(group).then_some(Reason::Alone),
                    1 => Some(Reason::Alone),
                    // When the host of some members is not known, neither is whether they share it.
                    all => homes
                        .get(&ix)
                        .copied()
                        .flatten()
                        .filter(|(_, here)| *here == all)
                        .map(|(host, _)| Reason::SameHost(host)),
                }?;
                Some(WeakSpot { group: ix, reason, holds })
            })
            .collect();
        spots.sort_by_key(|spot| (Reverse(spot.holds), spot.group));
        spots
    }
}
