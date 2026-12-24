//! Finds an asset, a type, or a team.

use std::{cmp::Reverse, collections::HashSet};

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
};
use petak_core::{
    graph::{Graph, Ix},
    impact::Walker,
    text,
};
use petak_store::{Found, StoreError};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, Copy},
    auth::Viewer,
    dto::{GroupRef, TeamRef, ViewRef, group_ref, team_ref, view_ref},
    error::Answer,
    routes::views::team_sizes,
};

const RESULTS: usize = 20;
/// Nobody types more than this.
const LONGEST: usize = 300;
/// The index of the database finds nothing shorter than this.
const INDEXED: usize = 3;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
}

/// One result. It is a team, a group, or one member of a group.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SearchItem {
    Team {
        team: TeamRef,
        assets: u64,
    },
    Group {
        group: GroupRef,
        /// The team view to open.
        view: ViewRef,
    },
    Member {
        #[schema(value_type = String)]
        id: petak_core::ids::AssetId,
        name: String,
        #[serde(rename = "type")]
        type_id: String,
        /// The group it belongs to.
        group: GroupRef,
        view: ViewRef,
        #[serde(with = "time::serde::rfc3339::option")]
        missing_since: Option<OffsetDateTime>,
    },
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub items: Vec<SearchItem>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

fn group_item(graph: &Graph, walker: &mut Walker<'_>, ix: Ix) -> Option<SearchItem> {
    let view = view_ref(graph, graph.choose_view_with(walker, ix).open);
    Some(SearchItem::Group { group: group_ref(graph, graph.group(ix)?), view })
}

/// Assets with every word in their name: an exact name first, then groups, then shorter names.
async fn by_name(app: &App, copy: &Copy, words: &[String], exact: &str) -> Result<Vec<Found>, StoreError> {
    if words.iter().all(|word| word.chars().count() < INDEXED) {
        // One or two letters are in thousands of names. The groups in memory nearly always fill the list.
        let mut groups: Vec<_> = copy
            .graph
            .groups()
            .map(|(ix, group)| (copy.search_name(ix), ix, group))
            .filter(|(name, ..)| words.iter().all(|word| name.contains(word.as_str())))
            .collect();
        if groups.len() >= RESULTS {
            groups.sort_by_key(|(name, ix, group)| (Reverse(*name == exact), group.name.chars().count(), *ix));
            let found = |(_, _, group): (&str, Ix, &petak_core::graph::Group)| Found {
                id: group.id,
                name: group.name.to_string(),
                asset_type: group.asset_type.clone(),
                parent: None,
                missing_since: group.missing_since,
            };
            return Ok(groups.into_iter().take(RESULTS).map(found).collect());
        }
    }
    app.store().search(words, exact, RESULTS as i64).await
}

/// Up to 20 teams and assets, each with the view to open
#[utoipa::path(get, path = "/api/search", tag = "Map", params(SearchQuery), responses((status = 200, body = SearchResults)))]
pub async fn search(
    _: Viewer,
    State(app): State<App>,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Answer<SearchResults> {
    let Query(query) = query?;
    let typed: String = query.q.chars().filter(|letter| !letter.is_control()).take(LONGEST).collect();
    let words = text::search_words(&typed);
    let copy = app.copy();
    let graph = &copy.graph;
    let mut items: Vec<SearchItem> = Vec::new();
    if !words.is_empty() {
        let found = by_name(&app, &copy, &words, &text::search_form(typed.trim())).await?;
        let sizes = team_sizes(graph);
        items.extend(
            graph
                .teams()
                .filter(|(_, team)| {
                    let name = text::search_form(&team.name);
                    words.iter().all(|word| name.contains(word.as_str()))
                })
                .take(RESULTS / 2)
                .filter_map(|(ix, _)| {
                    Some(SearchItem::Team {
                        team: team_ref(graph, Some(ix))?,
                        assets: sizes.get(&Some(ix)).map_or(0, |(assets, _)| *assets),
                    })
                }),
        );
        let mut walker = Walker::new(graph);
        let mut shown: HashSet<Ix> = HashSet::new();
        for one in found {
            let item = match one.parent {
                None => {
                    graph.find(one.id).filter(|ix| shown.insert(*ix)).and_then(|ix| group_item(graph, &mut walker, ix))
                }
                Some(parent) => graph.find(parent).and_then(|ix| {
                    Some(SearchItem::Member {
                        id: one.id,
                        name: one.name,
                        type_id: one.asset_type.id().to_owned(),
                        group: group_ref(graph, graph.group(ix)?),
                        view: view_ref(graph, graph.choose_view_with(&mut walker, ix).open),
                        missing_since: one.missing_since,
                    })
                }),
            };
            items.extend(item);
        }
        // "database" also finds every database, and "payment database" the ones of that team.
        if items.len() < RESULTS {
            let more: Vec<Ix> = graph
                .groups()
                .map(|(ix, _)| ix)
                .filter(|ix| !shown.contains(ix) && copy.fits(*ix, &words))
                .take(RESULTS)
                .collect();
            items.extend(more.into_iter().filter_map(|ix| group_item(graph, &mut walker, ix)));
        }
        items.truncate(RESULTS);
    }
    Ok(Json(SearchResults { items, graph_version: copy.pulse.version, synced_at: copy.pulse.synced_at }))
}
