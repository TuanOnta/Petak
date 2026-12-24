//! What several failures do together, to plan a maintenance.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Query, rejection::QueryRejection},
};
use petak_core::{
    graph::Ix,
    ids::{AssetId, FlowId},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{Copy, Seen},
    auth::Viewer,
    dto::{GroupRef, group_ref, group_refs},
    error::{Answer, ApiError, ErrorBody},
    routes::{
        assets::{AffectedGroup, MOST_AFFECTED, gone},
        views::{CallTeam, Partly, call_teams, district_id, partly},
    },
};

/// Nobody plans to take down more than this at once, and an address must not get too long.
const MOST: usize = 50;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TogetherQuery {
    /// The IDs of everything that fails, separated by commas. At most 50.
    pub assets: String,
}

/// How far the failure reaches into one district of the city.
#[derive(Debug, Serialize, ToSchema)]
pub struct HitDistrict {
    /// The ID of the team, or `nobody`.
    pub id: String,
    /// Steps from the nearest failure.
    pub distance: u32,
    /// How many of its assets are affected.
    pub assets: u64,
    /// The types of everything that is affected in it.
    pub types: Vec<String>,
}

/// The failure goes from one district to another.
#[derive(Debug, Serialize, ToSchema)]
pub struct Crossing {
    /// The ID of the team that it comes from, or `nobody`.
    pub from: String,
    pub to: String,
    /// Steps from the nearest failure to where it leaves `from`.
    pub distance: u32,
    /// The flows it follows. Empty when no flow uses these connections.
    #[schema(value_type = Vec<String>)]
    pub flows: Vec<FlowId>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Together {
    /// What fails.
    pub assets: Vec<GroupRef>,
    pub asset_count: u64,
    pub group_count: u32,
    /// Nearest first. At most 2,000, but the counts are always complete.
    pub groups: Vec<AffectedGroup>,
    /// The teams to tell, nearest first.
    pub teams: Vec<CallTeam>,
    pub districts: Vec<HitDistrict>,
    /// How it spreads from district to district, nearest first.
    pub crossings: Vec<Crossing>,
    /// Groups that lose some members but are not affected.
    pub partly_hosted: Vec<Partly>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// The IDs in such a list, as far as they are any.
pub fn named(assets: &str) -> Vec<AssetId> {
    assets.split(',').filter_map(|id| id.trim().parse().ok()).collect()
}

/// The groups that a list of IDs names, each one once.
pub fn starts(copy: &Copy, assets: &str) -> Result<Vec<Ix>, ApiError> {
    let bad = || ApiError::bad_input("bad_assets", format!("Name between 1 and {MOST} assets by their ID."));
    let ids = assets.split(',').map(|id| id.trim().parse()).collect::<Result<Vec<AssetId>, _>>();
    let ids = ids.ok().filter(|ids| ids.len() <= MOST).ok_or_else(bad)?;
    let mut starts = Vec::with_capacity(ids.len());
    for id in ids {
        let start = copy.find(id).ok_or_else(gone)?;
        if !starts.contains(&start) {
            starts.push(start);
        }
    }
    Ok(starts)
}

/// What is affected when several assets fail at the same time
#[utoipa::path(get, path = "/api/impact", tag = "Map", params(TogetherQuery),
    responses((status = 200, body = Together), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn together(_: Viewer, seen: Seen, query: Result<Query<TogetherQuery>, QueryRejection>) -> Answer<Together> {
    let Query(query) = query?;
    let copy = seen.with(&named(&query.assets))?;
    let graph = &copy.graph;
    let starts = starts(&copy, &query.assets)?;
    let impact = graph.impact_of_all(&starts);
    let teams = call_teams(graph, &impact);
    let crossings = graph.crossings(&starts, &impact).into_iter().map(|crossing| Crossing {
        from: district_id(graph, crossing.from),
        to: district_id(graph, crossing.to),
        distance: crossing.distance,
        flows: crossing.flows.iter().filter_map(|flow| Some(graph.flow(*flow)?.id)).collect(),
    });
    let districts = impact.teams.iter().map(|hit| {
        let types: BTreeSet<&str> =
            hit.groups.iter().filter_map(|ix| graph.group(*ix)).map(|group| group.asset_type.id()).collect();
        HitDistrict {
            id: district_id(graph, hit.team),
            distance: hit.distance,
            assets: hit.assets,
            types: types.into_iter().map(str::to_owned).collect(),
        }
    });
    Ok(Json(Together {
        assets: group_refs(graph, &starts),
        asset_count: impact.asset_count,
        group_count: impact.groups.len() as u32,
        groups: impact
            .groups
            .iter()
            .take(MOST_AFFECTED)
            .filter_map(|one| {
                Some(AffectedGroup { group: group_ref(graph, graph.group(one.group)?), distance: one.distance })
            })
            .collect(),
        districts: districts.collect(),
        crossings: crossings.collect(),
        partly_hosted: partly(graph, &impact),
        teams,
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}
