//! Random graphs, checked against slow versions that are easy to read.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeSet, HashMap};

use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, HostingInput, Ix, TeamInput},
    ids::{AssetId, EdgeId, TeamId},
    impact::{Holds, Start},
    routes,
    types::{AssetType, EdgeKind},
    view::{LIMIT, Part},
};
use petgraph::{algo::dijkstra, graph::DiGraph};
use proptest::prelude::*;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Debug)]
struct World {
    /// For every group: members, team, and whether it is missing.
    groups: Vec<(u32, Option<usize>, bool)>,
    /// From, to, and kind.
    edges: Vec<(usize, usize, EdgeKind)>,
    /// Group, host, and how many of its members run there.
    hostings: Vec<(usize, usize, u32)>,
}

const TEAMS: usize = 4;

fn asset(number: usize) -> AssetId {
    AssetId(Uuid::from_u128(number as u128 + 1))
}

fn world(groups: usize, edges: usize) -> impl Strategy<Value = World> {
    let kind = prop_oneof![6 => Just(EdgeKind::Calls), 2 => Just(EdgeKind::Uses), 1 => Just(EdgeKind::RunsOn)];
    (2..=groups).prop_flat_map(move |size| {
        (
            prop::collection::vec((0_u32..4, prop::option::weighted(0.8, 0..TEAMS), prop::bool::weighted(0.1)), size),
            prop::collection::vec((0..size, 0..size, kind.clone()), 0..=edges),
            prop::collection::vec((0..size, 0..size, 1_u32..3), 0..=size),
        )
            .prop_map(|(groups, edges, hostings)| {
                let mut left: Vec<u32> = groups.iter().map(|(members, ..)| *members).collect();
                let hostings = hostings
                    .into_iter()
                    .filter_map(|(group, host, members)| {
                        let members = members.min(left[group]);
                        left[group] -= members;
                        (members > 0 && group != host).then_some((group, host, members))
                    })
                    .collect();
                World { groups, edges, hostings }
            })
    })
}

impl World {
    fn graph(&self) -> Graph {
        let team = |number: usize| TeamId(Uuid::from_u128(number as u128 + 1));
        Graph::build(GraphInput {
            teams: (0..TEAMS)
                .map(|number| TeamInput {
                    id: team(number),
                    name: format!("team {number}"),
                    channel: None,
                    city_slot: None,
                })
                .collect(),
            flows: Vec::new(),
            groups: self
                .groups
                .iter()
                .enumerate()
                .map(|(number, (members, owner, missing))| GroupInput {
                    id: asset(number),
                    // Names in the order of the numbers, so that an index here is an index there.
                    name: format!("group {number:04}"),
                    asset_type: AssetType::from_text(["service", "database", "queue"][number % 3]),
                    technology: None,
                    namespace: Some(format!("space {}", number % 5)),
                    team: owner.map(team),
                    members: *members,
                    missing_members: 0,
                    missing_since: missing.then_some(OffsetDateTime::UNIX_EPOCH),
                    apps: Vec::new(),
                    part_of: (number % 7 == 0).then(|| format!("app {}", number % 2)),
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .enumerate()
                .map(|(number, (from, to, kind))| EdgeInput {
                    id: EdgeId(Uuid::from_u128(number as u128)),
                    from: asset(*from),
                    to: asset(*to),
                    kind: *kind,
                    flows: Vec::new(),
                })
                .collect(),
            hostings: self
                .hostings
                .iter()
                .map(|(group, host, members)| HostingInput {
                    group: asset(*group),
                    hosts: vec![asset(*host)],
                    members: *members,
                })
                .collect(),
        })
    }

    fn ok(&self, group: usize) -> bool {
        !self.groups[group].2
    }

    fn carries(&self) -> impl Iterator<Item = (usize, usize)> {
        self.edges
            .iter()
            .filter(|(from, to, kind)| *kind != EdgeKind::RunsOn && from != to)
            .map(|(from, to, _)| (*from, *to))
    }

    /// The rules of impact, word for word, repeated until nothing new appears.
    fn slow_impact(&self, start: usize) -> BTreeSet<usize> {
        let mut down = BTreeSet::from([start]);
        loop {
            let mut next = down.clone();
            for (from, to) in self.carries() {
                if self.ok(from) && down.contains(&to) {
                    next.insert(from);
                }
            }
            for (from, to, kind) in &self.edges {
                if *kind == EdgeKind::RunsOn && self.ok(*from) && self.groups[*from].0 == 0 && down.contains(to) {
                    next.insert(*from);
                }
            }
            for (group, (members, _, missing)) in self.groups.iter().enumerate() {
                let lost: u32 = self
                    .hostings
                    .iter()
                    .filter(|(guest, host, _)| *guest == group && down.contains(host))
                    .map(|(.., members)| members)
                    .sum();
                if !missing && *members > 0 && lost == *members {
                    next.insert(group);
                }
            }
            if next == down {
                down.remove(&start);
                return down;
            }
            down = next;
        }
    }

    /// Every route that never visits a group twice.
    fn slow_routes(&self, from: usize, to: usize) -> Vec<Vec<usize>> {
        let mut next: HashMap<usize, BTreeSet<usize>> = HashMap::new();
        for (a, b) in self.carries().filter(|(_, b)| self.ok(*b)) {
            next.entry(a).or_default().insert(b);
        }
        let mut done = Vec::new();
        let mut open = vec![vec![from]];
        while let Some(route) = open.pop() {
            let last = route[route.len() - 1];
            if last == to {
                done.push(route);
                continue;
            }
            for group in next.get(&last).into_iter().flatten().filter(|group| !route.contains(group)) {
                let mut longer = route.clone();
                longer.push(*group);
                open.push(longer);
            }
        }
        done.sort_by_key(|route| (route.len(), route.clone()));
        done
    }
}

fn place(graph: &Graph, number: usize) -> Ix {
    graph.find(asset(number)).unwrap()
}

fn numbers(graph: &Graph, all: &[Ix]) -> Vec<usize> {
    all.iter().map(|ix| (graph.group(*ix).unwrap().id.0.as_u128() - 1) as usize).collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    #[test]
    fn impact_is_what_the_rules_say(world in world(14, 30), start in 0_usize..14) {
        let start = start % world.groups.len();
        let graph = world.graph();
        let impact = graph.impact(Start::Group(place(&graph, start)));
        let found: Vec<Ix> = impact.groups.iter().map(|affected| affected.group).collect();
        let slow = world.slow_impact(start);
        prop_assert_eq!(numbers(&graph, &found).into_iter().collect::<BTreeSet<_>>(), slow.clone());
        prop_assert_eq!(found.len(), slow.len());
        let assets: u64 = slow.iter().map(|group| u64::from(world.groups[*group].0.max(1))).sum();
        prop_assert_eq!(impact.asset_count, assets);
        prop_assert_eq!(impact.teams.iter().map(|team| team.groups.len()).sum::<usize>(), slow.len());
        for partly in &impact.partly_hosted {
            prop_assert!(partly.lost < partly.members && !found.contains(&partly.group));
        }
        prop_assert_eq!(graph.all_holds()[start], Holds { assets, groups: slow.len() as u32 });
    }

    #[test]
    fn distances_agree_with_another_library(world in world(14, 30), start in 0_usize..14) {
        let world = World { hostings: Vec::new(), edges: world.edges.into_iter().filter(|edge| edge.2 != EdgeKind::RunsOn).collect(), ..world };
        let start = start % world.groups.len();
        let graph = world.graph();
        let mut other = DiGraph::<(), ()>::new();
        let nodes: Vec<_> = world.groups.iter().map(|_| other.add_node(())).collect();
        for (from, to) in world.carries().filter(|(from, _)| world.ok(*from)) {
            other.add_edge(nodes[to], nodes[from], ());
        }
        let steps = dijkstra(&other, nodes[start], None, |_| 1_u32);
        let impact = graph.impact(Start::Group(place(&graph, start)));
        prop_assert_eq!(impact.groups.len(), steps.len() - 1);
        for affected in &impact.groups {
            prop_assert_eq!(steps.get(&nodes[numbers(&graph, &[affected.group])[0]]), Some(&affected.distance));
        }
    }

    #[test]
    fn routes_are_the_shortest_ones(world in world(8, 22), from in 0_usize..8, to in 0_usize..8) {
        let (from, to) = (from % world.groups.len(), to % world.groups.len());
        prop_assume!(from != to);
        let graph = world.graph();
        let found = routes::find(&graph, place(&graph, from), place(&graph, to), &mut || true);
        // A missing group cannot be on a route, not even at its end.
        let ahead = if world.ok(to) { world.slow_routes(from, to) } else { Vec::new() };
        let back = if world.ok(from) { world.slow_routes(to, from) } else { Vec::new() };
        let slow = if ahead.is_empty() { &back } else { &ahead };
        prop_assert_eq!(found.reversed, ahead.is_empty() && !back.is_empty());
        let shown: Vec<Vec<usize>> = found.routes.iter().map(|route| numbers(&graph, route)).collect();
        prop_assert_eq!(&shown, &slow.iter().take(3).cloned().collect::<Vec<_>>());
        prop_assert_eq!((found.total as usize, found.more_than), (slow.len().min(100), slow.len() > 100));
        let shared: BTreeSet<usize> = (0..world.groups.len())
            .filter(|group| !slow.is_empty() && slow.iter().all(|route| route[1..route.len() - 1].contains(group)))
            .collect();
        prop_assert_eq!(numbers(&graph, &found.shared).into_iter().collect::<BTreeSet<_>>(), shared);
    }

    #[test]
    fn a_view_never_has_too_many_buildings(world in world(160, 320), selected in prop::option::of(0_usize..160), owner in prop::option::of(0..TEAMS)) {
        let graph = world.graph();
        let holds = graph.all_holds();
        let owner = owner.and_then(|number| graph.teams().nth(number)).map(|(ix, _)| ix);
        let contents = graph.contents(owner, None);
        let all: Vec<Ix> = contents.own.iter().chain(&contents.near).copied().collect();
        let selected = selected.map(|number| place(&graph, number % world.groups.len())).filter(|ix| all.contains(ix));
        let view = graph.view(owner, None, selected, &holds);

        prop_assert!(view.buildings.len() <= LIMIT);
        prop_assert!(all.len() <= LIMIT || view.buildings.iter().any(|building| building.part.is_some()));
        let mut inside: Vec<Ix> = view.buildings.iter().flat_map(|building| building.groups.clone()).collect();
        inside.sort_unstable();
        let mut everything = all.clone();
        everything.sort_unstable();
        prop_assert_eq!(inside, everything, "every group is in exactly one building");
        if let Some(selected) = selected {
            let close: BTreeSet<Ix> = graph.neighbours(selected).chain([selected]).filter(|ix| all.contains(ix)).collect();
            let alone = view.buildings.iter().filter(|building| building.part.is_none() && close.contains(&building.groups[0])).count();
            prop_assert_eq!(alone, close.len().min(LIMIT - usize::from(close.len() >= LIMIT)));
        }
        for building in view.buildings.iter().filter(|building| building.part.as_ref().is_some_and(|part| *part != Part::Rest)) {
            let part = building.part.clone().unwrap();
            prop_assert_eq!(part.to_string().parse::<Part>(), Ok(part.clone()));
            let inner = graph.contents(owner, Some(&part));
            prop_assert!(building.groups.iter().all(|ix| inner.own.contains(ix)), "a click opens what the building holds");
        }
        prop_assert_eq!(graph.view(owner, None, selected, &holds).buildings, view.buildings, "the same input gives the same view");
    }
}
