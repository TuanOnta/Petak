//! Shapes that several answers share.

use petak_core::{
    graph::{Flow, Graph, Group, Ix, TeamIx},
    ids::{AssetId, FlowId, TeamId},
    types::AssetType,
};
use petak_store::Pulse;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::error::ApiError;

/// The most items on one page of a list.
pub const MOST: u32 = 200;
pub const PAGE: u32 = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamRef {
    #[schema(value_type = String)]
    pub id: TeamId,
    pub name: String,
    /// Where to reach the team, such as `#team-payment`.
    pub channel: Option<String>,
    /// Where a click on that leads.
    pub link: Option<String>,
}

/// What one member of a group is called.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Unit {
    pub one: String,
    pub many: String,
}

/// A group, with what a person needs to recognise it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupRef {
    #[schema(value_type = String)]
    pub id: AssetId,
    pub name: String,
    /// An ID from the icon list, or `unknown`.
    #[serde(rename = "type")]
    pub type_id: String,
    pub type_name: String,
    /// An ID from the technology list, when it is known.
    pub technology: Option<String>,
    pub namespace: Option<String>,
    /// Where it is, when others have the same name: its namespace, its source, or both.
    pub within: Option<String>,
    /// `None` means no owner.
    pub team: Option<TeamRef>,
    /// How many assets it stands for. Zero when it is missing.
    pub assets: u64,
    pub unit: Unit,
    #[serde(with = "time::serde::rfc3339::option")]
    pub missing_since: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowRef {
    #[schema(value_type = String)]
    pub id: FlowId,
    pub name: String,
    /// Place in the line palette, 0 to 3.
    pub color: u8,
}

/// The team view that explains an asset best.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViewRef {
    /// `None` is the view of everything without an owner.
    #[schema(value_type = Option<String>)]
    pub team_id: Option<TeamId>,
    pub name: String,
}

/// Which graph an answer comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    pub graph_version: i64,
    /// When the last sync finished. `None` before the first one.
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

impl From<Pulse> for Stamp {
    fn from(pulse: Pulse) -> Self {
        Self { graph_version: pulse.version, synced_at: pulse.synced_at }
    }
}

/// One page of a list, with the graph it comes from.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Page<T: ToSchema> {
    pub items: Vec<T>,
    /// Send it back as `cursor` for the next page.
    pub next: Option<String>,
    pub total: u64,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

pub const NO_OWNER: &str = "No owner";

pub fn unit(asset_type: &AssetType) -> Unit {
    let (one, many) = asset_type.unit();
    Unit { one: one.to_owned(), many: many.to_owned() }
}

pub fn team_ref(graph: &Graph, team: Option<TeamIx>) -> Option<TeamRef> {
    graph.team(team?).map(|team| TeamRef {
        id: team.id,
        name: team.name.to_string(),
        channel: team.channel.as_deref().map(str::to_owned),
        link: team.link.as_deref().map(str::to_owned),
    })
}

pub fn view_ref(graph: &Graph, team: Option<TeamIx>) -> ViewRef {
    let team = team.and_then(|team| graph.team(team));
    ViewRef { team_id: team.map(|team| team.id), name: team.map_or(NO_OWNER, |team| &team.name).to_owned() }
}

pub fn group_ref(graph: &Graph, group: &Group) -> GroupRef {
    GroupRef {
        id: group.id,
        name: group.name.to_string(),
        type_id: group.asset_type.id().to_owned(),
        type_name: group.asset_type.name().to_owned(),
        technology: group.technology.map(|known| known.id().to_owned()),
        namespace: group.namespace.as_deref().map(str::to_owned),
        within: graph.find(group.id).and_then(|ix| graph.within(ix)),
        team: team_ref(graph, group.team),
        assets: group.assets(),
        unit: unit(&group.asset_type),
        missing_since: group.missing_since,
    }
}

pub fn group_refs<'a>(graph: &Graph, groups: impl IntoIterator<Item = &'a Ix>) -> Vec<GroupRef> {
    groups.into_iter().filter_map(|ix| graph.group(*ix)).map(|group| group_ref(graph, group)).collect()
}

pub fn flow_ref(flow: &Flow) -> FlowRef {
    FlowRef { id: flow.id, name: flow.name.to_string(), color: flow.color }
}

/// How many items were asked for, within what is allowed.
pub fn page_size(asked: Option<u32>) -> usize {
    asked.unwrap_or(PAGE).clamp(1, MOST) as usize
}

/// Cuts one page out of a list that is already in memory. The cursor is the place where the page starts.
pub fn page<T, U: ToSchema>(
    all: Vec<T>,
    cursor: Option<&str>,
    limit: usize,
    stamp: Stamp,
    show: impl FnMut(T) -> U,
) -> Page<U> {
    let total = all.len();
    let start = cursor.and_then(|cursor| cursor.parse::<usize>().ok()).unwrap_or_default().min(total);
    let next = (start + limit < total).then(|| (start + limit).to_string());
    Page {
        items: all.into_iter().skip(start).take(limit).map(show).collect(),
        next,
        total: total as u64,
        graph_version: stamp.graph_version,
        synced_at: stamp.synced_at,
    }
}

/// The team that a filter names: a team, `nobody` for everything without an owner, or no filter at all.
pub fn chosen_team(graph: &Graph, team: Option<&str>) -> Result<Option<Option<TeamIx>>, ApiError> {
    match team {
        None | Some("") => Ok(None),
        Some("nobody") => Ok(Some(None)),
        Some(id) => {
            let found = id.parse::<TeamId>().ok().and_then(|id| graph.find_team(id));
            let gone = || ApiError::not_found("team_not_found", "This team does not exist any more.");
            found.map(|team| Some(Some(team))).ok_or_else(gone)
        }
    }
}

const LONGEST_LINK: usize = 2_000;

/// An address that a browser can open, in one way of writing it.
pub fn checked_link(link: &str) -> Result<String, ApiError> {
    let bad = |message: &str| ApiError::bad_input("bad_link", message);
    let url = Url::parse(link)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host() && link.len() <= LONGEST_LINK)
        .ok_or_else(|| bad("Write the whole address, such as https://wiki.example/payment."))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad("Leave the name and the password out of the address. Everyone who signs in can read it."));
    }
    Ok(url.into())
}

/// Text from a person: without spaces around it, and with a limit.
pub fn cleaned(text: &str, longest: usize) -> Option<String> {
    let text = text.trim();
    let good = !text.is_empty() && text.chars().count() <= longest && !text.chars().any(char::is_control);
    good.then(|| text.to_owned())
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TeamQuery {
    /// The ID of a team, or `nobody` for everything without an owner.
    pub team: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    /// Only items that hold every word.
    #[serde(default)]
    pub q: String,
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}
