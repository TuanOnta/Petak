//! What software calls, for the software of which nobody knows it.

use std::{cmp::Reverse, collections::HashMap};

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
};
use petak_core::{
    calls::CallSuggester,
    graph::{Graph, Ix},
    ids::AssetId,
    snapshot::Evidence,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    app::{App, Seen, now},
    auth::{Editor, Viewer},
    dto::{GroupRef, TeamQuery, chosen_team, group_ref, page, page_size},
    error::{Answer, ApiError, ErrorBody},
};

/// Nobody reads more than this in one row.
const CLUES: usize = 8;

/// Something that an asset may call. A person decides whether it does.
#[derive(Debug, Serialize, ToSchema)]
pub struct CallClue {
    pub asset: GroupRef,
    /// Such as "Network policy allow-checkout allows it" or "The only Redis in shop".
    pub reason: String,
    /// Such as `TCP 5432`.
    pub over: Option<String>,
    /// A source allows it. Anything else is only near by, or has a name that fits.
    pub allowed: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnknownCallsItem {
    pub group: GroupRef,
    pub holds_assets: u64,
    /// The best first. At most 8.
    pub clues: Vec<CallClue>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnknownCalls {
    pub items: Vec<UnknownCallsItem>,
    pub next: Option<String>,
    /// How many of them nobody has described yet.
    pub total: u64,
    /// How much software there is.
    pub software: u64,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// "Network policy allow-checkout allows it". The namespace is left out, because the asset is in the same one.
fn allowed(evidence: &Evidence) -> String {
    let rule = evidence.found_in.as_deref().unwrap_or("A rule");
    let name = evidence.object.as_deref().map(|object| object.rsplit('/').next().unwrap_or(object));
    name.map_or_else(|| format!("{rule} allows it"), |name| format!("{rule} {name} allows it"))
}

/// What sources allow comes first, because a person wrote that down. Then come the data stores near by.
fn clues(
    graph: &Graph,
    suggester: &CallSuggester<'_>,
    allowed_calls: &HashMap<AssetId, Vec<(Ix, Evidence)>>,
    ix: Ix,
) -> Vec<CallClue> {
    let mut found: Vec<Ix> = Vec::new();
    let mut clues: Vec<CallClue> = Vec::new();
    let mut add = |to: Ix, reason: String, over: Option<String>, allowed: bool| {
        if let Some(group) = graph.group(to).filter(|_| to != ix && !found.contains(&to)) {
            found.push(to);
            clues.push(CallClue { asset: group_ref(graph, group), reason, over, allowed });
        }
    };
    let allowed_calls = graph.group(ix).and_then(|group| allowed_calls.get(&group.id)).into_iter().flatten();
    let mut doors: Vec<(Ix, &Evidence)> = allowed_calls.map(|(to, evidence)| (graph.door(*to), evidence)).collect();
    // By name, because the database only knows them by ID.
    doors.sort_by_key(|(door, _)| *door);
    for (door, evidence) in doors {
        add(door, allowed(evidence), evidence.over.clone(), true);
    }
    for clue in suggester.suggest(ix) {
        add(clue.to, clue.reason, None, false);
    }
    clues.truncate(CLUES);
    clues
}

/// Software of which neither a source nor a person has said what it calls, the most important first
#[utoipa::path(get, path = "/api/unknown-calls", tag = "Connections", params(TeamQuery),
    responses((status = 200, body = UnknownCalls), (status = 404, body = ErrorBody)))]
pub async fn list(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    query: Result<Query<TeamQuery>, QueryRejection>,
) -> Answer<UnknownCalls> {
    let Query(query) = query?;
    let copy = seen.copy;
    let graph = &copy.graph;
    let team = chosen_team(graph, query.team.as_deref())?;
    let is_chosen = |ix: &Ix| team.is_none_or(|team| graph.group(*ix).is_some_and(|group| group.team == team));
    let software = graph.software().filter(is_chosen).count() as u64;
    let mut unknown: Vec<(Reverse<u64>, Ix)> = graph
        .undescribed()
        .filter(is_chosen)
        // Whatever it calls holds up all of this too, and petak does not know that yet.
        .map(|ix| (Reverse(copy.holds_of(ix).assets + graph.group(ix).map_or(0, |group| group.assets())), ix))
        .collect();
    unknown.sort_unstable();
    let shown = page(unknown, query.cursor.as_deref(), page_size(query.limit), copy.pulse.into(), |(_, ix)| {
        graph.group(ix).map(|group| group_ref(graph, group))
    });
    let groups: Vec<GroupRef> = shown.items.into_iter().flatten().collect();
    let ids: Vec<AssetId> = groups.iter().map(|group| group.id).collect();
    let mut allowed_calls: HashMap<AssetId, Vec<(Ix, Evidence)>> = HashMap::new();
    for row in app.store().call_clues(&ids).await? {
        if let Some(to) = graph.find(row.to) {
            allowed_calls.entry(row.from).or_default().push((to, row.evidence));
        }
    }
    let suggester = CallSuggester::new(graph);
    let items = groups.into_iter().filter_map(|group| {
        let ix = graph.find(group.id)?;
        Some(UnknownCallsItem {
            group,
            holds_assets: copy.holds_of(ix).assets,
            clues: clues(graph, &suggester, &allowed_calls, ix),
        })
    });
    Ok(Json(UnknownCalls {
        items: items.collect(),
        next: shown.next,
        total: shown.total,
        software,
        graph_version: shown.graph_version,
        synced_at: shown.synced_at,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CallsInput {
    /// Whether petak knows everything it calls, even when that is nothing.
    pub known: bool,
}

/// Say that petak knows everything an asset calls, or take that back
#[utoipa::path(put, path = "/api/assets/{id}/calls", tag = "Connections", params(("id" = String, Path)),
    request_body = CallsInput, responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn settle(
    Editor(person): Editor,
    State(app): State<App>,
    id: Result<Path<AssetId>, PathRejection>,
    body: Result<Json<CallsInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let (Path(id), Json(CallsInput { known })) = (id?, body?);
    let missing = ("asset_not_found", "This asset does not exist any more, or it belongs to a group.");
    app.store()
        .set_calls_known(id, known, person.actor(), now())
        .await
        .map_err(|error| ApiError::store(error, missing, missing))?;
    app.patch(|graph| graph.with_calls_known(id, known)).await?;
    Ok(StatusCode::NO_CONTENT)
}
