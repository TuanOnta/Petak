//! Where collectors send what they see.

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use petak_core::snapshot::{End, Snapshot};
use petak_store::StoreError;
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::Collector,
    error::{Answer, ApiError, ErrorBody},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct Received {
    /// False when something could not be read, or when there were far fewer assets than last time.
    pub complete: bool,
    pub seen: u32,
    pub added: u32,
    pub missing: u32,
    pub problems: Vec<String>,
}

/// Send everything a collector can see. Only the token of a source works here
#[utoipa::path(post, path = "/api/ingest/snapshot", tag = "Collector", security(("source_token" = [])),
    request_body(content = Object, description = "A snapshot. gzip is welcome"),
    responses((status = 200, body = Received), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 409, body = ErrorBody), (status = 413, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn snapshot(
    Collector(source): Collector,
    State(app): State<App>,
    body: Result<Json<Snapshot>, JsonRejection>,
) -> Answer<Received> {
    let Json(snapshot) = body?;
    // One source must not say anything about the assets of another.
    let foreign = |end: &End| matches!(end, End::Other(_));
    if snapshot.edges.iter().any(|edge| foreign(&edge.from) || foreign(&edge.to))
        || snapshot.assets.iter().any(|asset| asset.team.is_some())
    {
        return Err(ApiError::bad_input("not_yours", "A collector can only send what it sees in its own cluster."));
    }
    let done = app.store().sync(source, snapshot, now()).await.map_err(|error| match error {
        StoreError::NotFound => ApiError::not_allowed("This source was deleted."),
        StoreError::Database(_)
        | StoreError::Migrate(_)
        | StoreError::Unreadable(_)
        | StoreError::Taken
        | StoreError::Busy => error.into(),
    })?;
    app.refresh().await?;
    tracing::info!(%source, seen = done.seen, complete = done.complete, "a snapshot was saved");
    Ok(Json(Received {
        complete: done.complete,
        seen: done.seen,
        added: done.added,
        missing: done.missing,
        problems: done.problems,
    }))
}
