//! What changed, and what changed in the things that an asset relies on.
//!
//! Impact says who is affected. This says why it may have happened.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
};
use petak_core::{
    graph::{Graph, Ix},
    ids::AssetId,
    impact::Walker,
    routes::{self, Way},
    text,
};
use petak_store::{ChangeFilter, ChangeRow};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, Seen, now},
    auth::Viewer,
    dto::{TeamRef, ViewRef, chosen_team, page_size, team_ref, view_ref},
    error::{Answer, ApiError, ErrorBody},
    routes::assets::gone,
};

/// Longer ago than this, a change is rarely the reason for something that fails now.
const LATELY: Duration = Duration::days(7);
/// Five weeks, and the day on which they start.
const DAYS: i64 = 36;
/// In minutes. The first clocks on Earth are 14 hours ahead.
const FARTHEST: i32 = 14 * 60;
/// So many are looked at for one asset. More would not help anyone who is in a hurry.
const SUSPECTS: usize = 20;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// `asset_added`, `asset_missing`, `asset_returned`, `members_missing`, `edge_added`, `edge_missing`, or
    /// `owner_changed`.
    pub kind: String,
    /// Such as "payment started calling legacy-fraud-vm".
    pub text: String,
    /// The asset to open.
    #[schema(value_type = String)]
    pub asset_id: AssetId,
    #[serde(rename = "type")]
    pub type_id: String,
    /// Who owns that asset now. `None` means no owner.
    pub team: Option<TeamRef>,
    pub view: ViewRef,
}

pub fn words(change: &ChangeRow, graph: &Graph) -> Option<String> {
    let ix = graph.find(change.asset);
    let group = ix.and_then(|ix| graph.group(ix));
    // When both ends are at the same place, it is enough to say it once.
    let place = |ix: Option<Ix>| ix.and_then(|ix| graph.within(ix));
    let (here, there) = (place(ix), place(change.other.and_then(|other| graph.find(other))));
    let called = |name: &str, place: Option<&String>| match place {
        Some(place) => format!("{name} ({place})"),
        None => name.to_owned(),
    };
    let name = called(&change.name, here.as_ref().filter(|_| here != there));
    let detail = |key: &str| change.details.get(key).and_then(serde_json::Value::as_str);
    let number = |key: &str| change.details.get(key).and_then(serde_json::Value::as_u64);
    let other = change.other_name.as_deref();
    Some(match change.kind.as_str() {
        "asset_added" => format!("{name} was added"),
        "asset_returned" => format!("{name} is back"),
        "asset_missing" => format!("{name} was not seen any more"),
        "members_missing" => {
            let (lost, of) = (number("lost")?, number("of")?);
            let unit = group.map_or("assets", |group| group.asset_type.unit().1);
            format!("{name} lost {lost} of {of} {unit}")
        }
        "edge_added" | "edge_missing" => {
            let verb = if detail("kind") == Some("uses") { "using" } else { "calling" };
            let start = if change.kind == "edge_added" { "started" } else { "stopped" };
            format!("{name} {start} {verb} {}", called(other?, there.as_ref()))
        }
        "owner_changed" => match detail("to") {
            Some(team) => format!("{name} moved to {}", team_words(team)),
            None => format!("{name} has no owner any more"),
        },
        _ => {
            tracing::warn!(kind = change.kind, "a change of an unknown kind");
            return None;
        }
    })
}

fn team_words(team: &str) -> String {
    if team.to_lowercase().ends_with("team") { format!("the {team}") } else { format!("the {team} team") }
}

impl Change {
    /// `None` when nobody can look at any of its assets any more.
    pub fn new(graph: &Graph, walker: &mut Walker<'_>, row: &ChangeRow) -> Option<Self> {
        let ix = graph.find(row.asset);
        let text = words(row, graph)?;
        // A new connection is about the asset that is called now.
        let shown = row.other.filter(|_| row.kind == "edge_added").and_then(|other| graph.find(other)).or(ix)?;
        let group = graph.group(shown)?;
        Some(Self {
            id: row.id,
            at: row.at,
            kind: row.kind.clone(),
            text,
            asset_id: group.id,
            type_id: group.asset_type.id().to_owned(),
            team: team_ref(graph, group.team),
            view: view_ref(graph, graph.choose_view_with(walker, shown).open),
        })
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ChangesQuery {
    /// Words in the name of an asset.
    #[serde(default)]
    pub q: String,
    /// The ID of a team, or `nobody` for everything without an owner.
    pub team: Option<String>,
    /// Only from this moment on.
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[param(value_type = Option<String>)]
    pub from: Option<OffsetDateTime>,
    /// Only before this moment.
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[param(value_type = Option<String>)]
    pub to: Option<OffsetDateTime>,
    pub cursor: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeList {
    /// Newest first.
    pub items: Vec<Change>,
    /// Send it back as `cursor` for older ones.
    pub next: Option<i64>,
    /// How many there are on all pages. petak forgets them after 90 days.
    pub total: u64,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// Everything that changed on the map, newest first
#[utoipa::path(get, path = "/api/changes", tag = "Map", params(ChangesQuery),
    responses((status = 200, body = ChangeList), (status = 404, body = ErrorBody)))]
pub async fn list(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    query: Result<Query<ChangesQuery>, QueryRejection>,
) -> Answer<ChangeList> {
    let Query(query) = query?;
    let copy = seen.copy;
    let graph = &copy.graph;
    let filter = ChangeFilter {
        before: query.cursor,
        since: query.from,
        until: query.to,
        ..chosen(graph, &query.q, query.team.as_deref())?
    };
    let limit = page_size(query.limit);
    let (mut rows, total) =
        tokio::try_join!(app.store().changes(&filter, limit as i64 + 1), app.store().count_changes(&filter))?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let mut walker = Walker::new(graph);
    Ok(Json(ChangeList {
        next: rows.last().filter(|_| more).map(|row| row.id),
        items: rows.iter().filter_map(|row| Change::new(graph, &mut walker, row)).collect(),
        total: total.unsigned_abs(),
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}

/// The changes of a team, with these words in the names.
fn chosen(graph: &Graph, words: &str, team: Option<&str>) -> Result<ChangeFilter, ApiError> {
    let team = chosen_team(graph, team)?;
    let assets = team.map(|team| graph.owned_by(team).filter_map(|ix| graph.group(ix)).map(|group| group.id).collect());
    Ok(ChangeFilter { assets, words: text::search_words(words), ..ChangeFilter::default() })
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DaysQuery {
    /// Words in the name of an asset.
    #[serde(default)]
    pub q: String,
    /// The ID of a team, or `nobody` for everything without an owner.
    pub team: Option<String>,
    /// How many minutes the clock of the reader is ahead of UTC. Their days are not the days of the server.
    #[serde(default)]
    pub ahead: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DayOfChanges {
    /// Such as `2026-12-24`.
    pub day: String,
    pub changes: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DaysOfChanges {
    /// The oldest first. Days without a change are left out.
    pub items: Vec<DayOfChanges>,
}

/// How much changed on every day of the last five weeks
#[utoipa::path(get, path = "/api/changes/days", tag = "Map", params(DaysQuery),
    responses((status = 200, body = DaysOfChanges), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn days(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    query: Result<Query<DaysQuery>, QueryRejection>,
) -> Answer<DaysOfChanges> {
    let Query(query) = query?;
    if query.ahead.abs() > FARTHEST {
        return Err(ApiError::bad_input("bad_clock", "No clock on Earth is that far away from UTC."));
    }
    let filter = ChangeFilter {
        since: Some(now() - Duration::days(DAYS)),
        ..chosen(&seen.copy.graph, &query.q, query.team.as_deref())?
    };
    let days = app.store().changes_by_day(&filter, query.ahead).await?;
    let items =
        days.into_iter().map(|(day, changes)| DayOfChanges { day: day.to_string(), changes: changes.unsigned_abs() });
    Ok(Json(DaysOfChanges { items: items.collect() }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Suspect {
    #[serde(flatten)]
    pub change: Change,
    /// Steps from the asset to where this happened. Zero is the asset itself.
    pub distance: u32,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suspects {
    /// Newest first. At most 20, from the last 7 days.
    pub items: Vec<Suspect>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// What changed lately in an asset, in who calls it, and in everything it needs. When it fails, look here first
#[utoipa::path(get, path = "/api/assets/{id}/changes", tag = "Assets", params(("id" = String, Path)),
    responses((status = 200, body = Suspects), (status = 404, body = ErrorBody)))]
pub async fn suspects(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    id: Result<Path<AssetId>, PathRejection>,
) -> Answer<Suspects> {
    let Path(id) = id?;
    let copy = seen.with(&[id])?;
    let graph = &copy.graph;
    let start = copy.find(id).ok_or_else(gone)?;
    let since = now() - LATELY;

    let mut near: HashMap<Ix, u32> = routes::connected(graph, start, Way::Ahead);
    near.insert(start, 0);
    // Without its host, it does not run either.
    for link in graph.needs(start) {
        near.entry(link.to).or_insert(1);
    }
    let id_of = |ix: &Ix| graph.group(*ix).map(|group| group.id);
    let mut distances: HashMap<AssetId, u32> =
        near.iter().filter_map(|(ix, steps)| Some((id_of(ix)?, *steps))).collect();
    // What disappeared took its connections with it, and it is the first thing that anyone wants to know about.
    let known: Vec<AssetId> = distances.keys().copied().collect();
    for (from, lost) in app.store().lost_needs(&known, since).await? {
        let steps = distances.get(&from).map_or(1, |steps| steps + 1);
        distances.entry(lost).and_modify(|known| *known = (*known).min(steps)).or_insert(steps);
    }

    let assets = Some(distances.keys().copied().collect());
    // A new caller is more load, so it counts as a change of the asset itself.
    let filter = ChangeFilter { since: Some(since), assets, called: Some(id), ..ChangeFilter::default() };
    let rows = app.store().changes(&filter, SUSPECTS as i64).await?;
    let mut walker = Walker::new(graph);
    let items = rows.iter().filter_map(|row| {
        let distance = if row.other == Some(id) { 0 } else { distances.get(&row.asset).copied()? };
        Some(Suspect { change: Change::new(graph, &mut walker, row)?, distance })
    });
    Ok(Json(Suspects { items: items.collect(), graph_version: copy.pulse.version, synced_at: copy.pulse.synced_at }))
}
