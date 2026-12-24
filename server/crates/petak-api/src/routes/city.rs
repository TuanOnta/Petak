//! All teams on one map.

use axum::{Json, extract::State};
use petak_core::{
    city::{District, Place},
    graph::Graph,
    ids::FlowId,
};
use petak_store::Pulse;
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    app::App,
    auth::Viewer,
    dto::{FlowRef, NO_OWNER, TeamRef, flow_ref, team_ref},
    error::Answer,
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CityBuilding {
    #[serde(rename = "type")]
    pub type_id: String,
    pub type_name: String,
    pub assets: u64,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DistrictKind {
    Team,
    /// Several small teams together. It opens the list of teams.
    Others,
    /// Everything without an owner.
    Nobody,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CityDistrict {
    /// The ID of the team, or `others` or `nobody`.
    pub id: String,
    pub kind: DistrictKind,
    pub name: String,
    pub team: Option<TeamRef>,
    /// Its fixed place in the city.
    pub slot: u32,
    pub assets: u64,
    pub groups: u32,
    /// How many teams share this district.
    pub teams: u32,
    /// The types with the most assets, at most four.
    pub buildings: Vec<CityBuilding>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CityLine {
    /// The IDs of two districts. `from` needs `to`.
    pub from: String,
    pub to: String,
    /// `to` needs `from` as well.
    pub both: bool,
    /// `None` until someone has made a flow.
    #[schema(value_type = Option<String>)]
    pub flow_id: Option<FlowId>,
    pub edges: u32,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CityMap {
    pub assets: u64,
    pub teams: u32,
    pub districts: Vec<CityDistrict>,
    pub lines: Vec<CityLine>,
    pub flows: Vec<FlowRef>,
    /// Software of which nobody has said what it calls. A city without that has hardly any lines.
    pub unknown_calls: u32,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

fn id(graph: &Graph, place: Place) -> String {
    match place {
        Place::Team(team) => graph.team(team).map(|team| team.id.to_string()).unwrap_or_default(),
        Place::Others => "others".to_owned(),
        Place::Nobody => "nobody".to_owned(),
    }
}

fn district(graph: &Graph, district: District) -> CityDistrict {
    let (kind, team) = match district.place {
        Place::Team(team) => (DistrictKind::Team, team_ref(graph, Some(team))),
        Place::Others => (DistrictKind::Others, None),
        Place::Nobody => (DistrictKind::Nobody, None),
    };
    let name = match kind {
        DistrictKind::Team => team.as_ref().map(|team| team.name.clone()).unwrap_or_default(),
        DistrictKind::Others => "Other teams".to_owned(),
        DistrictKind::Nobody => NO_OWNER.to_owned(),
    };
    CityDistrict {
        id: id(graph, district.place),
        kind,
        name,
        team,
        slot: district.slot,
        assets: district.assets,
        groups: district.groups,
        teams: district.teams,
        buildings: district
            .types
            .into_iter()
            .map(|(asset_type, assets)| CityBuilding {
                type_id: asset_type.id().to_owned(),
                type_name: asset_type.name().to_owned(),
                assets,
            })
            .collect(),
    }
}

/// The city of a graph, ready to draw.
pub fn map(graph: &Graph, pulse: Pulse) -> CityMap {
    let city = graph.city();
    CityMap {
        assets: city.assets,
        teams: city.teams,
        lines: city
            .lines
            .iter()
            .map(|line| CityLine {
                from: id(graph, line.from),
                to: id(graph, line.to),
                both: line.both,
                flow_id: line.flow.and_then(|flow| graph.flow(flow)).map(|flow| flow.id),
                edges: line.edges,
            })
            .collect(),
        districts: city.districts.into_iter().map(|one| district(graph, one)).collect(),
        flows: graph.flows().map(|(_, flow)| flow_ref(flow)).collect(),
        unknown_calls: graph.undescribed().count() as u32,
        graph_version: pulse.version,
        synced_at: pulse.synced_at,
    }
}

/// The city: every team, what it runs, and who depends on whom
#[utoipa::path(get, path = "/api/city", tag = "Map", responses((status = 200, body = CityMap)))]
pub async fn city(_: Viewer, State(app): State<App>) -> Answer<CityMap> {
    let copy = app.copy();
    Ok(Json(map(&copy.graph, copy.pulse)))
}
