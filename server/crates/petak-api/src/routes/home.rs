//! What needs attention, and what changed.

use axum::{Json, extract::State};
use petak_core::{
    graph::{Graph, Group, Ix},
    ids::AssetId,
    impact::Walker,
};
use petak_store::ChangeRow;
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::Viewer,
    dto::{GroupRef, ViewRef, group_ref, view_ref},
    error::Answer,
};

/// A group that lost members longer ago than this is no news any more.
const LOST_LATELY: Duration = Duration::days(7);
const CHANGES: usize = 6;

/// Why an asset needs attention.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Concern {
    /// It has no owner, and of all those it holds up the most.
    NoOwner,
    /// Of all assets, it holds up the most.
    HoldsMost,
    /// Some of its members are gone.
    MembersMissing,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Attention {
    pub concern: Concern,
    pub group: GroupRef,
    pub holds_assets: u64,
    /// Only for missing members: how many are gone, and how many there were.
    pub lost: Option<u32>,
    pub of: Option<u32>,
    pub view: ViewRef,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Such as "payment started calling legacy-fraud-vm".
    pub text: String,
    /// The asset to open.
    #[schema(value_type = String)]
    pub asset_id: AssetId,
    #[serde(rename = "type")]
    pub type_id: String,
    pub view: ViewRef,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HomePage {
    pub assets: u64,
    /// At most three, the most important first.
    pub attention: Vec<Attention>,
    /// Newest first.
    pub changes: Vec<Change>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

fn text(graph: &Graph, change: &ChangeRow, group: Option<&Group>) -> Option<String> {
    let name = &change.name;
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
            format!("{name} {start} {verb} {}", other?)
        }
        "owner_changed" => match detail("to") {
            Some(team) => format!("{name} moved to {}", team_words(team)),
            None => format!("{name} has no owner any more"),
        },
        _ => {
            tracing::warn!(kind = change.kind, groups = graph.len(), "a change of an unknown kind");
            return None;
        }
    })
}

fn team_words(team: &str) -> String {
    if team.to_lowercase().ends_with("team") { format!("the {team}") } else { format!("the {team} team") }
}

/// What to look at first, and what changed recently
#[utoipa::path(get, path = "/api/home", tag = "Map", responses((status = 200, body = HomePage)))]
pub async fn home(_: Viewer, State(app): State<App>) -> Answer<HomePage> {
    let copy = app.copy();
    let graph = &copy.graph;
    let mut walker = Walker::new(graph);
    let live = || graph.groups().filter(|(_, group)| !group.is_missing());
    let most = |among: &mut dyn Iterator<Item = (Ix, &Group)>| {
        among
            .map(|(ix, _)| (copy.holds_of(ix), std::cmp::Reverse(ix)))
            .filter(|(holds, _)| holds.assets > 0)
            .max()
            .map(|(holds, ix)| (ix.0, holds))
    };

    let mut attention: Vec<Attention> = Vec::new();
    let mut add = |concern, ix: Ix, assets, lost: Option<(u32, u32)>| {
        if let Some(group) = graph.group(ix)
            && !attention.iter().any(|one| one.group.id == group.id)
        {
            attention.push(Attention {
                concern,
                group: group_ref(graph, group),
                holds_assets: assets,
                lost: lost.map(|(lost, _)| lost),
                of: lost.map(|(_, of)| of),
                view: view_ref(graph, graph.choose_view_with(&mut walker, ix).open),
            });
        }
    };
    let nobody = most(&mut live().filter(|(_, group)| group.team.is_none()));
    if let Some((ix, holds)) = nobody {
        add(Concern::NoOwner, ix, holds.assets, None);
    }
    if let Some((ix, holds)) = most(&mut live().filter(|(ix, _)| nobody.is_none_or(|(taken, _)| taken != *ix))) {
        add(Concern::HoldsMost, ix, holds.assets, None);
    }
    let shrunk = app.store().shrunk(now() - LOST_LATELY).await?;
    let smaller = shrunk
        .into_iter()
        .filter_map(|(id, of)| {
            let ix = graph.find(id)?;
            let group = graph.group(ix).filter(|group| !group.is_missing())?;
            Some((ix, of.checked_sub(group.members).filter(|lost| *lost > 0)?, of))
        })
        // The one that lost the largest share.
        .max_by(|a, b| (u64::from(a.1) * u64::from(b.2)).cmp(&(u64::from(b.1) * u64::from(a.2))).then(b.0.cmp(&a.0)));
    if let Some((ix, lost, of)) = smaller {
        add(Concern::MembersMissing, ix, copy.holds_of(ix).assets, Some((lost, of)));
    }

    let mut changes: Vec<Change> = Vec::new();
    for row in app.store().changes(CHANGES as i64 * 5).await? {
        if changes.len() == CHANGES {
            break;
        }
        let ix = graph.find(row.asset);
        let group = ix.and_then(|ix| graph.group(ix));
        let Some(text) = text(graph, &row, group) else { continue };
        // A new connection is about the asset that is called now.
        let shown = row.other.filter(|_| row.kind == "edge_added").and_then(|other| graph.find(other)).or(ix);
        let Some((ix, group)) = shown.and_then(|ix| Some((ix, graph.group(ix)?))) else { continue };
        changes.push(Change {
            id: row.id,
            at: row.at,
            text,
            asset_id: group.id,
            type_id: group.asset_type.id().to_owned(),
            view: view_ref(graph, graph.choose_view_with(&mut walker, ix).open),
        });
    }
    Ok(Json(HomePage {
        assets: graph.assets(),
        attention,
        changes,
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}
