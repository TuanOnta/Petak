//! One team, its groups, and the groups they touch.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::{
    Json,
    extract::{
        Path, Query,
        rejection::{PathRejection, QueryRejection},
    },
};
use petak_core::{
    graph::{FlowIx, Graph, Ix, TeamIx},
    ids::{AssetId, FlowId, TeamId},
    impact::{Holds, Start, Walker},
    view::{Building, Line, Owner, Part, View, Weight},
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{Copy, Seen},
    auth::Viewer,
    dto::{FlowRef, GroupRef, NO_OWNER, TeamRef, Unit, ViewRef, flow_ref, group_ref, team_ref, unit, view_ref},
    error::{Answer, ApiError, ErrorBody},
};

/// How many names one team in "who to call" lists at most.
const CALL_NAMES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BuildingState {
    Normal,
    /// It is affected when the selected asset fails.
    Affected,
    Selected,
}

/// What a combined building opens.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Combined {
    /// Send it back as `part` to see only what is inside.
    pub part: String,
    /// The name in fewer letters, such as "12 in Merchant".
    pub label: String,
    pub groups: u32,
    /// Too many to draw, so it opens a list.
    pub opens_list: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewBuilding {
    /// The ID of the asset, or the part of a combined building.
    pub id: String,
    pub name: String,
    /// Where it is, when another building on this map has the same name.
    pub within: Option<String>,
    #[serde(rename = "type")]
    pub type_id: String,
    pub type_name: String,
    /// On a map with little room, a workload also stands for what belongs to it, such as the Service with the same name.
    /// These are the names of the types, each one once.
    pub with: Vec<String>,
    /// An ID from the technology list, when it is known.
    pub technology: Option<String>,
    /// The ID of its district.
    pub district: String,
    /// How many assets it stands for.
    pub assets: u64,
    pub unit: Unit,
    /// How many groups are affected when it fails. This decides the height.
    pub affected_groups: u32,
    pub state: BuildingState,
    /// Steps from the selected asset, when it is affected.
    pub distance: Option<u32>,
    pub combined: Option<Combined>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub missing_since: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewDistrict {
    /// The ID of the team, or `nobody`.
    pub id: String,
    pub name: String,
    pub team: Option<TeamRef>,
}

/// One coloured line. An edge has one for every flow, or a single white one.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Lane {
    #[schema(value_type = Option<String>)]
    pub flow_id: Option<FlowId>,
    /// A failure of the selected asset travels along it.
    pub affected: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewLine {
    /// The IDs of two buildings. `from` needs `to`.
    pub from: String,
    pub to: String,
    pub lanes: Vec<Lane>,
    /// False for the lines that matter least when combined buildings have more than 80. The map leaves them out.
    pub drawn: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupName {
    #[schema(value_type = String)]
    pub id: AssetId,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CallTeam {
    /// `None` means that nobody owns these groups, so there is nobody to call.
    pub team: Option<TeamRef>,
    pub distance: u32,
    /// How many affected assets it owns.
    pub asset_count: u64,
    /// How many affected things it owns. A workload and a Service with the same name next to it are one.
    pub group_count: u32,
    /// The nearest ones.
    pub groups: Vec<GroupName>,
}

/// A group that loses some of its members, but is not affected.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Partly {
    pub group: GroupRef,
    pub lost: u32,
    pub members: u32,
}

/// What the selected asset holds up.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewImpact {
    pub asset: GroupRef,
    pub asset_count: u64,
    pub group_count: u32,
    /// Affected groups that this view does not show.
    pub outside: u32,
    /// Nearest first.
    pub teams: Vec<CallTeam>,
    pub partly_hosted: Vec<Partly>,
    /// Another team view that shows more of the affected groups.
    pub better_view: Option<ViewRef>,
    /// It runs software, but no source says what it calls. A person can add that.
    pub calls_unknown: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PartRef {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamView {
    /// `None` is the view of everything without an owner.
    pub team: Option<TeamRef>,
    pub name: String,
    /// Set when only the inside of one combined building is shown.
    pub part: Option<PartRef>,
    pub districts: Vec<ViewDistrict>,
    /// Never more than 40.
    pub buildings: Vec<ViewBuilding>,
    pub lines: Vec<ViewLine>,
    pub flows: Vec<FlowRef>,
    pub impact: Option<ViewImpact>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ViewQuery {
    /// The selected asset.
    #[param(value_type = Option<String>)]
    pub asset: Option<AssetId>,
    /// Only the inside of this combined building.
    pub part: Option<String>,
}

pub fn district_id(graph: &Graph, team: Owner) -> String {
    team.and_then(|team| graph.team(team)).map_or_else(|| "nobody".to_owned(), |team| team.id.to_string())
}

pub fn districts(graph: &Graph, buildings: &[Building]) -> Vec<ViewDistrict> {
    let teams: BTreeSet<Owner> = buildings.iter().map(|building| building.team).collect();
    teams
        .into_iter()
        .map(|team| ViewDistrict {
            id: district_id(graph, team),
            name: team.and_then(|team| graph.team(team)).map_or(NO_OWNER, |team| &team.name).to_owned(),
            team: team_ref(graph, team),
        })
        .collect()
}

fn building_id(graph: &Graph, building: &Building) -> String {
    match &building.part {
        Some(part) => part.to_string(),
        None => building
            .groups
            .first()
            .and_then(|ix| graph.group(*ix))
            .map(|group| group.id.to_string())
            .unwrap_or_default(),
    }
}

/// What is selected, and what is affected by it.
#[derive(Default)]
pub struct Selection {
    pub selected: Option<Ix>,
    /// Every affected group, with its distance.
    pub hit: HashMap<Ix, u32>,
}

impl Selection {
    fn new(graph: &Graph, selected: Ix) -> Self {
        let hit = Walker::new(graph)
            .walk(Start::Group(selected))
            .iter()
            .map(|affected| (affected.group, affected.distance))
            .collect();
        Self { selected: Some(selected), hit }
    }

    /// The failure travels along this link.
    fn carries(&self, from: Ix, to: Ix) -> bool {
        self.hit.contains_key(&from) && (self.hit.contains_key(&to) || self.selected == Some(to))
    }
}

pub fn buildings(graph: &Graph, all: &[Building], holds: &[Holds], selection: &Selection) -> Vec<ViewBuilding> {
    // The Service in front of a workload has the same name at the same place, and its shape tells it apart.
    let there: Vec<Ix> =
        all.iter().filter(|one| one.part.is_none()).filter_map(|one| one.groups.first()).copied().collect();
    let within = |one: &Building| one.groups.first().and_then(|ix| graph.within_these(*ix, &there));
    all.iter()
        .map(|one| ViewBuilding {
            within: if one.part.is_none() { within(one) } else { None },
            ..building(graph, one, holds, selection)
        })
        .collect()
}

fn building(graph: &Graph, one: &Building, holds: &[Holds], selection: &Selection) -> ViewBuilding {
    // An application looks like the workload, which is the first of its groups.
    let looks = if one.part.is_none() { 1 } else { usize::MAX };
    let groups = || one.groups.iter().take(looks).filter_map(|ix| graph.group(*ix));
    let first = groups().next();
    let distance = one.groups.iter().filter_map(|ix| selection.hit.get(ix)).min().copied();
    let state =
        if one.part.is_none() && selection.selected.is_some() && one.groups.first().copied() == selection.selected {
            BuildingState::Selected
        } else if distance.is_some() {
            BuildingState::Affected
        } else {
            BuildingState::Normal
        };
    let same_type = groups().all(|group| Some(&group.asset_type) == first.map(|first| &first.asset_type));
    ViewBuilding {
        id: building_id(graph, one),
        name: graph.part_name(one),
        within: None,
        with: one
            .groups
            .iter()
            .skip(looks)
            .filter_map(|ix| graph.group(*ix))
            .map(|group| group.asset_type.name())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        // A mix of types is shown as a plain group of assets.
        type_id: if same_type { first.map_or("unknown", |group| group.asset_type.id()) } else { "asset-group" }
            .to_owned(),
        type_name: if same_type {
            first.map_or("Unknown type", |group| group.asset_type.name())
        } else {
            "Group of assets"
        }
        .to_owned(),
        technology: if one.part.is_none() {
            first.and_then(|group| group.technology).map(|known| known.id().to_owned())
        } else {
            None
        },
        district: district_id(graph, one.team),
        assets: groups().map(|group| group.assets()).sum(),
        unit: match first {
            Some(group) if same_type => unit(&group.asset_type),
            Some(_) | None => Unit { one: "asset".to_owned(), many: "assets".to_owned() },
        },
        affected_groups: one
            .groups
            .iter()
            .filter_map(|ix| holds.get(graph.place(*ix)))
            .map(|holds| holds.groups)
            .max()
            .unwrap_or_default(),
        state,
        distance,
        combined: one.part.as_ref().map(|part| Combined {
            part: part.to_string(),
            label: graph.part_label(one),
            groups: one.groups.len() as u32,
            opens_list: *part == Part::Rest,
        }),
        missing_since: if one.part.is_none() { first.and_then(|group| group.missing_since) } else { None },
    }
}

/// Whether the failure of the selected asset travels along a line.
fn is_affected(graph: &Graph, line: &Line<'_>, selection: &Selection) -> bool {
    line.links.iter().any(|link| graph.spreads_along(link) && selection.carries(link.from, link.to))
}

pub fn line(graph: &Graph, buildings: &[Building], line: &Line<'_>, selection: &Selection) -> Option<ViewLine> {
    let affected = is_affected(graph, line, selection);
    let flows: BTreeSet<FlowIx> = line.links.iter().flat_map(|link| link.flows()).collect();
    // Flows that end at the selected asset. On a shared line, only those carry the failure.
    let ending: BTreeSet<FlowIx> =
        selection.selected.map(|ix| graph.needed_by(ix).flat_map(|link| link.flows()).collect()).unwrap_or_default();
    let shared = flows.len() > 1 && flows.iter().any(|flow| ending.contains(flow));
    let lanes = if flows.is_empty() {
        vec![Lane { flow_id: None, affected }]
    } else {
        flows
            .iter()
            .filter_map(|flow| {
                let id = graph.flow(*flow)?.id;
                Some(Lane { flow_id: Some(id), affected: affected && (!shared || ending.contains(flow)) })
            })
            .collect()
    };
    Some(ViewLine {
        from: building_id(graph, buildings.get(line.from)?),
        to: building_id(graph, buildings.get(line.to)?),
        lanes,
        drawn: true,
    })
}

/// The lines of a view, with a note on the ones that would only make a crowded map harder to read.
fn lines(graph: &Graph, view: &View<'_>, selection: &Selection) -> Vec<ViewLine> {
    let shown = view.drawn(|line| Weight {
        selected: line.links.iter().any(|link| [Some(link.from), Some(link.to)].contains(&selection.selected)),
        affected: is_affected(graph, line, selection),
        flow: line.links.iter().any(|link| !link.flows().is_empty()),
        links: line.links.len(),
    });
    let ready = view.lines.iter().zip(shown);
    ready.filter_map(|(one, drawn)| Some(ViewLine { drawn, ..line(graph, &view.buildings, one, selection)? })).collect()
}

fn flows(graph: &Graph, view: &View<'_>) -> Vec<FlowRef> {
    let used: BTreeSet<FlowIx> = view.lines.iter().flat_map(|line| &line.links).flat_map(|link| link.flows()).collect();
    used.iter().filter_map(|flow| graph.flow(*flow)).map(flow_ref).collect()
}

/// The teams to call, with the names of their affected groups.
pub fn call_teams(graph: &Graph, impact: &petak_core::impact::Impact) -> Vec<CallTeam> {
    impact
        .teams
        .iter()
        .map(|team| {
            let things = graph.by_name_once(&team.groups);
            let named = things.get(..CALL_NAMES).unwrap_or(&things);
            CallTeam {
                team: team_ref(graph, team.team),
                distance: team.distance,
                asset_count: team.assets,
                group_count: things.len() as u32,
                groups: named
                    .iter()
                    .filter_map(|ix| graph.group(*ix))
                    .zip(graph.names(named))
                    .map(|(group, name)| GroupName { id: group.id, name })
                    .collect(),
            }
        })
        .collect()
}

pub fn partly(graph: &Graph, impact: &petak_core::impact::Impact) -> Vec<Partly> {
    impact
        .partly_hosted
        .iter()
        .take(CALL_NAMES)
        .filter_map(|partly| {
            Some(Partly {
                group: group_ref(graph, graph.group(partly.group)?),
                lost: partly.lost,
                members: partly.members,
            })
        })
        .collect()
}

fn impact(copy: &Copy, owner: Owner, part: Option<&Part>, selected: Ix, selection: &Selection) -> Option<ViewImpact> {
    let graph = &copy.graph;
    let impact = graph.impact(Start::Group(selected));
    let contents = graph.contents(owner, part);
    let shown = graph.shown_in(&contents, selected);
    let choice = graph.choose_view(selected);
    Some(ViewImpact {
        asset: group_ref(graph, graph.group(selected)?),
        asset_count: impact.asset_count,
        group_count: impact.groups.len() as u32,
        outside: (selection.hit.len() as u32).saturating_sub(shown),
        teams: call_teams(graph, &impact),
        partly_hosted: partly(graph, &impact),
        better_view: (choice.most_shown > shown && (choice.most != owner || part.is_some()))
            .then(|| view_ref(graph, choice.most)),
        calls_unknown: graph.calls_unknown(selected),
    })
}

fn view(copy: &Copy, owner: Owner, query: &ViewQuery) -> Result<TeamView, ApiError> {
    let graph = &copy.graph;
    let part = query
        .part
        .as_deref()
        .map(|part| {
            part.parse::<Part>()
                .map_err(|_| ApiError::bad_input("bad_part", "petak does not know this part of the map."))
        })
        .transpose()?;
    let selected = query
        .asset
        .map(|id| {
            graph.find(id).ok_or_else(|| ApiError::not_found("asset_not_found", "This asset does not exist any more."))
        })
        .transpose()?;
    let selection = selected.map(|ix| Selection::new(graph, ix)).unwrap_or_default();
    let holds = copy.holds();
    let view = graph.view(owner, part.as_ref(), selected, holds);
    let team = team_ref(graph, owner);
    let part = part.map(|part| {
        let groups = graph.contents(owner, Some(&part)).own;
        let team = groups.first().and_then(|ix| graph.group(*ix)).and_then(|group| group.team);
        let key = part.to_string();
        PartRef { key, name: graph.part_name(&Building { part: Some(part), team, groups }) }
    });
    Ok(TeamView {
        name: team.as_ref().map_or_else(|| NO_OWNER.to_owned(), |team| team.name.clone()),
        team,
        districts: districts(graph, &view.buildings),
        flows: flows(graph, &view),
        impact: selected.and_then(|ix| {
            let part = query.part.as_deref().and_then(|part| part.parse().ok());
            impact(copy, owner, part.as_ref(), ix, &selection)
        }),
        part,
        lines: lines(graph, &view, &selection),
        buildings: buildings(graph, &view.buildings, holds, &selection),
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    })
}

/// A team and what it touches, with what the selected asset holds up
#[utoipa::path(get, path = "/api/teams/{id}/view", tag = "Map", params(("id" = String, Path, description = "Team"), ViewQuery),
    responses((status = 200, body = TeamView), (status = 404, body = ErrorBody)))]
pub async fn team(
    _: Viewer,
    seen: Seen,
    id: Result<Path<TeamId>, PathRejection>,
    query: Result<Query<ViewQuery>, QueryRejection>,
) -> Answer<TeamView> {
    let (Path(id), Query(query)) = (id?, query?);
    let copy = seen.with(query.asset.as_slice())?;
    let team = copy
        .graph
        .find_team(id)
        .ok_or_else(|| ApiError::not_found("team_not_found", "This team does not exist any more."))?;
    Ok(Json(view(&copy, Some(team), &query)?))
}

/// Everything without an owner and what it touches
#[utoipa::path(get, path = "/api/unowned/view", tag = "Map", params(ViewQuery),
    responses((status = 200, body = TeamView), (status = 404, body = ErrorBody)))]
pub async fn unowned(_: Viewer, seen: Seen, query: Result<Query<ViewQuery>, QueryRejection>) -> Answer<TeamView> {
    let Query(query) = query?;
    let copy = seen.with(query.asset.as_slice())?;
    Ok(Json(view(&copy, None, &query)?))
}

/// The number of groups per team, for lists.
pub fn team_sizes(graph: &Graph) -> BTreeMap<Option<TeamIx>, (u64, u32)> {
    let mut sizes: BTreeMap<Option<TeamIx>, (u64, u32)> = BTreeMap::new();
    for (_, group) in graph.groups() {
        let (assets, groups) = sizes.entry(group.team).or_default();
        *assets += group.assets();
        *groups += 1;
    }
    sizes
}
