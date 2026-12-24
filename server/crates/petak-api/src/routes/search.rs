//! Finds an asset, a type, or a team.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
};
use petak_core::{
    graph::{Graph, Ix},
    ids::AssetId,
    impact::Walker,
    paste, text,
};
use petak_store::{Found, StoreError};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, Copy, Seen},
    auth::Viewer,
    dto::{GroupRef, TeamRef, ViewRef, group_ref, team_ref, view_ref},
    error::Answer,
    routes::views::team_sizes,
};

const RESULTS: usize = 20;
/// Names that are only nearly right. More of them would be a guess.
const SIMILAR: usize = 5;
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
        id: AssetId,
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

/// How the results belong to the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Every word of the text is in them.
    Words,
    /// Nothing has every word, but the text names these. Someone pasted an alert, or the name of a pod that is gone.
    Named,
    /// The text does not name anything either. These are written nearly the same.
    Similar,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub items: Vec<SearchItem>,
    pub fit: Fit,
    /// The ID of the group that the text can only mean. A link in an alert opens it right away.
    #[schema(value_type = Option<String>)]
    pub only: Option<AssetId>,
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

/// What someone typed or pasted, without what no name can have.
pub fn cleaned(typed: &str) -> String {
    typed.chars().filter(|letter| !letter.is_control()).take(LONGEST).collect()
}

/// The groups at an address in this text, and the only one when there is just one.
pub fn at_address(copy: &Copy, typed: &str) -> Option<(Fit, Vec<Ix>, Option<Ix>)> {
    let there = paste::addressed(&copy.graph, typed);
    (!there.groups.is_empty()).then_some((Fit::Named, there.groups, there.only))
}

/// The one group that a path or a label means. `shop/payment` also finds everything with "shop" and "payment" somewhere
/// in it, but whoever writes it like that means one thing.
pub fn written(copy: &Copy, typed: &str) -> Option<Ix> {
    let is_written = typed.contains(['/', ':', '=']);
    is_written.then(|| paste::named(&copy.graph, copy.search_names(), typed).only).flatten()
}

/// What a text is about when nothing has every word of it.
pub fn nearly(copy: &Copy, typed: &str) -> (Fit, Vec<Ix>, Option<Ix>) {
    let named = paste::named(&copy.graph, copy.search_names(), typed);
    if named.groups.is_empty() {
        return (Fit::Similar, paste::similar(copy.search_names(), typed, SIMILAR), None);
    }
    (Fit::Named, named.groups, named.only)
}

/// Where to search. An alert can be about another cluster than the only one that somebody looks at.
fn searched(seen: &Seen, typed: &str) -> Arc<Copy> {
    if Arc::ptr_eq(&seen.copy, &seen.all) {
        return seen.copy.clone();
    }
    let meant = at_address(&seen.all, typed).unwrap_or_else(|| nearly(&seen.all, typed)).2;
    let id = meant.and_then(|ix| seen.all.graph.group(ix)).map(|group| group.id);
    if id.is_some_and(|id| seen.copy.find(id).is_none()) { seen.all.clone() } else { seen.copy.clone() }
}

/// The group that has exactly this name, or that has a member with exactly this name. When several have it, and they are
/// the parts of one application, it is the part that holds up the others.
fn only(graph: &Graph, items: &[SearchItem], exact: &str) -> Option<AssetId> {
    let same: BTreeSet<Ix> = items
        .iter()
        .filter_map(|item| match item {
            SearchItem::Team { .. } => None,
            SearchItem::Group { group, .. } => (text::search_form(&group.name) == exact).then_some(group.id),
            SearchItem::Member { name, group, .. } => (text::search_form(name) == exact).then_some(group.id),
        })
        .filter_map(|id| graph.find(id))
        .collect();
    let same: Vec<Ix> = same.into_iter().collect();
    graph.base_of(&same).and_then(|ix| graph.group(ix)).map(|group| group.id)
}

/// Up to 20 teams and assets, each with the view to open. It also understands a line from an alert, and small mistakes
#[utoipa::path(get, path = "/api/search", tag = "Map", params(SearchQuery), responses((status = 200, body = SearchResults)))]
pub async fn search(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Answer<SearchResults> {
    let Query(query) = query?;
    let typed = cleaned(&query.q);
    let words = text::search_words(&typed);
    let copy = searched(&seen, &typed);
    let graph = &copy.graph;
    let mut items: Vec<SearchItem> = Vec::new();
    let exact = text::search_form(typed.trim());
    // An address is exact. What only has the same numbers in its name has nothing to do with it.
    let at_address = at_address(&copy, &typed);
    if !words.is_empty() && at_address.is_none() {
        let found = by_name(&app, &copy, &words, &exact).await?;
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
    let mut only = only(graph, &items, &exact);
    if only.is_none()
        && !items.is_empty()
        && let Some(group) = written(&copy, &typed).and_then(|ix| graph.group(ix))
    {
        only = Some(group.id);
        if !items.iter().any(|item| matches!(item, SearchItem::Group { group: known, .. } if known.id == group.id)) {
            items.extend(graph.find(group.id).and_then(|ix| group_item(graph, &mut Walker::new(graph), ix)));
        }
    }
    // Whoever presses Enter gets the first one.
    let place = items.iter().position(|item| matches!(item, SearchItem::Group { group, .. } if Some(group.id) == only));
    if let (Some(place), Some(front)) = (place, items.iter().position(|item| !matches!(item, SearchItem::Team { .. })))
        && let Some(part) = items.get_mut(front..=place)
    {
        part.rotate_right(1);
    }
    let mut fit = Fit::Words;
    if items.is_empty() && !words.is_empty() {
        let (how, groups, one) = at_address.unwrap_or_else(|| nearly(&copy, &typed));
        (fit, only) = (how, one.and_then(|ix| graph.group(ix)).map(|group| group.id));
        let mut walker = Walker::new(graph);
        items.extend(groups.into_iter().take(RESULTS).filter_map(|ix| group_item(graph, &mut walker, ix)));
    }
    Ok(Json(SearchResults { items, fit, only, graph_version: copy.pulse.version, synced_at: copy.pulse.synced_at }))
}
