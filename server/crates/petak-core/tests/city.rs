//! What the lines between two teams say.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, TeamInput},
    ids::{AssetId, EdgeId, SourceId, TeamId},
    types::{AssetType, EdgeKind},
};
use uuid::Uuid;

fn id(number: u128) -> AssetId {
    AssetId(Uuid::from_u128(number))
}

/// One asset in the shop, and two in tools. The ones in `pods` have members.
fn graph(edges: &[(u128, EdgeKind, u128)], pods: &[u128]) -> Graph {
    let team = |number: u128, name: &str| TeamInput {
        id: TeamId(Uuid::from_u128(number)),
        name: name.to_owned(),
        channel: None,
        link: None,
        city_slot: None,
    };
    let group = |(number, team): (u128, u128)| GroupInput {
        id: id(number),
        source: SourceId(Uuid::nil()),
        name: format!("asset-{number}"),
        asset_type: AssetType::from_text("service"),
        technology: None,
        namespace: None,
        team: Some(TeamId(Uuid::from_u128(team))),
        members: if pods.contains(&number) { 3 } else { 0 },
        missing_members: 0,
        missing_since: None,
        apps: Vec::new(),
        part_of: None,
        calls_known: false,
        addresses: Vec::new(),
        wanted: petak_core::snapshot::Wanted::Unknown,
    };
    let edge = |(number, (from, kind, to)): (usize, &(u128, EdgeKind, u128))| EdgeInput {
        id: EdgeId(Uuid::from_u128(number as u128 + 1)),
        from: id(*from),
        to: id(*to),
        kind: *kind,
        flows: Vec::new(),
    };
    Graph::build(GraphInput {
        teams: vec![team(1, "Shop"), team(2, "Tools")],
        groups: [(1, 1), (2, 2), (3, 2)].map(group).into(),
        edges: edges.iter().enumerate().map(edge).collect(),
        ..GraphInput::default()
    })
}

/// Every pair is a call from the first to the second.
fn lines(calls: &[(u128, u128)]) -> Vec<(u32, bool)> {
    let edges: Vec<(u128, EdgeKind, u128)> = calls.iter().map(|(from, to)| (*from, EdgeKind::Calls, *to)).collect();
    graph(&edges, &[]).city().lines.iter().map(|line| (line.edges, line.both)).collect()
}

#[test]
fn a_line_knows_when_two_teams_need_each_other() {
    assert_eq!(lines(&[(1, 2), (1, 3)]), [(2, false)]);
    assert_eq!(lines(&[(1, 2), (3, 1)]), [(2, true)]);
    // What happens inside a team is no line.
    assert!(lines(&[(2, 3)]).is_empty());
}

#[test]
fn a_failing_host_takes_the_way_to_what_runs_on_it() {
    // What happens when the second asset, a server of tools, fails.
    let ways = |edges: &[(u128, EdgeKind, u128)], pods: &[u128]| -> Vec<(String, String, u32)> {
        let graph = graph(edges, pods);
        let server = graph.find(id(2)).unwrap();
        let name = |team| graph.team(Option::unwrap(team)).unwrap().name.to_string();
        let crossings = graph.crossings(&[server], &graph.impact_of_all(&[server]));
        crossings.iter().map(|way| (name(way.from), name(way.to), way.distance)).collect()
    };
    let from_tools_to_shop = |distance| [("Tools".to_owned(), "Shop".to_owned(), distance)];
    assert_eq!(ways(&[(1, EdgeKind::RunsOn, 2)], &[]), from_tools_to_shop(0));
    // An asset with pods depends on where those run, and not on a host of its own.
    assert_eq!(ways(&[(1, EdgeKind::RunsOn, 2)], &[1]), []);
    let calls_something_there = [(1, EdgeKind::RunsOn, 2), (1, EdgeKind::Calls, 3), (3, EdgeKind::RunsOn, 2)];
    assert_eq!(ways(&calls_something_there, &[1]), from_tools_to_shop(1));
}
