//! Teams, and lists of what they own.

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
};
use petak_core::{ids::TeamId, text};
use petak_store::Reach;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::{Admin, Viewer},
    dto::{GroupRef, ListQuery, Page, checked_link, cleaned, group_ref, page, page_size},
    error::{Answer, ApiError, ErrorBody},
    routes::views::team_sizes,
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamItem {
    #[schema(value_type = String)]
    pub id: TeamId,
    pub name: String,
    pub channel: Option<String>,
    pub link: Option<String>,
    pub assets: u64,
    pub groups: u32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TeamList {
    pub items: Vec<TeamItem>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TeamInput {
    pub name: String,
    /// Where to reach the team, such as `#team-payment`.
    pub channel: Option<String>,
    /// Where a click on that leads: an `http` or `https` address, without a password.
    pub link: Option<String>,
}

/// A group in a list, with how much it holds up.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupItem {
    #[serde(flatten)]
    pub group: GroupRef,
    /// Assets that are affected when it fails.
    pub holds_assets: u64,
    pub holds_groups: u32,
}

impl TeamInput {
    fn checked(&self) -> Result<(String, Option<String>, Option<String>), ApiError> {
        let name = cleaned(&self.name, 80)
            .ok_or_else(|| ApiError::bad_input("bad_name", "Give the team a name of up to 80 characters."))?;
        let channel = match self.channel.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(channel) => Some(cleaned(channel, 120).ok_or_else(|| {
                ApiError::bad_input("bad_channel", "The place to reach a team can have up to 120 characters.")
            })?),
        };
        let link = self.link.as_deref().map(str::trim).filter(|link| !link.is_empty()).map(checked_link).transpose()?;
        Ok((name, channel, link))
    }
}

fn error(error: petak_store::StoreError) -> ApiError {
    ApiError::store(
        error,
        ("team_not_found", "This team does not exist any more."),
        ("team_exists", "Another team already has this name."),
    )
}

/// Every team, with how much it owns
#[utoipa::path(get, path = "/api/teams", tag = "Teams", responses((status = 200, body = TeamList)))]
pub async fn list(_: Viewer, State(app): State<App>) -> Answer<TeamList> {
    let copy = app.copy();
    let sizes = team_sizes(&copy.graph);
    let items = copy
        .graph
        .teams()
        .map(|(ix, team)| {
            let (assets, groups) = sizes.get(&Some(ix)).copied().unwrap_or_default();
            TeamItem {
                id: team.id,
                name: team.name.to_string(),
                channel: team.channel.as_deref().map(str::to_owned),
                link: team.link.as_deref().map(str::to_owned),
                assets,
                groups,
            }
        })
        .collect();
    Ok(Json(TeamList { items }))
}

/// Create a team
#[utoipa::path(post, path = "/api/teams", tag = "Teams", request_body = TeamInput,
    responses((status = 201, body = TeamItem), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    Admin(person): Admin,
    State(app): State<App>,
    body: Result<Json<TeamInput>, JsonRejection>,
) -> Result<(StatusCode, Json<TeamItem>), ApiError> {
    let (name, channel, link) = body?.checked()?;
    let reach = Reach { channel: channel.as_deref(), link: link.as_deref() };
    let id = app.store().create_team(&name, reach, person.actor(), now()).await.map_err(error)?;
    app.refresh().await?;
    Ok((StatusCode::CREATED, Json(TeamItem { id, name, channel, link, assets: 0, groups: 0 })))
}

/// Rename a team, or change where to reach it
#[utoipa::path(patch, path = "/api/teams/{id}", tag = "Teams", params(("id" = String, Path)), request_body = TeamInput,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn change(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<TeamId>, PathRejection>,
    body: Result<Json<TeamInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    let (name, channel, link) = body?.checked()?;
    let reach = Reach { channel: channel.as_deref(), link: link.as_deref() };
    app.store().change_team(id, &name, reach, person.actor(), now()).await.map_err(error)?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete a team. Its rules go with it, and what it owned is worked out again
#[utoipa::path(delete, path = "/api/teams/{id}", tag = "Teams", params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn remove(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<TeamId>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    app.store().delete_team(id, person.actor(), now()).await.map_err(error)?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Every group of a team as a list, highest impact first
#[utoipa::path(get, path = "/api/teams/{id}/groups", tag = "Teams", params(("id" = String, Path), ListQuery),
    responses((status = 200, body = Page<GroupItem>), (status = 404, body = ErrorBody)))]
pub async fn groups(
    _: Viewer,
    State(app): State<App>,
    id: Result<Path<TeamId>, PathRejection>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Answer<Page<GroupItem>> {
    let (Path(id), Query(query)) = (id?, query?);
    let copy = app.copy();
    let graph = &copy.graph;
    let team = graph
        .find_team(id)
        .ok_or_else(|| ApiError::not_found("team_not_found", "This team does not exist any more."))?;
    let words = text::search_words(&query.q);
    let mut all: Vec<_> = graph
        .owned_by(Some(team))
        .filter_map(|ix| Some((copy.holds_of(ix), ix, graph.group(ix)?)))
        .filter(|(_, ix, _)| copy.fits(*ix, &words))
        .collect();
    all.sort_by_key(|(holds, ix, _)| (std::cmp::Reverse(*holds), *ix));
    Ok(Json(page(all, query.cursor.as_deref(), page_size(query.limit), copy.pulse.into(), |(holds, _, group)| {
        GroupItem { group: group_ref(graph, group), holds_assets: holds.assets, holds_groups: holds.groups }
    })))
}
