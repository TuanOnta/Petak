//! What complete syncs did not find any more. It stays on the map until an admin takes it away.

use std::cmp::Reverse;

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
};
use petak_core::{
    graph::{Graph, Group},
    impact::Walker,
    text,
};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::{Admin, Viewer},
    dto::{GroupRef, ListQuery, ViewRef, group_ref, page, page_size, view_ref},
    error::Answer,
};

/// After so long, something is hardly ever gone by mistake.
const LONG: Duration = Duration::days(7);

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingItem {
    pub group: GroupRef,
    /// The name of its source.
    pub source: String,
    pub view: ViewRef,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingList {
    /// The ones that vanished last come first.
    pub items: Vec<MissingItem>,
    pub next: Option<String>,
    pub total: u64,
    /// How many have been gone for more than 7 days.
    pub long: u64,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// Everything that a source does not have any more
#[utoipa::path(get, path = "/api/missing", tag = "Assets", params(ListQuery), responses((status = 200, body = MissingList)))]
pub async fn list(
    _: Viewer,
    State(app): State<App>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Answer<MissingList> {
    let Query(query) = query?;
    let copy = app.copy();
    let graph: &Graph = &copy.graph;
    let words = text::search_words(&query.q);
    let mut gone: Vec<(Reverse<OffsetDateTime>, _, &Group)> = graph
        .groups()
        .filter(|(ix, _)| copy.fits(*ix, &words))
        .filter_map(|(ix, group)| Some((Reverse(group.missing_since?), ix, group)))
        .collect();
    gone.sort_unstable_by_key(|(since, ix, _)| (*since, *ix));
    let long = gone.iter().filter(|(Reverse(since), ..)| *since < now() - LONG).count() as u64;
    let mut walker = Walker::new(graph);
    let shown =
        page(gone, query.cursor.as_deref(), page_size(query.limit), copy.pulse.into(), |(_, ix, group)| MissingItem {
            group: group_ref(graph, group),
            source: graph.source(group.source).map(|source| source.name.to_string()).unwrap_or_default(),
            view: view_ref(graph, graph.choose_view_with(&mut walker, ix).open),
        });
    Ok(Json(MissingList {
        items: shown.items,
        next: shown.next,
        total: shown.total,
        long,
        graph_version: shown.graph_version,
        synced_at: shown.synced_at,
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Removed {
    pub groups: u64,
}

/// Remove everything that has been gone for more than 7 days
#[utoipa::path(delete, path = "/api/missing", tag = "Assets", responses((status = 200, body = Removed)))]
pub async fn remove(Admin(person): Admin, State(app): State<App>) -> Answer<Removed> {
    let groups = app.store().remove_all_missing(now() - LONG, person.actor(), now()).await?;
    if groups > 0 {
        app.refresh().await?;
    }
    Ok(Json(Removed { groups }))
}
