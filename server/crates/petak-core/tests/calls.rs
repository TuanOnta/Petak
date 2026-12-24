//! For which software nobody knows what it calls, and what it may be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::hash::{DefaultHasher, Hash, Hasher};

use petak_core::{
    calls::CallSuggester,
    graph::{EdgeInput, Graph, GraphInput, GroupInput, Ix},
    ids::{AssetId, EdgeId, SourceId},
    types::{AssetType, EdgeKind, Technology},
};
use uuid::Uuid;

fn group(place: &str, name: &str, kind: &str, technology: Option<Technology>) -> GroupInput {
    let mut hasher = DefaultHasher::new();
    (place, name, kind).hash(&mut hasher);
    GroupInput {
        id: AssetId(Uuid::from_u64_pair(1, hasher.finish())),
        source: SourceId(Uuid::nil()),
        name: name.to_owned(),
        asset_type: AssetType::from_text(kind),
        technology,
        namespace: Some(place.to_owned()),
        team: None,
        members: 2,
        missing_members: 0,
        missing_since: None,
        apps: Vec::new(),
        part_of: None,
        calls_known: false,
        addresses: Vec::new(),
        wanted: petak_core::snapshot::Wanted::Unknown,
    }
}

const SERVICE: &str = "kubernetes-service";

/// A shop with one database of its own name, one shared cache, and two pieces of software.
fn shop() -> (Vec<GroupInput>, Vec<EdgeInput>) {
    let groups = vec![
        group("shop", "checkout", "deployment", None),
        group("shop", "worker", "deployment", Some(Technology::Nodejs)),
        group("shop", "checkout-postgresql", "statefulset", Some(Technology::Postgresql)),
        group("shop", "checkout-postgresql", SERVICE, None),
        group("shop", "checkout-postgresql-headless", SERVICE, None),
        group("shop", "redis", "statefulset", Some(Technology::Redis)),
        group("tools", "report", "cronjob", None),
        // It is named after checkout too, but a volume is not called.
        group("shop", "data-checkout-0", "persistent-volume-claim", None),
    ];
    let calls = |(number, (from, to)): (usize, (usize, usize))| EdgeInput {
        id: EdgeId(Uuid::from_u128(number as u128 + 1)),
        from: groups[from].id,
        to: groups[to].id,
        kind: EdgeKind::Calls,
        flows: Vec::new(),
    };
    let edges = [(3, 2), (4, 2)].into_iter().enumerate().map(calls).collect();
    (groups, edges)
}

fn build((groups, edges): (Vec<GroupInput>, Vec<EdgeInput>)) -> Graph {
    Graph::build(GraphInput { groups, edges, ..GraphInput::default() })
}

fn at(graph: &Graph, name: &str) -> Ix {
    graph.groups().find(|(_, group)| &*group.name == name).unwrap().0
}

fn clues(graph: &Graph, name: &str) -> Vec<String> {
    let suggester = CallSuggester::new(graph);
    let found = suggester.suggest(at(graph, name));
    let show = |ix: Ix| graph.group(ix).map(|group| format!("{} {}", group.asset_type.id(), group.name)).unwrap();
    found.into_iter().map(|clue| format!("{}: {}", show(clue.to), clue.reason)).collect()
}

fn unknown(graph: &Graph) -> Vec<String> {
    graph.undescribed().map(|ix| graph.group(ix).unwrap().name.to_string()).collect()
}

#[test]
fn a_data_store_near_by_is_a_clue() {
    let graph = build(shop());
    // The Service is what software talks to, and not the one that the database keeps for itself.
    assert_eq!(
        clues(&graph, "checkout"),
        ["kubernetes-service checkout-postgresql: Named after checkout", "statefulset redis: The only Redis in shop"]
    );
    // The database is the only one here too, but by its name it belongs to checkout.
    assert_eq!(clues(&graph, "worker"), ["statefulset redis: The only Redis in shop"]);
    assert!(clues(&graph, "report").is_empty(), "another namespace says nothing");
}

#[test]
fn two_of_a_kind_or_a_crowd_are_no_clue() {
    let (mut groups, edges) = shop();
    let mut crowd = groups.clone();
    groups.push(group("shop", "sessions", "statefulset", Some(Technology::Redis)));
    assert!(clues(&build((groups, edges.clone())), "worker").is_empty());
    crowd.extend((0..12).map(|number| group("shop", &format!("app{number}"), "deployment", None)));
    let graph = build((crowd, edges));
    assert!(clues(&graph, "worker").is_empty());
    assert_eq!(clues(&graph, "checkout"), ["kubernetes-service checkout-postgresql: Named after checkout"]);
}

#[test]
fn a_person_or_a_connection_ends_the_question() {
    let (mut groups, mut edges) = shop();
    assert_eq!(unknown(&build((groups.clone(), edges.clone()))), ["checkout", "report", "worker"]);
    // Somebody said that it calls nothing.
    groups[6].calls_known = true;
    edges.push(EdgeInput {
        id: EdgeId(Uuid::from_u128(99)),
        from: groups[0].id,
        to: groups[3].id,
        kind: EdgeKind::Calls,
        flows: Vec::new(),
    });
    assert_eq!(unknown(&build((groups, edges))), ["worker"]);
}

#[test]
fn the_demo_company_has_one_gap() {
    let demo = common::Demo::load();
    assert_eq!((demo.graph.software().count(), unknown(&demo.graph)), (15, vec!["push".to_owned()]));
}
