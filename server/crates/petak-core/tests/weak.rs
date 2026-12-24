//! Which groups a single failure takes down.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Demo;
use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, HostingInput},
    ids::{AssetId, EdgeId, SourceId},
    types::{AssetType, EdgeKind},
    weak::Reason,
};
use time::OffsetDateTime;
use uuid::Uuid;

fn id(name: &str) -> AssetId {
    AssetId(Uuid::from_u128(name.bytes().fold(7, |sum, byte| sum * 257 + u128::from(byte))))
}

fn group(name: &str, kind: &str, members: u32) -> GroupInput {
    GroupInput {
        id: id(name),
        source: SourceId(Uuid::nil()),
        name: name.to_owned(),
        asset_type: AssetType::from_text(kind),
        technology: None,
        namespace: None,
        team: None,
        members,
        missing_members: 0,
        missing_since: None,
        apps: Vec::new(),
        part_of: None,
        calls_known: false,
        addresses: Vec::new(),
        wanted: petak_core::snapshot::Wanted::Unknown,
    }
}

/// `web` calls every other group, so each of them holds something up.
fn graph(mut groups: Vec<GroupInput>, hostings: &[(&str, &[&str], u32)]) -> Graph {
    let edges = (1..).zip(&groups).map(|(number, group)| EdgeInput {
        id: EdgeId(Uuid::from_u128(number)),
        from: id("web"),
        to: group.id,
        kind: EdgeKind::Calls,
        flows: Vec::new(),
    });
    let edges = edges.collect();
    groups.push(group("web", "deployment", 3));
    let hostings = hostings
        .iter()
        .map(|(group, hosts, members)| HostingInput {
            group: id(group),
            hosts: hosts.iter().map(|host| id(host)).collect(),
            members: *members,
        })
        .collect();
    Graph::build(GraphInput { groups, edges, hostings, ..GraphInput::default() })
}

fn spots(graph: &Graph) -> Vec<(String, Option<String>)> {
    let name = |ix| graph.group(ix).unwrap().name.to_string();
    let found = graph.weak_spots(&graph.all_holds());
    found
        .into_iter()
        .map(|spot| {
            let host = match spot.reason {
                Reason::Alone => None,
                Reason::SameHost(host) => Some(name(host)),
            };
            (name(spot.group), host)
        })
        .collect()
}

#[test]
fn one_of_its_kind_is_a_weak_spot() {
    let graph = graph(
        vec![
            group("one pod", "deployment", 1),
            group("two pods", "deployment", 2),
            group("old server", "server", 0),
            group("loose pod", "pod", 0),
            // These say nothing about how many there are.
            group("scaled down", "deployment", 0),
            group("claim", "persistent-volume-claim", 0),
            group("rules", "ingress", 0),
            group("strange", "Quantum Toaster", 0),
            group("node", "kubernetes-node", 0),
        ],
        &[],
    );
    let names: Vec<String> = spots(&graph).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["loose pod", "old server", "one pod"]);
}

#[test]
fn many_on_one_host_are_a_weak_spot() {
    let graph = graph(
        vec![
            group("together", "deployment", 4),
            group("apart", "deployment", 4),
            group("half known", "deployment", 4),
            group("n1", "kubernetes-node", 0),
            group("n2", "kubernetes-node", 0),
        ],
        &[
            ("together", &["n1"], 4),
            ("apart", &["n1"], 3),
            ("apart", &["n2"], 1),
            // One pod waits for a place, so nobody knows yet where it will run.
            ("half known", &["n2"], 3),
        ],
    );
    assert_eq!(spots(&graph), [("together".to_owned(), Some("n1".to_owned()))]);
}

#[test]
fn what_nobody_relies_on_and_what_is_gone_is_left_out() {
    let mut gone = group("gone", "server", 0);
    gone.missing_since = Some(OffsetDateTime::UNIX_EPOCH);
    let mut all = GraphInput { groups: vec![gone, group("alone", "server", 0)], ..GraphInput::default() };
    all.groups.push(group("web", "deployment", 1));
    assert_eq!(spots(&Graph::build(all)), []);
}

#[test]
fn the_ones_that_hold_up_the_most_come_first() {
    let demo = Demo::load();
    let names: Vec<String> =
        demo.graph.weak_spots(&demo.graph.all_holds()).iter().map(|spot| demo.name(spot.group)).collect();
    assert_eq!(names[..2], ["legacy-report-vm", "legacy-fraud-vm"]);
    assert!(names.contains(&"legacy-batch-vm".to_owned()));
}
