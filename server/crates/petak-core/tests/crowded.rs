//! What combined buildings are called, and which lines a crowded view draws.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, TeamInput},
    ids::{AssetId, EdgeId, TeamId},
    types::{AssetType, EdgeKind},
    view::{Building, LINES, Line, Part, View, Weight},
};
use uuid::Uuid;

const OWN: Option<u128> = Some(1);
const OTHER: Option<u128> = Some(2);

struct Given {
    kind: &'static str,
    team: Option<u128>,
    app: Option<&'static str>,
    namespace: Option<&'static str>,
}

fn team(number: u128, name: &str) -> TeamInput {
    TeamInput { id: TeamId(Uuid::from_u128(number)), name: name.to_owned(), channel: None, link: None, city_slot: None }
}

/// Every group calls the one after it.
fn graph(groups: &[Given]) -> Graph {
    let id = |number: usize| AssetId(Uuid::from_u128(1000 + number as u128));
    Graph::build(GraphInput {
        sources: Vec::new(),
        teams: vec![team(1, "Platform"), team(2, "Merchant")],
        flows: Vec::new(),
        groups: groups
            .iter()
            .enumerate()
            .map(|(number, group)| GroupInput {
                source: petak_core::ids::SourceId(uuid::Uuid::nil()),
                id: id(number),
                name: format!("group-{number:03}"),
                asset_type: AssetType::from_text(group.kind),
                technology: None,
                namespace: group.namespace.map(str::to_owned),
                team: group.team.map(|team| TeamId(Uuid::from_u128(team))),
                members: 0,
                missing_members: 0,
                missing_since: None,
                apps: Vec::new(),
                part_of: group.app.map(str::to_owned),
                calls_known: false,
                addresses: Vec::new(),
                wanted: petak_core::snapshot::Wanted::Unknown,
            })
            .collect(),
        edges: (1..groups.len())
            .map(|number| EdgeInput {
                id: EdgeId(Uuid::from_u128(5000 + number as u128)),
                from: id(number - 1),
                to: id(number),
                kind: EdgeKind::Calls,
                flows: Vec::new(),
            })
            .collect(),
        hostings: Vec::new(),
    })
}

/// The full and the short name of every combined building.
fn names(graph: &Graph, buildings: &[Building]) -> Vec<(String, String)> {
    let combined = buildings.iter().filter(|building| building.part.is_some());
    combined.map(|building| (graph.part_name(building), graph.part_label(building))).collect()
}

#[test]
fn combined_neighbours_say_what_they_are_and_whose() {
    let given = |number: usize| Given {
        kind: if number.is_multiple_of(2) { "node" } else { "service" },
        team: if number.is_multiple_of(2) { OWN } else { OTHER },
        app: None,
        namespace: None,
    };
    let graph = graph(&(0..60).map(given).collect::<Vec<_>>());
    let platform = graph.teams().find(|(_, team)| &*team.name == "Platform").unwrap().0;
    let view = graph.view(Some(platform), None, None, &[]);
    assert_eq!(names(&graph, &view.buildings), [("30 services in Merchant".to_owned(), "30 in Merchant".to_owned())]);
}

#[test]
fn own_groups_are_combined_by_application_and_then_by_namespace() {
    let mut groups = Vec::new();
    let mut add = |many: usize, kind, app, namespace| {
        groups.extend((0..many).map(|_| Given { kind, team: OWN, app, namespace }));
    };
    add(25, "deployment", Some("shop"), Some("prod"));
    add(1, "database", Some("shop"), Some("prod"));
    add(20, "deployment", None, Some("tools"));
    add(15, "node", None, None);
    add(2, "deployment", None, None);
    let graph = graph(&groups);
    let platform = graph.teams().find(|(_, team)| &*team.name == "Platform").unwrap().0;
    let building = |part: Part, range: std::ops::Range<usize>| Building {
        part: Some(part),
        team: Some(platform),
        groups: graph.groups().map(|(ix, _)| ix).skip(range.start).take(range.len()).collect(),
    };
    let both = |part, range| {
        let one = building(part, range);
        (graph.part_name(&one), graph.part_label(&one))
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    // Several types together are only called groups.
    let source = None;
    let shop = Part::Application { name: "shop".into(), source };
    let tools = Part::Namespace { name: "tools".into(), source };
    assert_eq!(both(shop, 0..26), pair("26 groups in shop", "26 in shop"));
    assert_eq!(both(tools, 26..46), pair("20 deployments in tools", "20 in tools"));
    assert_eq!(both(Part::Loose { source }, 46..61), pair("15 nodes", "15 nodes"));
    assert_eq!(both(Part::Loose { source }, 46..63), pair("17 groups without an app", "17 groups without an app"));
    assert_eq!(both(Part::Rest, 0..63), pair("Everything else", "Everything else"));

    let view = graph.view(Some(platform), None, None, &[]);
    assert!(view.buildings.len() <= 40);
    assert!(names(&graph, &view.buildings).contains(&pair("26 groups in shop", "26 in shop")));
}

/// So many buildings, all connected to each other.
fn all_pairs(buildings: usize, part: Option<Part>) -> View<'static> {
    let pairs = (0..buildings).flat_map(|from| (from + 1..buildings).map(move |to| (from, to)));
    View {
        lines: pairs.map(|(from, to)| Line { from, to, links: Vec::new() }).collect(),
        buildings: vec![Building { part, team: None, groups: Vec::new() }; buildings],
    }
}

fn shown<'a>(view: &'a View<'a>, weight: impl Fn(&Line<'_>) -> Weight) -> Vec<&'a Line<'a>> {
    view.lines.iter().zip(view.drawn(weight)).filter_map(|(line, drawn)| drawn.then_some(line)).collect()
}

#[test]
fn a_view_without_combined_buildings_or_with_few_lines_draws_all_of_them() {
    assert_eq!(shown(&all_pairs(40, None), |_| Weight::default()).len(), 780);
    assert_eq!(shown(&all_pairs(13, Some(Part::Rest)), |_| Weight::default()).len(), 78);
}

#[test]
fn a_crowded_view_draws_the_lines_that_matter_most() {
    let view = all_pairs(40, Some(Part::Rest));
    let selected = 7;
    let weight = |line: &Line<'_>| Weight {
        selected: line.from == selected || line.to == selected,
        affected: line.from < 3 && line.to < 6,
        flow: false,
        // Building 39 only has thin lines, and the thickest of them comes from 38.
        links: if line.to == 39 { line.from } else { 100 + (line.from * 31 + line.to * 17) % 50 },
    };
    let lines = shown(&view, weight);
    assert_eq!(lines.len(), LINES);
    let ends = |building: usize| lines.iter().filter(|line| line.from == building || line.to == building).count();
    assert_eq!(ends(selected), 39, "every line of the selected asset");
    assert!((0..40).all(|building| ends(building) > 0), "no building looks lonely");
    let affected = view.lines.iter().filter(|line| weight(line).affected).count();
    assert_eq!(lines.iter().filter(|line| weight(line).affected).count(), affected, "every line of the failure");

    let quiet = |line: &Line<'_>| Weight { selected: false, affected: false, ..weight(line) };
    let lines = shown(&view, quiet);
    assert_eq!(lines.len(), LINES);
    assert!(lines.iter().any(|line| (line.from, line.to) == (38, 39)), "the strongest line of a building stays");
    assert_eq!(lines.iter().filter(|line| line.to == 39).count(), 1);
}
