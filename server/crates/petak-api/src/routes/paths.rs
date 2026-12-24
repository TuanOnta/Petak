//! How one asset reaches another, and how we know.

use std::{
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
};
use petak_core::{
    graph::{Graph, Ix, Link},
    ids::{AssetId, EdgeId, FlowId},
    routes::{self, Way},
    text,
    view::{Building, LIMIT, Line},
};
use petak_store::EdgeRow;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, Seen},
    auth::Viewer,
    dto::{FlowRef, GroupRef, flow_ref, group_ref, group_refs},
    error::{Answer, ApiError, ErrorBody},
    routes::{
        assets::{Proof, gone},
        search::{self, Fit, at_address, cleaned, nearly},
        views::{
            BuildingState, GroupName, Selection, ViewBuilding, ViewDistrict, ViewLine, buildings, districts, line,
        },
    },
};

/// Counting every route can take extremely long, so it stops here.
const COUNT_FOR: Duration = Duration::from_millis(200);
const TARGETS: usize = 20;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RouteQuery {
    #[param(value_type = String)]
    pub from: AssetId,
    #[param(value_type = String)]
    pub to: AssetId,
}

/// One step of a route. `from` needs `to`.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub from: GroupName,
    pub to: GroupName,
    #[schema(value_type = Vec<String>)]
    pub flows: Vec<FlowId>,
    pub proof: Vec<Proof>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FoundRoutes {
    pub from: GroupRef,
    pub to: GroupRef,
    /// The shortest routes, at most three. Every route lists the IDs along it.
    #[schema(value_type = Vec<Vec<String>>)]
    pub routes: Vec<Vec<AssetId>>,
    pub total: u32,
    /// There are more routes than `total`.
    pub more_than: bool,
    /// Only the opposite direction works, and the routes run that way.
    pub reversed: bool,
    /// The groups that every route passes through. A failure there cuts the connection.
    pub shared_groups: Vec<GroupRef>,
    /// When there is no route: the closest groups that call both.
    pub common_callers: Vec<GroupRef>,
    /// Every step of these routes, each one once.
    pub steps: Vec<Step>,
    /// Empty when the routes are too long to draw.
    pub buildings: Vec<ViewBuilding>,
    pub districts: Vec<ViewDistrict>,
    pub lines: Vec<ViewLine>,
    pub flows: Vec<FlowRef>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

fn link(graph: &Graph, from: Ix, to: Ix) -> Option<&Link> {
    graph.needs(from).find(|link| link.to == to)
}

fn name(graph: &Graph, ix: Ix) -> Option<GroupName> {
    graph.group(ix).map(|group| GroupName { id: group.id, name: group.name.to_string() })
}

/// The shortest routes from one asset to another
#[utoipa::path(get, path = "/api/routes", tag = "Routes", params(RouteQuery),
    responses((status = 200, body = FoundRoutes), (status = 404, body = ErrorBody)))]
pub async fn find(
    _: Viewer,
    State(app): State<App>,
    seen: Seen,
    query: Result<Query<RouteQuery>, QueryRejection>,
) -> Answer<FoundRoutes> {
    let Query(query) = query?;
    let copy = seen.with(&[query.from, query.to])?;
    let (from, to) = (copy.find(query.from).ok_or_else(gone)?, copy.find(query.to).ok_or_else(gone)?);
    // A walk through a dense graph keeps a processor busy, so it runs next to the other requests.
    let work = copy.clone();
    let found = tokio::task::spawn_blocking(move || {
        let start = Instant::now();
        routes::find(&work.graph, from, to, &mut || start.elapsed() < COUNT_FOR)
    })
    .await
    .map_err(|_| ApiError::broken())?;
    let graph = &copy.graph;

    let mut hops: Vec<(Ix, Ix)> = Vec::new();
    for route in &found.routes {
        for (from, to) in route.iter().zip(route.iter().skip(1)) {
            if !hops.contains(&(*from, *to)) {
                hops.push((*from, *to));
            }
        }
    }
    let links: Vec<&Link> = hops.iter().filter_map(|(from, to)| link(graph, *from, *to)).collect();
    let ids: Vec<EdgeId> = links.iter().flat_map(|link| link.edges.iter().map(|edge| edge.id)).collect();
    let mut proofs: HashMap<EdgeId, EdgeRow> =
        app.store().edges(&ids).await?.into_iter().map(|edge| (edge.id, edge)).collect();
    let steps = links
        .iter()
        .filter_map(|link| {
            Some(Step {
                from: name(graph, link.from)?,
                to: name(graph, link.to)?,
                flows: link.flows().iter().filter_map(|flow| graph.flow(*flow)).map(|flow| flow.id).collect(),
                proof: link.edges.iter().filter_map(|edge| proofs.remove(&edge.id)).map(Proof::from).collect(),
            })
        })
        .collect();

    // Without a route, only the two ends are shown.
    let mut drawn: Vec<Ix> = Vec::new();
    let ends = vec![from, to];
    for route in if found.routes.is_empty() { std::slice::from_ref(&ends) } else { &found.routes } {
        let new: Vec<Ix> = route.iter().copied().filter(|ix| !drawn.contains(ix)).collect();
        if drawn.len() + new.len() > LIMIT {
            break;
        }
        drawn.extend(new);
    }
    let ready: Vec<Building> = drawn
        .iter()
        .map(|ix| Building { part: None, team: graph.group(*ix).and_then(|group| group.team), groups: vec![*ix] })
        .collect();
    let place = |ix: Ix| drawn.iter().position(|drawn| *drawn == ix);
    let lines: Vec<Line<'_>> = links
        .iter()
        .filter_map(|link| Some(Line { from: place(link.from)?, to: place(link.to)?, links: vec![*link] }))
        .collect();
    let selection = Selection::default();
    let on_route = !found.routes.is_empty();
    let flows: BTreeSet<_> = lines.iter().flat_map(|line| &line.links).flat_map(|link| link.flows()).collect();
    let ids = |route: &Vec<Ix>| route.iter().filter_map(|ix| graph.group(*ix)).map(|group| group.id).collect();
    Ok(Json(FoundRoutes {
        from: group_ref(graph, graph.group(from).ok_or_else(gone)?),
        to: group_ref(graph, graph.group(to).ok_or_else(gone)?),
        routes: found.routes.iter().map(ids).collect(),
        total: found.total,
        more_than: found.more_than,
        reversed: found.reversed,
        shared_groups: group_refs(graph, &found.shared),
        common_callers: group_refs(graph, &found.common_callers),
        steps,
        districts: districts(graph, &ready),
        lines: lines
            .iter()
            .filter_map(|one| line(graph, &ready, one, &selection))
            .map(|mut line| {
                line.lanes.iter_mut().for_each(|lane| lane.affected = on_route);
                line
            })
            .collect(),
        buildings: buildings(graph, &ready, copy.holds(), &selection)
            .into_iter()
            .map(|one| ViewBuilding { state: if on_route { BuildingState::Affected } else { one.state }, ..one })
            .collect(),
        flows: flows.iter().filter_map(|flow| graph.flow(*flow)).map(flow_ref).collect(),
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TargetQuery {
    /// The start of the route. Finds where it can go.
    #[param(value_type = Option<String>)]
    pub from: Option<AssetId>,
    /// The end of the route. Finds where it can start.
    #[param(value_type = Option<String>)]
    pub to: Option<AssetId>,
    #[serde(default)]
    pub q: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub asset: GroupRef,
    /// The number of steps. `None` when there is no route in this direction.
    pub steps: Option<u32>,
    /// There is a route, but it runs the other way.
    pub reversed: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Targets {
    /// Connected assets first, nearest first. At most 20.
    pub items: Vec<Target>,
    pub fit: Fit,
    /// How many assets fit what was typed.
    pub total: u32,
    /// How many assets are connected in this direction.
    pub connected: u32,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// What a person can choose for the other end of a route
#[utoipa::path(get, path = "/api/routes/targets", tag = "Routes", params(TargetQuery),
    responses((status = 200, body = Targets), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn targets(_: Viewer, seen: Seen, query: Result<Query<TargetQuery>, QueryRejection>) -> Answer<Targets> {
    let Query(query) = query?;
    let copy = seen.copy;
    let graph = &copy.graph;
    let asked = cleaned(&query.q);
    let words = text::search_words(&asked);
    let typed = text::search_form(asked.trim());
    let (end, way) = match (query.from, query.to) {
        (Some(from), None) => (Some(copy.find(from).ok_or_else(gone)?), Way::Ahead),
        (None, Some(to)) => (Some(copy.find(to).ok_or_else(gone)?), Way::Back),
        // Neither end is chosen yet, so any asset fits.
        (None, None) => (None, Way::Ahead),
        (Some(_), Some(_)) => return Err(ApiError::bad_input("two_ends", "Name only one end of the route.")),
    };
    let other_way = if way == Way::Ahead { Way::Back } else { Way::Ahead };
    let near = end.map(|end| routes::connected(graph, end, way)).unwrap_or_default();
    let against = end.map(|end| routes::connected(graph, end, other_way)).unwrap_or_default();
    let can_be = |ix: &Ix| Some(*ix) != end && graph.group(*ix).is_some_and(|group| !group.is_missing());
    // Before anyone types, only connected assets are shown.
    let fits = |ix: &Ix| if words.is_empty() && end.is_some() { near.contains_key(ix) } else { copy.fits(*ix, &words) };
    let mut fit = Fit::Words;
    let mut at_address = at_address(&copy, &asked);
    let mut found: Vec<Ix> = match at_address {
        Some(_) => Vec::new(),
        None => graph.groups().map(|(ix, _)| ix).filter(can_be).filter(fits).collect(),
    };
    if found.is_empty() && !words.is_empty() {
        let (how, groups, _) = at_address.take().unwrap_or_else(|| nearly(&copy, &asked));
        fit = how;
        found = groups.into_iter().filter(can_be).collect();
    }
    let written = search::written(&copy, &asked);
    let mut all: Vec<_> = found
        .into_iter()
        .filter_map(|ix| Some((ix, graph.group(ix)?)))
        .map(|(ix, group)| {
            let name = copy.search_name(ix);
            let rank = if typed.is_empty() {
                0
            } else if name == typed || Some(ix) == written {
                1
            } else if name.starts_with(&typed) {
                2
            } else {
                3
            };
            let steps = near.get(&ix).copied();
            let back = against.get(&ix).copied();
            // Connected first, then the ones that only work the other way round, then the rest.
            let far = steps.map_or_else(|| back.map_or((2, 0), |back| (1, back)), |steps| (0, steps));
            (
                (if rank == 1 { 0 } else { 1 }, far.0, if rank == 0 { 0 } else { rank }, far.1, ix),
                group,
                steps,
                back.is_some(),
            )
        })
        .collect();
    let total = all.len() as u32;
    all.sort_by_key(|(order, ..)| *order);
    Ok(Json(Targets {
        items: all
            .into_iter()
            .take(TARGETS)
            .map(|(_, group, steps, back)| Target {
                asset: group_ref(graph, group),
                steps,
                reversed: steps.is_none() && back,
            })
            .collect(),
        fit,
        total,
        connected: near.len() as u32,
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}
