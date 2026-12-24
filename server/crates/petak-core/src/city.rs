//! All teams on one map.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use crate::{
    graph::{FlowIx, Graph, TeamIx},
    types::AssetType,
};

/// The most districts that belong to a team. With more teams, the last place is for all the others.
pub const TEAMS: usize = 24;
/// The most buildings in one district.
pub const BUILDINGS: usize = 4;
/// The most lines when nobody has made a flow yet.
pub const PLAIN_LINES: usize = 20;
/// The place of the district for everything without an owner. No team ever gets it.
pub const NOBODY_SLOT: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    Team(TeamIx),
    /// All teams that have no district of their own.
    Others,
    Nobody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct District {
    pub place: Place,
    pub slot: u32,
    /// Assets that are not missing.
    pub assets: u64,
    pub groups: u32,
    /// The types with the most assets, most first.
    pub types: Vec<(AssetType, u64)>,
    /// How many teams share this district. One, except in "Other teams".
    pub teams: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityLine {
    pub from: Place,
    pub to: Place,
    /// `to` needs something of `from` too. One line stands for both directions.
    pub both: bool,
    /// `None` until someone has made a flow.
    pub flow: Option<FlowIx>,
    pub edges: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct City {
    /// In the order of their slots.
    pub districts: Vec<District>,
    pub lines: Vec<CityLine>,
    pub assets: u64,
    pub teams: u32,
}

/// The first slot that a new team can take.
pub fn free_slot(taken: impl IntoIterator<Item = u32>) -> u32 {
    let taken: BTreeSet<u32> = taken.into_iter().chain([NOBODY_SLOT]).collect();
    (0..).find(|slot| !taken.contains(slot)).unwrap_or(u32::MAX)
}

#[derive(Default)]
struct Sum {
    assets: u64,
    groups: u32,
    types: BTreeMap<AssetType, u64>,
}

impl Graph {
    fn sum(&self, owner: Option<TeamIx>, sum: &mut Sum) {
        for group in self.owned_by(owner).filter_map(|ix| self.group(ix)) {
            sum.groups += 1;
            sum.assets += group.assets();
            *sum.types.entry(group.asset_type.clone()).or_default() += group.assets();
        }
    }

    pub fn city(&self) -> City {
        let mut sums: Vec<(TeamIx, Option<u32>, Sum)> = self
            .teams()
            .map(|(ix, team)| {
                let mut sum = Sum::default();
                self.sum(Some(ix), &mut sum);
                (ix, team.city_slot, sum)
            })
            .collect();
        let teams = sums.len();
        let others = if teams > TEAMS {
            sums.sort_by_key(|(ix, _, sum)| (Reverse(sum.assets), *ix));
            sums.split_off(TEAMS - 1)
        } else {
            Vec::new()
        };

        // Every district keeps its own slot when that is on the grid. The others fill what is left.
        let on_grid = |slot: &u32| *slot <= TEAMS as u32 && *slot != NOBODY_SLOT;
        let mut taken: BTreeSet<u32> = sums.iter().filter_map(|(_, slot, _)| slot.filter(on_grid)).collect();
        let mut place = |slot: Option<u32>| {
            slot.filter(on_grid).unwrap_or_else(|| {
                let free = free_slot(taken.iter().copied());
                taken.insert(free);
                free
            })
        };
        let mut home: BTreeMap<Option<TeamIx>, Place> = BTreeMap::new();
        let mut districts: Vec<District> = Vec::new();
        for (ix, slot, sum) in sums {
            home.insert(Some(ix), Place::Team(ix));
            districts.push(district(Place::Team(ix), place(slot), 1, sum));
        }
        if !others.is_empty() {
            let mut all = Sum::default();
            for (ix, _, sum) in &others {
                home.insert(Some(*ix), Place::Others);
                all.assets += sum.assets;
                all.groups += sum.groups;
                for (kind, assets) in &sum.types {
                    *all.types.entry(kind.clone()).or_default() += assets;
                }
            }
            districts.push(district(Place::Others, place(None), others.len() as u32, all));
        }
        let mut nobody = Sum::default();
        self.sum(None, &mut nobody);
        if nobody.groups > 0 {
            home.insert(None, Place::Nobody);
            districts.push(district(Place::Nobody, NOBODY_SLOT, 0, nobody));
        }
        districts.sort_by_key(|district| district.slot);
        City { lines: self.city_lines(&home), districts, assets: self.assets(), teams: teams as u32 }
    }

    fn city_lines(&self, home: &BTreeMap<Option<TeamIx>, Place>) -> Vec<CityLine> {
        let place = |ix| self.group(ix).filter(|group| !group.is_missing()).and_then(|group| home.get(&group.team));
        let mut lines: BTreeMap<(Option<FlowIx>, Place, Place), CityLine> = BTreeMap::new();
        for link in self.links() {
            let (Some(from), Some(to)) = (place(link.from), place(link.to)) else { continue };
            if from == to {
                continue;
            }
            let (one, other) = (*from.min(to), *from.max(to));
            let mut add = |flow, edges| {
                let line = lines.entry((flow, one, other)).or_insert(CityLine {
                    from: *from,
                    to: *to,
                    both: false,
                    flow,
                    edges: 0,
                });
                line.edges += edges;
                line.both |= line.from != *from;
            };
            if self.flows().len() == 0 {
                add(None, link.edges.len() as u32);
            } else {
                for flow in link.flows() {
                    add(Some(flow), link.edges.iter().filter(|edge| edge.flows.contains(&flow)).count() as u32);
                }
            }
        }
        let mut lines: Vec<CityLine> = lines.into_values().collect();
        if self.flows().len() == 0 {
            lines.sort_by_key(|line| (Reverse(line.edges), line.from, line.to));
            lines.truncate(PLAIN_LINES);
        }
        lines
    }
}

fn district(place: Place, slot: u32, teams: u32, sum: Sum) -> District {
    let mut types: Vec<(AssetType, u64)> = sum.types.into_iter().filter(|(_, assets)| *assets > 0).collect();
    types.sort_by(|a, b| (Reverse(a.1), a.0.name()).cmp(&(Reverse(b.1), b.0.name())));
    types.truncate(BUILDINGS);
    District { place, slot, assets: sum.assets, groups: sum.groups, types, teams }
}
