//! What the lines between two teams say.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, TeamInput},
    ids::{AssetId, EdgeId, SourceId, TeamId},
    types::{AssetType, EdgeKind},
};
use uuid::Uuid;

/// One asset in the shop, and two in tools. Every pair is a call from the first to the second.
fn lines(calls: &[(u128, u128)]) -> Vec<(u32, bool)> {
    let team = |number: u128, name: &str| TeamInput {
        id: TeamId(Uuid::from_u128(number)),
        name: name.to_owned(),
        channel: None,
        link: None,
        city_slot: None,
    };
    let group = |(number, team): (u128, u128)| GroupInput {
        id: AssetId(Uuid::from_u128(number)),
        source: SourceId(Uuid::nil()),
        name: format!("asset-{number}"),
        asset_type: AssetType::from_text("service"),
        technology: None,
        namespace: None,
        team: Some(TeamId(Uuid::from_u128(team))),
        members: 0,
        missing_members: 0,
        missing_since: None,
        apps: Vec::new(),
        part_of: None,
        calls_known: false,
        addresses: Vec::new(),
        wanted: petak_core::snapshot::Wanted::Unknown,
    };
    let edge = |(number, (from, to)): (usize, &(u128, u128))| EdgeInput {
        id: EdgeId(Uuid::from_u128(number as u128 + 1)),
        from: AssetId(Uuid::from_u128(*from)),
        to: AssetId(Uuid::from_u128(*to)),
        kind: EdgeKind::Calls,
        flows: Vec::new(),
    };
    let graph = Graph::build(GraphInput {
        teams: vec![team(1, "Shop"), team(2, "Tools")],
        groups: [(1, 1), (2, 2), (3, 2)].map(group).into(),
        edges: calls.iter().enumerate().map(edge).collect(),
        ..GraphInput::default()
    });
    graph.city().lines.iter().map(|line| (line.edges, line.both)).collect()
}

#[test]
fn a_line_knows_when_two_teams_need_each_other() {
    assert_eq!(lines(&[(1, 2), (1, 3)]), [(2, false)]);
    assert_eq!(lines(&[(1, 2), (3, 1)]), [(2, true)]);
    // What happens inside a team is no line.
    assert!(lines(&[(2, 3)]).is_empty());
}
