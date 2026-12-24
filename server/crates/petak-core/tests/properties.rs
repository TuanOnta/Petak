//! Random graphs, checked against slow versions that are easy to read.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeSet, HashMap};

use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, HostingInput, Ix, TeamInput},
    ids::{AssetId, EdgeId, TeamId},
    impact::{Holds, Start},
    paste, routes,
    text::search_form,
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

fn edge(number: usize) -> EdgeId {
    EdgeId(Uuid::from_u128(number as u128))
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
            sources: Vec::new(),
            teams: (0..TEAMS)
                .map(|number| TeamInput {
                    id: team(number),
                    name: format!("team {number}"),
                    channel: None,
                    link: None,
                    city_slot: None,
                })
                .collect(),
            flows: Vec::new(),
            groups: self
                .groups
                .iter()
                .enumerate()
                .map(|(number, (members, owner, missing))| GroupInput {
                    source: petak_core::ids::SourceId(uuid::Uuid::nil()),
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
                    calls_known: false,
                    addresses: Vec::new(),
                    wanted: petak_core::snapshot::Wanted::Unknown,
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .enumerate()
                .map(|(number, (from, to, kind))| EdgeInput {
                    id: edge(number),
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
    fn slow_impact(&self, starts: &BTreeSet<usize>) -> BTreeSet<usize> {
        let mut down = starts.clone();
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
                return down.difference(starts).copied().collect();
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

/// What people paste: names, addresses, kinds, and what stands between them, in any order.
fn pasted() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        4 => prop::sample::select(vec![
            "payment", "payment-7d9f8b6c5d-x2x9k", "pg-0", "shop", "pod", "node", "svc", "cluster", "local", "namespace",
            "10.0.3.17", "2001:db8::17", "shop.example", "*.apps.example", "https", "ghost", "0", "é", "\u{1f600}",
        ]).prop_map(str::to_owned),
        3 => prop::sample::select(vec!["/", ".", ":", "://", "@", "=", "\"", " ", "-", "[", "]", ",", "?", "\n"])
            .prop_map(str::to_owned),
        1 => any::<String>(),
    ];
    prop::collection::vec(piece, 0..30).prop_map(|pieces| pieces.concat())
}

/// Everything that a graph says about its connections.
fn connections(graph: &Graph) -> Vec<String> {
    let links = graph.links().iter().map(|link| {
        let edges: Vec<String> = link.edges.iter().map(|edge| format!("{:?} {}", edge.kind, edge.id)).collect();
        format!("{:?} {:?} {edges:?}", link.from, link.to)
    });
    let around = graph.groups().map(|(ix, _)| {
        let needs: Vec<Ix> = graph.needs(ix).map(|link| link.to).collect();
        let needed_by: Vec<Ix> = graph.needed_by(ix).map(|link| link.from).collect();
        format!("{ix:?} {needs:?} {needed_by:?} {:?}", graph.impact(Start::Group(ix)))
    });
    links.chain(around).collect()
}

proptest! {
    /// Adding and removing connections in a graph gives the same as building it again.
    #[test]
    fn a_patched_graph_is_no_different(world in world(9, 24), cut in 0_usize..24, gone in prop::collection::vec(0_usize..24, 0..5)) {
        let cut = cut.min(world.edges.len());
        let mut before = world.clone();
        let later = before.edges.split_off(cut);
        let input = |(number, (from, to, kind)): (usize, &(usize, usize, EdgeKind))| EdgeInput {
            id: edge(number),
            from: asset(*from),
            to: asset(*to),
            kind: *kind,
            flows: Vec::new(),
        };
        let added: Vec<EdgeInput> = (cut..).zip(&later).map(input).collect();
        let patched = before.graph().with_edges(&added, &[]);
        prop_assert_eq!(connections(&patched), connections(&world.graph()));

        let removed: Vec<EdgeId> = gone.iter().map(|number| edge(*number)).collect();
        let less = patched.with_edges(&[], &removed);
        let left: Vec<EdgeInput> =
            world.edges.iter().enumerate().filter(|(number, _)| !gone.contains(number)).map(input).collect();
        let none = World { edges: Vec::new(), ..world.clone() };
        prop_assert_eq!(connections(&less), connections(&none.graph().with_edges(&left, &[])));
    }

    #[test]
    fn any_text_can_be_pasted(text in pasted(), world in world(8, 10)) {
        let graph = world.graph();
        let forms: Vec<(Ix, String)> = graph.groups().map(|(ix, group)| (ix, search_form(&group.name))).collect();
        let names = || forms.iter().map(|(ix, form)| (*ix, form.as_str()));
        let read = paste::read(&text);
        prop_assert!(read.mentions.iter().map(Vec::len).sum::<usize>() <= 60);
        prop_assert!(read.mentions.iter().flatten().all(|meant| !meant.name.trim().is_empty()));
        let named = paste::named(&graph, names(), &text);
        let unique: BTreeSet<Ix> = named.groups.iter().copied().collect();
        prop_assert_eq!(unique.len(), named.groups.len());
        prop_assert!(named.only.is_none_or(|only| named.groups.first() == Some(&only)));
        prop_assert!(paste::addressed(&graph, &text).groups.len() <= graph.len());
        prop_assert!(paste::similar(names(), &text, 5).len() <= 5);
        // Nobody finds a name in what is left of a text without it.
        for ix in named.groups {
            let name = search_form(&graph.group(ix).unwrap().name);
            prop_assert!(read.mentions.iter().flatten().any(|meant| meant.name == name));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    #[test]
    fn impact_is_what_the_rules_say(world in world(14, 30), start in 0_usize..14) {
        let start = start % world.groups.len();
        let graph = world.graph();
        let impact = graph.impact(Start::Group(place(&graph, start)));
        let found: Vec<Ix> = impact.groups.iter().map(|affected| affected.group).collect();
        let slow = world.slow_impact(&[start].into());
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

    /// Together, two failures can take down more than each of them alone: a group on two hosts survives one of them.
    #[test]
    fn several_failures_at_once_follow_the_same_rules(world in world(14, 30), starts in prop::collection::btree_set(0_usize..14, 1..5)) {
        let starts: BTreeSet<usize> = starts.into_iter().map(|start| start % world.groups.len()).collect();
        let graph = world.graph();
        let places: Vec<Ix> = starts.iter().map(|start| place(&graph, *start)).collect();
        let impact = graph.impact_of_all(&places);
        let found: BTreeSet<usize> = impact.groups.iter().map(|one| numbers(&graph, &[one.group])[0]).collect();
        let slow = world.slow_impact(&starts);
        prop_assert_eq!(&found, &slow);
        prop_assert_eq!(impact.groups.len(), slow.len(), "nothing is there twice");
        prop_assert_eq!(impact.teams.iter().map(|team| team.assets).sum::<u64>(), impact.asset_count);
        for start in &starts {
            let alone = world.slow_impact(&[*start].into());
            prop_assert!(alone.iter().all(|group| slow.contains(group) || starts.contains(group)), "less than one alone");
        }
        if let [only] = places[..] {
            prop_assert_eq!(impact, graph.impact(Start::Group(only)));
        }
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
