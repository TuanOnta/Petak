//! What needs attention, and what changed.

use axum::{Json, extract::State};
use petak_core::{
    graph::{Group, Ix},
    impact::Walker,
    snapshot::Wanted,
};
use petak_store::ChangeFilter;
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::{
    app::{App, Seen, now},
    auth::Viewer,
    dto::{GroupRef, ViewRef, group_ref, view_ref},
    error::Answer,
    routes::changes::Change,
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
pub struct HomePage {
    pub assets: u64,
    /// At most three, the most important first.
    pub attention: Vec<Attention>,
    /// Newest first.
    pub changes: Vec<Change>,
    /// Software of which nobody has said what it calls.
    pub unknown_calls: u32,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// What to look at first, and what changed recently
#[utoipa::path(get, path = "/api/home", tag = "Map", responses((status = 200, body = HomePage)))]
pub async fn home(_: Viewer, State(app): State<App>, seen: Seen) -> Answer<HomePage> {
    let copy = seen.copy;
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
    // A source can say how many there should be. When it does not, the group was larger not long ago.
    let short = live().filter_map(|(ix, group)| match group.wanted {
        Wanted::Exactly(wanted) => Some((ix, wanted.checked_sub(group.members)?, wanted)),
        Wanted::Any | Wanted::Unknown => None,
    });
    let shrunk = app.store().shrunk(now() - LOST_LATELY).await?;
    let smaller = shrunk
        .into_iter()
        .filter_map(|(id, of)| {
            let ix = graph.find(id)?;
            let group = graph.group(ix).filter(|group| !group.is_missing() && group.wanted == Wanted::Unknown)?;
            Some((ix, of.checked_sub(group.members)?, of))
        })
        .chain(short)
        .filter(|(_, lost, _)| *lost > 0)
        // The one that lost the largest share.
        .max_by(|a, b| (u64::from(a.1) * u64::from(b.2)).cmp(&(u64::from(b.1) * u64::from(a.2))).then(b.0.cmp(&a.0)));
    if let Some((ix, lost, of)) = smaller {
        add(Concern::MembersMissing, ix, copy.holds_of(ix).assets, Some((lost, of)));
    }

    // Some can be about something that nobody can look at any more, so ask for a few more than are shown.
    let rows = app.store().changes(&ChangeFilter::default(), CHANGES as i64 * 5).await?;
    let changes = rows.iter().filter_map(|row| Change::new(graph, &mut walker, row)).take(CHANGES).collect();
    Ok(Json(HomePage {
        assets: graph.assets(),
        attention,
        changes,
        unknown_calls: graph.undescribed().count() as u32,
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}
