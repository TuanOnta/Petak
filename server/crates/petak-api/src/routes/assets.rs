//! One asset: who owns it, what it is connected to, what it holds up, and its members.

use std::{collections::HashMap, sync::Arc};

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
};
use petak_core::{
    graph::{Graph, Group, Ix, Link},
    ids::{AssetId, EdgeId, SourceId},
    impact::Start,
    snapshot::Wanted,
    text,
};
use petak_store::{AssetRow, EdgeRow, MemberFilter, MemberPage, NoteRow, RuleRow, SourceKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, Copy, Seen, now},
    auth::{Admin, Editor, Viewer},
    dto::{GroupRef, TeamRef, Unit, ViewRef, checked_link, group_ref, page_size, team_ref, unit, view_ref},
    error::{Answer, ApiError, ErrorBody},
    routes::{
        owners::rule_words,
        views::{CallTeam, Partly, call_teams, partly},
    },
};

/// The most affected groups in one answer. The counts are always complete.
pub const MOST_AFFECTED: usize = 2_000;
/// The most connections of one asset in one answer.
const MOST_CONNECTIONS: usize = 200;

pub fn gone() -> ApiError {
    ApiError::not_found("asset_not_found", "This asset does not exist any more.")
}

/// How we know about a connection.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    #[schema(value_type = String)]
    pub id: EdgeId,
    /// `calls`, `uses`, or `runs_on`.
    pub kind: String,
    /// Such as `HTTP 80`.
    pub over: Option<String>,
    /// Such as `Ingress rule`.
    pub found_in: Option<String>,
    /// Such as `payments/ing-checkout`.
    pub object: Option<String>,
    /// The source that says so. `None` when a person added it.
    pub source: Option<String>,
    pub manual: bool,
}

impl From<EdgeRow> for Proof {
    fn from(row: EdgeRow) -> Self {
        Self {
            id: row.id,
            kind: row.kind.id().to_owned(),
            over: row.evidence.over,
            found_in: row.evidence.found_in,
            object: row.evidence.object,
            source: row.source_name,
            manual: row.manual,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// The asset at the other end.
    pub asset: GroupRef,
    pub proof: Vec<Proof>,
}

/// Who owns an asset, and why.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    /// `None` means no owner.
    pub team: Option<TeamRef>,
    /// `manual`, `source`, `rule`, or `parent`.
    pub reason: Option<String>,
    /// The reason in plain words.
    pub text: String,
}

/// What people wrote down about an asset: what to do when it fails, and where to read more.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// Can be empty when there is only a link.
    pub text: String,
    /// Always `http` or `https`.
    pub link: Option<String>,
    /// Who wrote it last. `None` when that person was removed.
    pub by: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl From<NoteRow> for Note {
    fn from(row: NoteRow) -> Self {
        Self { text: row.text, link: row.link, by: row.by, at: row.at }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SourceRef {
    #[schema(value_type = String)]
    pub id: SourceId,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetDetail {
    #[schema(value_type = String)]
    pub id: AssetId,
    pub name: String,
    #[serde(rename = "type")]
    pub type_id: String,
    pub type_name: String,
    /// An ID from the technology list.
    pub technology: Option<String>,
    pub technology_name: Option<String>,
    pub namespace: Option<String>,
    /// Host names and IP addresses.
    pub addresses: Vec<String>,
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub labels: Value,
    pub source: SourceRef,
    /// The group it belongs to. `None` when it is a group itself.
    pub group: Option<GroupRef>,
    pub owner: Owner,
    /// Of its group, when it is a member.
    pub note: Option<Note>,
    /// How many assets it stands for.
    pub assets: u64,
    pub missing_members: u32,
    /// How many members there should be, when its source says so.
    pub wanted: Option<u32>,
    /// How many of those are not there.
    pub lost: u32,
    pub unit: Unit,
    pub holds_assets: u64,
    pub holds_groups: u32,
    pub holds_teams: u32,
    /// What it needs. At most 200.
    pub needs: Vec<Connection>,
    pub needs_total: u32,
    /// What needs it. At most 200.
    pub needed_by: Vec<Connection>,
    pub needed_by_total: u32,
    /// It runs software, but no source says what it calls.
    pub calls_unknown: bool,
    /// The team view that explains it best.
    pub view: ViewRef,
    #[serde(with = "time::serde::rfc3339")]
    pub first_seen_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub missing_since: Option<OffsetDateTime>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

fn owner(graph: &Graph, row: &AssetRow, rules: &[RuleRow]) -> Owner {
    let team = row.team.and_then(|team| graph.find_team(team)).and_then(|team| team_ref(graph, Some(team)));
    let text = match row.team_reason.as_deref() {
        Some("manual" | "parent") if row.team_set_by.is_some() => {
            format!("Chosen by {}", row.team_set_by.as_deref().unwrap_or_default())
        }
        Some("manual") => "Chosen by a person".to_owned(),
        Some("source") => format!("Named in {}", row.source_name),
        Some("rule") => rules
            .iter()
            .find(|rule| Some(rule.rule.id) == row.team_rule)
            .map_or_else(|| "Found by a rule".to_owned(), |rule| format!("Rule: {}", rule_words(&rule.rule))),
        Some("parent") => "Same owner as its group".to_owned(),
        Some(_) | None => "No rule matches it, and nobody has chosen an owner".to_owned(),
    };
    Owner { team, reason: row.team_reason.clone(), text }
}

fn connections<'g>(
    graph: &'g Graph,
    links: impl Iterator<Item = &'g Link>,
    other: fn(&Link) -> Ix,
    proofs: &mut HashMap<EdgeId, EdgeRow>,
) -> Vec<Connection> {
    links
        .take(MOST_CONNECTIONS)
        .filter_map(|link| {
            Some(Connection {
                asset: group_ref(graph, graph.group(other(link))?),
                proof: link.edges.iter().filter_map(|edge| proofs.remove(&edge.id)).map(Proof::from).collect(),
            })
        })
        .collect()
}

/// The group in the graph that stands for an asset, and the row of the asset.
async fn look(app: &App, seen: &Seen, id: AssetId) -> Result<(AssetRow, Arc<Copy>, Ix), ApiError> {
    let row = app.store().asset(id).await.map_err(|error| {
        ApiError::store(error, ("asset_not_found", "This asset does not exist any more."), ("conflict", ""))
    })?;
    let group = row.parent.unwrap_or(row.id);
    let copy = seen.with(&[group])?;
    let ix = copy.graph.find(group).ok_or_else(gone)?;
    Ok((row, copy, ix))
}

/// One asset, its owner and why, and its direct connections
#[utoipa::path(get, path = "/api/assets/{id}", tag = "Assets", params(("id" = String, Path)),
    responses((status = 200, body = AssetDetail), (status = 404, body = ErrorBody)))]
pub async fn one(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    id: Result<Path<AssetId>, PathRejection>,
) -> Answer<AssetDetail> {
    let Path(id) = id?;
    let (row, copy, ix) = look(&app, &seen, id).await?;
    let graph = &copy.graph;
    let group = graph.group(ix).ok_or_else(gone)?;
    let is_group = row.parent.is_none();
    let rules = if row.team_rule.is_some() { app.store().rules().await? } else { Vec::new() };
    let note = app.store().note(group.id).await?;

    let (needs, needed_by): (Vec<&Link>, Vec<&Link>) =
        if is_group { (graph.needs(ix).collect(), graph.needed_by(ix).collect()) } else { (Vec::new(), Vec::new()) };
    let ids: Vec<EdgeId> = needs
        .iter()
        .take(MOST_CONNECTIONS)
        .chain(needed_by.iter().take(MOST_CONNECTIONS))
        .flat_map(|link| link.edges.iter().map(|edge| edge.id))
        .collect();
    let mut proofs: HashMap<EdgeId, EdgeRow> =
        app.store().edges(&ids).await?.into_iter().map(|edge| (edge.id, edge)).collect();

    let start = if is_group {
        Start::Group(ix)
    } else {
        Start::Member { group: ix, last: group.members == 1 && row.missing_since.is_none() }
    };
    let impact = graph.impact(start);
    Ok(Json(AssetDetail {
        id: row.id,
        owner: owner(graph, &row, &rules),
        note: note.map(Note::from),
        type_id: row.asset_type.id().to_owned(),
        type_name: row.asset_type.name().to_owned(),
        technology: row.technology.map(|known| known.id().to_owned()),
        technology_name: row.technology.map(|known| known.name().to_owned()),
        source: SourceRef {
            id: row.source,
            name: row.source_name,
            kind: match row.source_kind {
                SourceKind::Kubernetes | SourceKind::Csv => row.source_kind.id().to_owned(),
            },
        },
        group: (!is_group).then(|| group_ref(graph, group)),
        assets: if is_group { group.assets() } else { u64::from(row.missing_since.is_none()) },
        missing_members: if is_group { group.missing_members } else { 0 },
        lost: if is_group { group.wanted.short(group.members).unwrap_or_default() } else { 0 },
        wanted: match group.wanted {
            Wanted::Exactly(wanted) if is_group => Some(wanted),
            Wanted::Exactly(_) | Wanted::Any | Wanted::Unknown => None,
        },
        unit: unit(&group.asset_type),
        holds_assets: impact.asset_count,
        holds_groups: impact.groups.len() as u32,
        holds_teams: impact.teams.iter().filter(|team| team.team.is_some()).count() as u32,
        needs_total: needs.len() as u32,
        needed_by_total: needed_by.len() as u32,
        needs: connections(graph, needs.into_iter(), |link| link.to, &mut proofs),
        needed_by: connections(graph, needed_by.into_iter(), |link| link.from, &mut proofs),
        calls_unknown: is_group && graph.calls_unknown(ix),
        view: view_ref(graph, graph.choose_view(ix).open),
        name: row.name,
        namespace: row.namespace,
        addresses: if is_group {
            group.addresses.iter().map(|address| address.to_string()).collect()
        } else {
            Vec::new()
        },
        labels: row.labels,
        first_seen_at: row.first_seen_at,
        last_seen_at: row.last_seen_at,
        missing_since: row.missing_since,
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}

/// The longest note. Longer ones belong behind the link.
const LONGEST_NOTE: usize = 2_000;

#[derive(Debug, Deserialize, ToSchema)]
pub struct NoteInput {
    /// Up to 2,000 characters.
    #[serde(default)]
    pub text: String,
    /// An `http` or `https` address, without a password.
    #[serde(default)]
    pub link: Option<String>,
}

/// Write down what to do when an asset fails. Empty text without a link takes the note away
#[utoipa::path(put, path = "/api/assets/{id}/note", tag = "Assets", params(("id" = String, Path)), request_body = NoteInput,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_note(
    Editor(person): Editor,
    State(app): State<App>,
    id: Result<Path<AssetId>, PathRejection>,
    body: Result<Json<NoteInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let (Path(id), Json(NoteInput { text, link })) = (id?, body?);
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    let strange = |letter: char| letter.is_control() && !matches!(letter, '\n' | '\t');
    if text.chars().count() > LONGEST_NOTE || text.chars().any(strange) {
        return Err(ApiError::bad_input("bad_note", "Write at most 2,000 characters. Put the rest behind the link."));
    }
    let link = link.as_deref().map(str::trim).filter(|link| !link.is_empty()).map(checked_link).transpose()?;
    app.store().set_note(id, text, link.as_deref(), person.actor(), now()).await.map_err(|error| {
        let missing = ("asset_not_found", "This asset does not exist any more, or it belongs to a group.");
        ApiError::store(error, missing, missing)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Remove an asset that is missing. One that is still there comes back with the next sync, so it stays
#[utoipa::path(delete, path = "/api/assets/{id}", tag = "Assets", params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn remove(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<AssetId>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    let missing = ("not_missing", "Only an asset that is missing can be removed.");
    app.store()
        .remove_missing(id, person.actor(), now())
        .await
        .map_err(|error| ApiError::store(error, missing, missing))?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AffectedGroup {
    pub group: GroupRef,
    /// Steps from the asset that fails.
    pub distance: u32,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FullImpact {
    #[schema(value_type = String)]
    pub id: AssetId,
    pub name: String,
    pub asset_count: u64,
    pub group_count: u32,
    /// Nearest first. At most 2,000, but the counts are always complete.
    pub groups: Vec<AffectedGroup>,
    /// The teams to call, nearest first.
    pub teams: Vec<CallTeam>,
    /// Groups that lose some members but are not affected.
    pub partly_hosted: Vec<Partly>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// Everything that is affected when this asset fails
#[utoipa::path(get, path = "/api/assets/{id}/impact", tag = "Assets", params(("id" = String, Path)),
    responses((status = 200, body = FullImpact), (status = 404, body = ErrorBody)))]
pub async fn impact(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    id: Result<Path<AssetId>, PathRejection>,
) -> Answer<FullImpact> {
    let Path(id) = id?;
    let copy = seen.with(&[id])?;
    let graph = &copy.graph;
    let (name, start) = match graph.find(id).and_then(|ix| Some((graph.group(ix)?.name.to_string(), Start::Group(ix))))
    {
        Some(found) => found,
        None => {
            let (row, _, ix) = look(&app, &seen, id).await?;
            let last = graph.group(ix).is_some_and(|group| group.members == 1) && row.missing_since.is_none();
            (row.name, Start::Member { group: ix, last })
        }
    };
    let impact = graph.impact(start);
    Ok(Json(FullImpact {
        id,
        name,
        asset_count: impact.asset_count,
        group_count: impact.groups.len() as u32,
        groups: impact
            .groups
            .iter()
            .take(MOST_AFFECTED)
            .filter_map(|affected| {
                Some(AffectedGroup {
                    group: group_ref(graph, graph.group(affected.group)?),
                    distance: affected.distance,
                })
            })
            .collect(),
        teams: call_teams(graph, &impact),
        partly_hosted: partly(graph, &impact),
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MemberQuery {
    /// Words in the name or in the name of the host.
    #[serde(default)]
    pub q: String,
    /// Only members that are missing.
    #[serde(default)]
    pub missing: bool,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    #[schema(value_type = String)]
    pub id: AssetId,
    pub name: String,
    /// Where it runs. Empty when no source says so.
    pub runs_on: Vec<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub first_seen_at: OffsetDateTime,
    /// The last sync that saw it. After a partial sync, that can be an older one.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub missing_since: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Members {
    pub items: Vec<Member>,
    pub next: Option<String>,
    pub previous: Option<String>,
    /// How many members fit the filter.
    pub total: u64,
    /// The place of the first item, starting at 1. Zero when there are none.
    pub first: u64,
    /// How many are left out, because others have taken their place or because they are not needed any more.
    pub replaced: u32,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// Which members of a group are shown. A group that has as many as it should has lost none: the ones that are gone were
/// replaced, or are not needed now. In any other group, whoever is gone is shown among the others.
pub fn whole(group: Option<&Group>) -> Option<bool> {
    let is_whole = group.is_some_and(|group| group.wanted.short(group.members) == Some(0));
    is_whole.then_some(false)
}

fn member_page(cursor: Option<&str>) -> Result<MemberPage, ApiError> {
    let Some(cursor) = cursor else { return Ok(MemberPage::First) };
    let bad = || ApiError::bad_input("bad_cursor", "This page does not exist. Start from the first one.");
    let mut parts = cursor.splitn(3, ':');
    let (Some(way), Some(id), Some(name)) = (parts.next(), parts.next(), parts.next()) else { return Err(bad()) };
    let id: AssetId = id.parse().map_err(|_| bad())?;
    match way {
        "after" => Ok(MemberPage::After(name.to_owned(), id)),
        "before" => Ok(MemberPage::Before(name.to_owned(), id)),
        _ => Err(bad()),
    }
}

/// Every member of a group
#[utoipa::path(get, path = "/api/assets/{id}/members", tag = "Assets", params(("id" = String, Path), MemberQuery),
    responses((status = 200, body = Members), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn members(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    id: Result<Path<AssetId>, PathRejection>,
    query: Result<Query<MemberQuery>, QueryRejection>,
) -> Answer<Members> {
    let (Path(id), Query(query)) = (id?, query?);
    let copy = seen.with(&[id])?;
    let group = copy.graph.group(copy.find(id).ok_or_else(gone)?);
    let missing = if query.missing { Some(true) } else { whole(group) };
    let filter = MemberFilter { words: text::search_words(&query.q), missing };
    let page = member_page(query.cursor.as_deref())?;
    let limit = page_size(query.limit);
    let rows = app.store().members(id, &filter, &page, limit as i64).await?;
    let first = rows.first().map(|row| (row.search_name.as_str(), row.id));
    let (total, before) = app.store().count_members(id, &filter, first).await?;
    let (total, before, shown) = (total.unsigned_abs(), before.unsigned_abs(), rows.len() as u64);
    Ok(Json(Members {
        next: rows.last().filter(|_| before + shown < total).map(|row| format!("after:{}:{}", row.id, row.search_name)),
        previous: rows.first().filter(|_| before > 0).map(|row| format!("before:{}:{}", row.id, row.search_name)),
        first: if shown == 0 { 0 } else { before + 1 },
        replaced: group.filter(|_| missing == Some(false)).map_or(0, |group| group.missing_members),
        total,
        items: rows
            .into_iter()
            .map(|row| Member {
                id: row.id,
                name: row.name,
                runs_on: row.hosts,
                first_seen_at: row.first_seen_at,
                last_seen_at: row.last_seen_at,
                missing_since: row.missing_since,
            })
            .collect(),
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}
