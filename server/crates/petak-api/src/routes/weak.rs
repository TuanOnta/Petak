//! Where a single failure hurts most.

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
};
use petak_core::{
    graph::{Graph, Group},
    impact::Walker,
    text,
    weak::{Reason, WeakSpot},
};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    app::App,
    auth::Viewer,
    dto::{GroupRef, Page, TeamQuery, ViewRef, chosen_team, group_ref, page, page_size, view_ref},
    error::{Answer, ErrorBody},
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WeakSpotItem {
    pub group: GroupRef,
    /// Why one failure is enough, such as "There is only one" or "All 4 pods run on node-03".
    pub reason: String,
    /// The host that all of its members share.
    pub host: Option<GroupRef>,
    pub holds_assets: u64,
    pub holds_groups: u32,
    pub view: ViewRef,
}

pub fn reason(graph: &Graph, spot: &WeakSpot) -> String {
    match spot.reason {
        Reason::Alone => "There is only one".to_owned(),
        Reason::SameHost(host) => {
            let (members, many) =
                graph.group(spot.group).map_or((0, "assets"), |group| (group.members, group.asset_type.unit().1));
            let host = graph.group(host).map_or("one host", |host| &host.name);
            format!("All {} {many} run on {host}", text::thousands(u64::from(members)))
        }
    }
}

/// Groups that one failure takes down although others rely on them, the ones that hold up the most first
#[utoipa::path(get, path = "/api/weak-spots", tag = "Map", params(TeamQuery),
    responses((status = 200, body = Page<WeakSpotItem>), (status = 404, body = ErrorBody)))]
pub async fn list(
    _: Viewer,
    State(app): State<App>,
    query: Result<Query<TeamQuery>, QueryRejection>,
) -> Answer<Page<WeakSpotItem>> {
    let Query(query) = query?;
    let copy = app.copy();
    let graph = &copy.graph;
    let team = chosen_team(graph, query.team.as_deref())?;
    let spots: Vec<(WeakSpot, &Group)> = graph
        .weak_spots(copy.holds())
        .into_iter()
        .filter_map(|spot| Some((spot, graph.group(spot.group)?)))
        .filter(|(_, group)| team.is_none_or(|team| group.team == team))
        .collect();
    let mut walker = Walker::new(graph);
    let show = |(spot, group): (WeakSpot, &Group)| WeakSpotItem {
        group: group_ref(graph, group),
        reason: reason(graph, &spot),
        host: match spot.reason {
            Reason::Alone => None,
            Reason::SameHost(host) => graph.group(host).map(|host| group_ref(graph, host)),
        },
        holds_assets: spot.holds.assets,
        holds_groups: spot.holds.groups,
        view: view_ref(graph, graph.choose_view_with(&mut walker, spot.group).open),
    };
    Ok(Json(page(spots, query.cursor.as_deref(), page_size(query.limit), copy.pulse.into(), show)))
}
