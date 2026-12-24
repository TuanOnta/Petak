//! Flows, and connections that people add by hand.

use axum::{
    Json,
    extract::{
        Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::StatusCode,
};
use petak_core::{
    graph::EdgeInput,
    ids::{AssetId, EdgeId, FlowId},
    snapshot::Evidence,
    types::EdgeKind,
};
use petak_store::{FlowRow, NewEdge, NewFlow, StoreError};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::{Editor, Person, Viewer},
    dto::cleaned,
    error::{Answer, ApiError, ErrorBody},
};

const EDGES: usize = 5_000;
/// The most connections that one request adds.
const BATCH: usize = 200;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowItem {
    #[schema(value_type = String)]
    pub id: FlowId,
    pub name: String,
    /// Place in the line palette, 0 to 3.
    pub color: u8,
    /// The connections it runs along.
    #[schema(value_type = Vec<String>)]
    pub edges: Vec<EdgeId>,
}

impl From<FlowRow> for FlowItem {
    fn from(row: FlowRow) -> Self {
        Self { id: row.id, name: row.name, color: row.color.try_into().unwrap_or_default(), edges: row.edges }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FlowList {
    pub items: Vec<FlowItem>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FlowInput {
    pub name: String,
    /// 0 to 3.
    pub color: u8,
    #[schema(value_type = Vec<String>)]
    pub edges: Vec<EdgeId>,
}

impl FlowInput {
    fn checked(self) -> Result<NewFlow, ApiError> {
        let name = cleaned(&self.name, 40)
            .ok_or_else(|| ApiError::bad_input("bad_name", "Give the flow a name of up to 40 characters."))?;
        if self.color > 3 {
            return Err(ApiError::bad_input("bad_color", "Choose one of the four colours."));
        }
        if self.edges.is_empty() || self.edges.len() > EDGES {
            return Err(ApiError::bad_input("no_connections", "A flow needs at least one connection."));
        }
        Ok(NewFlow { name, color: i16::from(self.color), edges: self.edges })
    }
}

fn flow_error(error: StoreError) -> ApiError {
    ApiError::store(
        error,
        ("flow_not_found", "This flow or one of its connections does not exist any more."),
        ("flow_exists", "Another flow already has this name."),
    )
}

/// Every flow
#[utoipa::path(get, path = "/api/flows", tag = "Flows", responses((status = 200, body = FlowList)))]
pub async fn list(_: Viewer, State(app): State<App>) -> Answer<FlowList> {
    Ok(Json(FlowList { items: app.store().flows().await?.into_iter().map(FlowItem::from).collect() }))
}

/// Name a business journey, such as Checkout
#[utoipa::path(post, path = "/api/flows", tag = "Flows", request_body = FlowInput,
    responses((status = 201, body = FlowItem), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    Editor(person): Editor,
    State(app): State<App>,
    body: Result<Json<FlowInput>, JsonRejection>,
) -> Result<(StatusCode, Json<FlowItem>), ApiError> {
    let flow = body?.0.checked()?;
    let id = app.store().create_flow(&flow, person.actor(), now()).await.map_err(flow_error)?;
    app.refresh().await?;
    let color = flow.color.try_into().unwrap_or_default();
    Ok((StatusCode::CREATED, Json(FlowItem { id, name: flow.name, color, edges: flow.edges })))
}

/// Change a flow
#[utoipa::path(patch, path = "/api/flows/{id}", tag = "Flows", params(("id" = String, Path)), request_body = FlowInput,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn change(
    Editor(person): Editor,
    State(app): State<App>,
    id: Result<Path<FlowId>, PathRejection>,
    body: Result<Json<FlowInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    app.store().change_flow(id, &body?.0.checked()?, person.actor(), now()).await.map_err(flow_error)?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete a flow. Its connections stay
#[utoipa::path(delete, path = "/api/flows/{id}", tag = "Flows", params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn remove(
    Editor(person): Editor,
    State(app): State<App>,
    id: Result<Path<FlowId>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    app.store().delete_flow(id, person.actor(), now()).await.map_err(flow_error)?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How a person describes a connection.
#[derive(Clone, Copy, Debug, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Calls,
    Uses,
    RunsOn,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInput {
    /// The asset that needs the other one.
    #[schema(value_type = String)]
    pub from: AssetId,
    #[schema(value_type = String)]
    pub to: AssetId,
    pub kind: ConnectionKind,
    /// Such as `HTTPS 443`.
    pub over: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Created {
    pub id: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConnectionInputs {
    pub items: Vec<ConnectionInput>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedAll {
    /// In the order of the request.
    pub ids: Vec<String>,
}

/// What a person wrote, as a connection that can be saved.
fn checked(input: ConnectionInput, person: &Person) -> Result<NewEdge, ApiError> {
    if input.from == input.to {
        return Err(ApiError::bad_input("same_asset", "An asset cannot be connected to itself."));
    }
    let over = match input.over.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(over) => {
            Some(cleaned(over, 60).ok_or_else(|| ApiError::bad_input("bad_over", "Use up to 60 characters."))?)
        }
    };
    let kind = match input.kind {
        ConnectionKind::Calls => EdgeKind::Calls,
        ConnectionKind::Uses => EdgeKind::Uses,
        ConnectionKind::RunsOn => EdgeKind::RunsOn,
    };
    let evidence = Evidence { over, found_in: Some(format!("Added by {}", person.name)), object: None };
    Ok(NewEdge { from: input.from, to: input.to, kind, evidence })
}

async fn add(app: &App, person: &Person, inputs: Vec<ConnectionInput>) -> Result<Vec<EdgeId>, ApiError> {
    let edges = inputs.into_iter().map(|input| checked(input, person)).collect::<Result<Vec<_>, _>>()?;
    let ids = app.store().add_edges(&edges, person.actor(), now()).await.map_err(|error| {
        ApiError::store(
            error,
            ("asset_not_found", "One of these assets does not exist any more, or it belongs to a group."),
            ("connection_exists", "Someone already added this connection."),
        )
    })?;
    let added: Vec<EdgeInput> = ids
        .iter()
        .zip(&edges)
        .map(|(id, edge)| EdgeInput { id: *id, from: edge.from, to: edge.to, kind: edge.kind, flows: Vec::new() })
        .collect();
    app.patch_connections(|graph| graph.with_edges(&added, &[])).await?;
    Ok(ids)
}

/// Add a connection that no source can see
#[utoipa::path(post, path = "/api/edges", tag = "Connections", request_body = ConnectionInput,
    responses((status = 201, body = Created), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn connect(
    Editor(person): Editor,
    State(app): State<App>,
    body: Result<Json<ConnectionInput>, JsonRejection>,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    let Json(input) = body?;
    let ids = add(&app, &person, vec![input]).await?;
    Ok((StatusCode::CREATED, Json(Created { id: ids.first().map(EdgeId::to_string).unwrap_or_default() })))
}

/// Add several connections at once. All of them are saved, or none
#[utoipa::path(post, path = "/api/edges/batch", tag = "Connections", request_body = ConnectionInputs,
    responses((status = 201, body = CreatedAll), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn connect_all(
    Editor(person): Editor,
    State(app): State<App>,
    body: Result<Json<ConnectionInputs>, JsonRejection>,
) -> Result<(StatusCode, Json<CreatedAll>), ApiError> {
    let Json(ConnectionInputs { items }) = body?;
    if items.is_empty() || items.len() > BATCH {
        return Err(ApiError::bad_input("bad_batch", format!("Add between 1 and {BATCH} connections at once.")));
    }
    let ids = add(&app, &person, items).await?;
    Ok((StatusCode::CREATED, Json(CreatedAll { ids: ids.iter().map(EdgeId::to_string).collect() })))
}

/// Remove a connection that a person added
#[utoipa::path(delete, path = "/api/edges/{id}", tag = "Connections", params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn disconnect(
    Editor(person): Editor,
    State(app): State<App>,
    id: Result<Path<EdgeId>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    let missing = (
        "connection_not_found",
        "Only a connection that a person added can be removed. The others come from their source.",
    );
    app.store()
        .remove_edge(id, person.actor(), now())
        .await
        .map_err(|error| ApiError::store(error, missing, missing))?;
    app.patch_connections(|graph| graph.with_edges(&[], &[id])).await?;
    Ok(StatusCode::NO_CONTENT)
}
