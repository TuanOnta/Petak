//! The demo company as a graph.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

use std::{collections::HashMap, fs, path::Path};

use petak_core::{
    graph::{EdgeInput, FlowInput, Graph, GraphInput, GroupInput, Ix, TeamInput},
    ids::{AssetId, EdgeId, FlowId, TeamId},
    types::{AssetType, EdgeKind},
};
use serde_json::Value;
use uuid::Uuid;

pub struct Demo {
    pub graph: Graph,
    pub expected: Value,
    teams: HashMap<String, TeamId>,
}

fn read(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/demo").join(name);
    serde_json::from_str(&fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

pub fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_else(|| panic!("no {key}")).to_owned()
}

pub fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

pub fn strings(value: &Value) -> Vec<String> {
    value.as_array().expect("a list").iter().map(|item| item.as_str().expect("text").to_owned()).collect()
}

impl Demo {
    pub fn load() -> Self {
        let world = read("world.json");
        let id = |kind: u128, number: usize| Uuid::from_u128(kind << 64 | number as u128);
        let teams: HashMap<String, TeamId> = list(&world, "teams")
            .iter()
            .enumerate()
            .map(|(number, team)| (text(team, "id"), TeamId(id(1, number))))
            .collect();
        let groups: HashMap<String, AssetId> = list(&world, "groups")
            .iter()
            .enumerate()
            .map(|(number, group)| (text(group, "name"), AssetId(id(2, number))))
            .collect();
        let flows: HashMap<&str, FlowId> = ["Checkout", "Payment", "Refund", "Search"]
            .into_iter()
            .zip(0..)
            .map(|(name, at)| (name, FlowId(id(3, at))))
            .collect();
        let graph = Graph::build(GraphInput {
            sources: Vec::new(),
            teams: list(&world, "teams")
                .iter()
                .map(|team| TeamInput {
                    id: teams[&text(team, "id")],
                    name: text(team, "name"),
                    channel: None,
                    link: None,
                    city_slot: team.get("citySlot").and_then(Value::as_u64).map(|slot| slot as u32),
                })
                .collect(),
            flows: flows.iter().map(|(name, id)| FlowInput { id: *id, name: (*name).to_owned(), color: 0 }).collect(),
            groups: list(&world, "groups")
                .iter()
                .map(|group| GroupInput {
                    source: petak_core::ids::SourceId(uuid::Uuid::nil()),
                    id: groups[&text(group, "name")],
                    name: text(group, "name"),
                    asset_type: AssetType::from_text(&text(group, "type")),
                    technology: None,
                    namespace: None,
                    team: group.get("team").and_then(Value::as_str).map(|team| teams[team]),
                    members: match group.get("members").and_then(Value::as_u64).expect("members") {
                        1 => 0,
                        members => members as u32,
                    },
                    missing_members: 0,
                    missing_since: None,
                    apps: Vec::new(),
                    part_of: None,
                    calls_known: false,
                    addresses: Vec::new(),
                    wanted: petak_core::snapshot::Wanted::Unknown,
                })
                .collect(),
            edges: list(&world, "edges")
                .iter()
                .enumerate()
                .map(|(number, edge)| EdgeInput {
                    id: EdgeId(id(4, number)),
                    from: groups[&text(edge, "from")],
                    to: groups[&text(edge, "to")],
                    kind: EdgeKind::from_id(&text(edge, "kind")).expect("a kind"),
                    flows: list(edge, "flows")
                        .iter()
                        .filter_map(Value::as_str)
                        .filter_map(|flow| flows.get(flow).copied())
                        .collect(),
                })
                .collect(),
            hostings: Vec::new(),
        });
        Self { graph, expected: read("expected.json"), teams }
    }

    pub fn at(&self, name: &str) -> Ix {
        self.graph.groups().find(|(_, group)| &*group.name == name).unwrap_or_else(|| panic!("no {name}")).0
    }

    pub fn name(&self, ix: Ix) -> String {
        self.graph.group(ix).expect("a group").name.to_string()
    }

    pub fn names(&self, all: &[Ix]) -> Vec<String> {
        all.iter().map(|ix| self.name(*ix)).collect()
    }

    /// The short name that the fixture uses for a team.
    pub fn team_key(&self, id: TeamId) -> &str {
        self.teams.iter().find(|(_, other)| **other == id).expect("a team").0
    }
}
