//! If this asset fails, what is affected?

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    thread,
};

use crate::graph::{FlowIx, Graph, Ix, TeamIx};

/// Where the failure starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Group(Ix),
    /// One member. Its group is affected only when it was the last one left.
    Member {
        group: Ix,
        last: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Affected {
    pub group: Ix,
    /// Steps from the start.
    pub distance: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AffectedTeam {
    /// `None` means that these groups have no owner, so there is nobody to call.
    pub team: Option<TeamIx>,
    pub distance: u32,
    pub assets: u64,
    /// Nearest first.
    pub groups: Vec<Ix>,
}

/// A group that loses some of its members but is not affected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartlyHosted {
    pub group: Ix,
    pub lost: u32,
    pub members: u32,
}

/// The failure goes from one team to another: something that `to` runs needs something of `from`, and both are hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crossing {
    /// `None` means no owner.
    pub from: Option<TeamIx>,
    pub to: Option<TeamIx>,
    /// Steps from the start to where it leaves `from`.
    pub distance: u32,
    /// The flows it follows, sorted. None when no flow uses these connections.
    pub flows: Vec<FlowIx>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Impact {
    /// Nearest first, then by name.
    pub groups: Vec<Affected>,
    pub asset_count: u64,
    /// Nearest first, then the one with the most affected groups. No owner comes last.
    pub teams: Vec<AffectedTeam>,
    pub partly_hosted: Vec<PartlyHosted>,
}

/// How much one group holds up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Holds {
    pub assets: u64,
    pub groups: u32,
}

/// Walks the graph again and again without asking for new memory each time.
pub struct Walker<'g> {
    graph: &'g Graph,
    turn: u32,
    /// The turn in which a group was last visited.
    seen: Vec<u32>,
    /// The turn in which a hosting was last lost.
    gone: Vec<u32>,
    /// The turn and the number of members that a group lost in it.
    lost: Vec<(u32, u32)>,
    losers: Vec<Ix>,
    found: Vec<Affected>,
}

impl<'g> Walker<'g> {
    pub fn new(graph: &'g Graph) -> Self {
        Self {
            graph,
            turn: 0,
            seen: vec![0; graph.len()],
            gone: vec![0; graph.hosting_count()],
            lost: vec![(0, 0); graph.len()],
            losers: Vec::new(),
            found: Vec::new(),
        }
    }

    fn visit(&mut self, group: Ix, distance: u32) {
        if let Some(seen) = self.seen.get_mut(group.at())
            && *seen != self.turn
        {
            *seen = self.turn;
            self.found.push(Affected { group, distance });
        }
    }

    fn begin(&mut self) {
        self.turn += 1;
        self.found.clear();
        self.losers.clear();
    }

    /// Everything that is affected, nearest first. The start is not part of it.
    pub fn walk(&mut self, start: Start) -> &[Affected] {
        self.begin();
        let skip = match start {
            Start::Group(group) => {
                self.visit(group, 0);
                1
            }
            Start::Member { group, last: true } => {
                self.visit(group, 1);
                0
            }
            Start::Member { last: false, .. } => 0,
        };
        self.spread(skip)
    }

    /// Everything that is affected when all of these fail at the same time, nearest first. They are not part of it
    /// themselves, even when one of them relies on another.
    pub fn walk_all(&mut self, starts: &[Ix]) -> &[Affected] {
        self.begin();
        for start in starts {
            self.visit(*start, 0);
        }
        self.spread(self.found.len())
    }

    /// Follows the failure from what was found so far. The first `skip` groups are where it starts.
    fn spread(&mut self, skip: usize) -> &[Affected] {
        let graph = self.graph;
        let mut next = 0;
        while let Some(Affected { group, distance }) = self.found.get(next).copied() {
            next += 1;
            for caller in graph.backward(group) {
                self.visit(caller, distance + 1);
            }
            for link in graph.needed_by(group).filter(|link| link.hosts()) {
                // A group with members depends on where those run, not on its own host.
                if graph.group(link.from).is_some_and(|guest| guest.members == 0 && !guest.is_missing()) {
                    self.visit(link.from, distance + 1);
                }
            }
            for (at, hosting) in graph.hosted_on(group) {
                let Some(gone) = self.gone.get_mut(at) else { continue };
                if *gone == self.turn {
                    continue;
                }
                *gone = self.turn;
                let Some((turn, lost)) = self.lost.get_mut(hosting.group.at()) else { continue };
                if *turn != self.turn {
                    (*turn, *lost) = (self.turn, 0);
                    self.losers.push(hosting.group);
                }
                *lost += hosting.members;
                let all = *lost;
                if graph.group(hosting.group).is_some_and(|guest| !guest.is_missing() && all >= guest.members) {
                    self.visit(hosting.group, distance + 1);
                }
            }
        }
        self.found.get(skip..).unwrap_or_default()
    }

    pub fn holds(&mut self, start: Ix) -> Holds {
        let graph = self.graph;
        let found = self.walk(Start::Group(start));
        Holds {
            groups: found.len() as u32,
            assets: found.iter().filter_map(|affected| graph.group(affected.group)).map(|group| group.assets()).sum(),
        }
    }

    pub fn impact(&mut self, start: Start) -> Impact {
        let groups = self.walk(start).to_vec();
        self.sum_up(groups)
    }

    /// What is affected when all of these fail at the same time.
    pub fn impact_of_all(&mut self, starts: &[Ix]) -> Impact {
        let groups = self.walk_all(starts).to_vec();
        self.sum_up(groups)
    }

    fn sum_up(&self, mut groups: Vec<Affected>) -> Impact {
        let graph = self.graph;
        groups.sort_unstable_by_key(|affected| (affected.distance, affected.group));

        let mut teams: BTreeMap<Option<TeamIx>, AffectedTeam> = BTreeMap::new();
        let mut asset_count = 0;
        for affected in &groups {
            let Some(group) = graph.group(affected.group) else { continue };
            asset_count += group.assets();
            let team = teams.entry(group.team).or_insert_with(|| AffectedTeam {
                team: group.team,
                distance: affected.distance,
                assets: 0,
                groups: Vec::new(),
            });
            team.assets += group.assets();
            team.groups.push(affected.group);
        }
        let mut teams: Vec<AffectedTeam> = teams.into_values().collect();
        teams.sort_by_key(|team| (team.team.is_none(), team.distance, usize::MAX - team.groups.len(), team.team));

        let mut partly_hosted: Vec<PartlyHosted> = self
            .losers
            .iter()
            .filter(|loser| self.seen.get(loser.at()).is_some_and(|seen| *seen != self.turn))
            .filter_map(|loser| {
                let group = graph.group(*loser).filter(|group| !group.is_missing())?;
                let (_, lost) = self.lost.get(loser.at())?;
                Some(PartlyHosted { group: *loser, lost: *lost, members: group.members })
            })
            .collect();
        partly_hosted.sort_unstable_by_key(|partly| partly.group);
        Impact { groups, asset_count, teams, partly_hosted }
    }
}

impl Graph {
    pub fn impact(&self, start: Start) -> Impact {
        Walker::new(self).impact(start)
    }

    /// What is affected when all of these fail at the same time.
    pub fn impact_of_all(&self, starts: &[Ix]) -> Impact {
        Walker::new(self).impact_of_all(starts)
    }

    /// How this impact spreads from team to team, nearest first. When several flows use the same connections, and one
    /// of them ends at what fails, then only that one carries the failure.
    pub fn crossings(&self, starts: &[Ix], impact: &Impact) -> Vec<Crossing> {
        let hit: HashMap<Ix, u32> = impact
            .groups
            .iter()
            .map(|affected| (affected.group, affected.distance))
            .chain(starts.iter().map(|start| (*start, 0)))
            .collect();
        let ending: BTreeSet<FlowIx> =
            starts.iter().flat_map(|start| self.needed_by(*start)).flat_map(|link| link.flows()).collect();
        let mut found: BTreeMap<(Option<TeamIx>, Option<TeamIx>), Crossing> = BTreeMap::new();
        for affected in &impact.groups {
            for link in self.needs(affected.group).filter(|link| link.carries()) {
                let (Some(distance), Some(needed)) = (hit.get(&link.to), self.group(link.to)) else { continue };
                let Some(caller) = self.group(link.from).filter(|caller| caller.team != needed.team) else { continue };
                let (from, to) = (needed.team, caller.team);
                let crossing =
                    found.entry((from, to)).or_insert(Crossing { from, to, distance: *distance, flows: Vec::new() });
                crossing.distance = crossing.distance.min(*distance);
                crossing.flows.extend(link.flows());
            }
        }
        let mut crossings: Vec<Crossing> = found.into_values().collect();
        for crossing in &mut crossings {
            crossing.flows.sort_unstable();
            crossing.flows.dedup();
            if crossing.flows.iter().any(|flow| ending.contains(flow)) {
                crossing.flows.retain(|flow| ending.contains(flow));
            }
        }
        crossings.sort_by_key(|crossing| crossing.distance);
        crossings
    }

    /// What every group holds up, in the order of the groups.
    pub fn all_holds(&self) -> Vec<Holds> {
        let threads = thread::available_parallelism().map_or(1, |cores| cores.get().min(8));
        let share = self.len().div_ceil(threads).max(1);
        let groups: Vec<Ix> = self.groups().map(|(ix, _)| ix).collect();
        let work = &|part: &[Ix]| {
            let mut walker = Walker::new(self);
            part.iter().map(|ix| walker.holds(*ix)).collect::<Vec<Holds>>()
        };
        thread::scope(|scope| {
            let parts: Vec<_> = groups.chunks(share).map(|part| (part, scope.spawn(move || work(part)))).collect();
            // A thread that stopped early must not leave a hole, so its part is done again here.
            parts.into_iter().flat_map(|(part, thread)| thread.join().unwrap_or_else(|_| work(part))).collect()
        })
    }
}
