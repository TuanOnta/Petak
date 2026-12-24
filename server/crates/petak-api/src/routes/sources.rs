//! Where assets come from: clusters and files.

use std::collections::BTreeSet;

use axum::{
    Json,
    body::Bytes,
    extract::{
        Path, Query, State,
        rejection::{BytesRejection, JsonRejection, PathRejection, QueryRejection},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use petak_collector::csv::{self, Checked, Column, FileColumn, FileError, Sheet};
use petak_core::ids::SourceId;
use petak_store::{SourceKind, SourceRow, StoreError, SyncRunRow, SyncStatus};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, now},
    auth::{self, Admin, Viewer},
    dto::cleaned,
    error::{Answer, ApiError, ErrorBody},
    import::elsewhere,
};

const FILE: &str = include_str!("../petak-collector.yaml");
/// Problems shown for one file. The number of problems is always complete.
const PROBLEMS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum KindOfSource {
    Kubernetes,
    Csv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SyncState {
    Running,
    Complete,
    /// Something could not be read, so nothing was marked missing.
    Partial,
    Failed,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncRun {
    pub id: i64,
    pub state: SyncState,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    pub seen: u32,
    pub added: u32,
    pub missing: u32,
    /// What went wrong, in plain words.
    pub problems: Vec<String>,
    /// An admin can accept that there are far fewer assets than before.
    pub can_accept: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SourceItem {
    #[schema(value_type = String)]
    pub id: SourceId,
    pub kind: KindOfSource,
    pub name: String,
    pub assets: u64,
    /// The next snapshot may be much smaller, because an admin accepted it.
    pub accept_small: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// `None` until the first sync has started.
    pub last_run: Option<SyncRun>,
    /// Set when a collector used to send all the time and has stopped. It says when the last sync finished.
    #[serde(with = "time::serde::rfc3339::option")]
    pub quiet_since: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SourceList {
    pub items: Vec<SourceItem>,
}

impl From<SyncRunRow> for SyncRun {
    fn from(row: SyncRunRow) -> Self {
        Self {
            id: row.id,
            state: match row.status {
                SyncStatus::Running => SyncState::Running,
                SyncStatus::Complete => SyncState::Complete,
                SyncStatus::Partial => SyncState::Partial,
                SyncStatus::Failed => SyncState::Failed,
            },
            started_at: row.started_at,
            finished_at: row.finished_at,
            seen: row.seen.unsigned_abs(),
            added: row.added.unsigned_abs(),
            missing: row.missing.unsigned_abs(),
            can_accept: row.status == SyncStatus::Partial
                && row.problems.iter().any(|problem| problem == petak_core::sync::FAR_FEWER),
            problems: row.problems,
        }
    }
}

impl SourceItem {
    fn new(row: SourceRow, assets: u64, now: OffsetDateTime) -> Self {
        Self {
            quiet_since: row.quiet_since(now),
            id: row.id,
            kind: match row.kind {
                SourceKind::Kubernetes => KindOfSource::Kubernetes,
                SourceKind::Csv => KindOfSource::Csv,
            },
            name: row.name,
            assets,
            accept_small: row.accept_small,
            created_at: row.created_at,
            last_run: row.last_run.map(SyncRun::from),
        }
    }
}

fn error(error: StoreError) -> ApiError {
    ApiError::store(
        error,
        ("source_not_found", "This source does not exist any more."),
        ("source_exists", "Another source already has this name."),
    )
}

/// Every source, with its last sync and what went wrong
#[utoipa::path(get, path = "/api/sources", tag = "Sources", responses((status = 200, body = SourceList)))]
pub async fn list(_: Viewer, State(app): State<App>) -> Answer<SourceList> {
    let now = now();
    let sizes = app.copy().graph.assets_by_source();
    let item = |row: SourceRow| {
        let assets = sizes.get(&row.id).copied().unwrap_or_default();
        SourceItem::new(row, assets, now)
    };
    let items = app.store().sources().await?.into_iter().map(item).collect();
    Ok(Json(SourceList { items }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewSource {
    pub kind: KindOfSource,
    pub name: String,
}

/// The token is shown once. petak only keeps a hash of it.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SourceToken {
    #[schema(value_type = String)]
    pub id: SourceId,
    pub token: Option<String>,
    /// `petak-collector.yaml`, with the token inside.
    pub collector_file: Option<String>,
}

/// The address of this server, as a collector in a cluster should call it.
fn address(app: &App, headers: &HeaderMap) -> String {
    let text = |name: header::HeaderName| headers.get(name).and_then(|value| value.to_str().ok());
    app.settings()
        .public_url
        .clone()
        .or_else(|| text(header::ORIGIN).map(str::to_owned))
        .or_else(|| text(header::HOST).map(|host| format!("https://{host}")))
        .unwrap_or_else(|| "https://petak.example".to_owned())
}

/// Puts text between double quotes in YAML.
fn quoted(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_control())
        .flat_map(|letter| match letter {
            '"' | '\\' => vec!['\\', letter],
            _ => vec![letter],
        })
        .collect()
}

fn collector(app: &App, headers: &HeaderMap, token: &str) -> String {
    FILE.replace("{{token}}", &quoted(token))
        .replace("{{image}}", &quoted(&app.settings().collector_image))
        .replace("{{server}}", &quoted(&address(app, headers)))
}

fn name_of(text: &str) -> Result<String, ApiError> {
    cleaned(text, 80).ok_or_else(|| ApiError::bad_input("bad_name", "Give the source a name of up to 80 characters."))
}

/// Add a source. A Kubernetes source gets a token, which is shown only now
#[utoipa::path(post, path = "/api/sources", tag = "Sources", request_body = NewSource,
    responses((status = 201, body = SourceToken), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    Admin(person): Admin,
    State(app): State<App>,
    headers: HeaderMap,
    body: Result<Json<NewSource>, JsonRejection>,
) -> Result<(StatusCode, Json<SourceToken>), ApiError> {
    let Json(NewSource { kind, name }) = body?;
    let name = name_of(&name)?;
    let (kind, token) = match kind {
        KindOfSource::Kubernetes => (SourceKind::Kubernetes, Some(auth::new_token())),
        KindOfSource::Csv => (SourceKind::Csv, None),
    };
    let hash = token.as_deref().map(auth::hash_token);
    let id = app.store().create_source(kind, &name, hash.as_deref(), person.actor(), now()).await.map_err(error)?;
    let collector_file = token.as_deref().map(|token| collector(&app, &headers, token));
    Ok((StatusCode::CREATED, Json(SourceToken { id, token, collector_file })))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SourceName {
    pub name: String,
}

/// Give a source another name. Alerts and files find a cluster by it
#[utoipa::path(patch, path = "/api/sources/{id}", tag = "Sources", params(("id" = String, Path)), request_body = SourceName,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn rename(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<SourceId>, PathRejection>,
    body: Result<Json<SourceName>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let (Path(id), Json(SourceName { name })) = (id?, body?);
    app.store().rename_source(id, &name_of(&name)?, person.actor(), now()).await.map_err(error)?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete a source and everything it brought
#[utoipa::path(delete, path = "/api/sources/{id}", tag = "Sources", params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn remove(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<SourceId>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    app.store().delete_source(id, person.actor(), now()).await.map_err(error)?;
    app.refresh().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Replace the token of a source. The old one stops working at once
#[utoipa::path(post, path = "/api/sources/{id}/token", tag = "Sources", params(("id" = String, Path)),
    responses((status = 200, body = SourceToken), (status = 404, body = ErrorBody)))]
pub async fn replace_token(
    Admin(person): Admin,
    State(app): State<App>,
    headers: HeaderMap,
    id: Result<Path<SourceId>, PathRejection>,
) -> Answer<SourceToken> {
    let Path(id) = id?;
    let token = auth::new_token();
    app.store().replace_token(id, &auth::hash_token(&token), person.actor(), now()).await.map_err(error)?;
    let collector_file = Some(collector(&app, &headers, &token));
    Ok(Json(SourceToken { id, token: Some(token), collector_file }))
}

/// The file for `kubectl apply`, without the token
#[utoipa::path(get, path = "/api/sources/{id}/collector.yaml", tag = "Sources", params(("id" = String, Path)),
    responses((status = 200, body = String, content_type = "application/yaml"), (status = 404, body = ErrorBody)))]
pub async fn collector_file(
    _: Admin,
    State(app): State<App>,
    headers: HeaderMap,
    id: Result<Path<SourceId>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(id) = id?;
    match app.store().source(id).await.map_err(error)?.0 {
        SourceKind::Kubernetes => {}
        SourceKind::Csv => {
            return Err(ApiError::not_found("no_collector", "Only a Kubernetes source has a collector."));
        }
    }
    let kind = [
        (header::CONTENT_TYPE, "application/yaml"),
        (header::CONTENT_DISPOSITION, "attachment; filename=\"petak-collector.yaml\""),
    ];
    Ok((kind, collector(&app, &headers, "put the token of this source here")).into_response())
}

/// Accept a snapshot with far fewer assets. The next one counts as complete
#[utoipa::path(post, path = "/api/sync-runs/{id}/accept", tag = "Sources", params(("id" = i64, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn accept(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    let missing = ("sync_not_found", "This sync cannot be accepted any more.");
    app.store()
        .accept_small(id, person.actor(), now())
        .await
        .map_err(|error| ApiError::store(error, missing, missing))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CsvQuery {
    /// What every column holds, separated by commas, such as `name,,team`. Without it, petak guesses.
    pub columns: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CsvColumn {
    pub name: String,
    pub examples: Vec<String>,
    /// `name`, `type`, `id`, `team`, `called_by`, `runs_on`, `namespace`, `technology`, or nothing.
    pub holds: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CsvProblem {
    /// The number of the row, as a spreadsheet shows it.
    pub row: u64,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CsvCheck {
    pub columns: Vec<CsvColumn>,
    pub rows: u64,
    /// Rows that can be imported.
    pub good: u64,
    pub problem_count: u64,
    /// The first 200 problems.
    pub problems: Vec<CsvProblem>,
    /// Why the file cannot be imported at all yet.
    pub blocked: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CsvImport {
    pub seen: u32,
    pub added: u32,
    pub missing: u32,
    pub complete: bool,
    pub problems: Vec<String>,
}

fn chosen(columns: Option<&str>) -> Result<Option<Vec<Option<Column>>>, ApiError> {
    let Some(columns) = columns else { return Ok(None) };
    columns
        .split(',')
        .map(|id| match id.trim() {
            "" => Ok(None),
            id => Column::from_id(id).map(Some).ok_or(()),
        })
        .collect::<Result<_, _>>()
        .map(Some)
        .map_err(|()| ApiError::bad_input("bad_columns", "petak does not know one of these columns."))
}

fn shown(columns: &[FileColumn]) -> Vec<CsvColumn> {
    columns
        .iter()
        .map(|column| CsvColumn {
            name: column.name.clone(),
            examples: column.examples.clone(),
            holds: column.holds.map(|held| held.id().to_owned()),
        })
        .collect()
}

fn file_error(error: &FileError) -> ApiError {
    ApiError::bad_input("bad_file", error.to_string())
}

/// Reads and checks a file. Checking a large one takes a while, so it runs next to the other requests.
async fn check(
    app: &App,
    source: SourceId,
    query: &CsvQuery,
    file: Result<Bytes, BytesRejection>,
) -> Result<(Vec<FileColumn>, u64, Result<Checked, FileError>), ApiError> {
    let file = file.map_err(|_| ApiError::too_large("The file is larger than 50 MB."))?;
    match app.store().source(source).await.map_err(error)?.0 {
        SourceKind::Csv => {}
        SourceKind::Kubernetes => {
            return Err(ApiError::bad_input("not_a_file_source", "This source reads a cluster, not a file."));
        }
    }
    let chosen = chosen(query.columns.as_deref())?;
    let teams: BTreeSet<String> = app.store().teams().await?.into_iter().map(|team| team.name.to_lowercase()).collect();
    let work = |work: Box<dyn FnOnce() -> Result<Sheet, FileError> + Send>| tokio::task::spawn_blocking(work);
    let sheet = work(Box::new(move || csv::read(&file, chosen, &teams)))
        .await
        .map_err(|_| ApiError::broken())?
        .map_err(|error| file_error(&error))?;
    let (columns, rows) = (sheet.columns.clone(), sheet.rows);
    if let Some(error) = sheet.missing_column() {
        return Ok((columns, rows, Err(error)));
    }
    let ids = app.store().look_up(&sheet.unanswered(), source).await?;
    let copy = app.copy();
    let find = move || sheet.check(&elsewhere(&copy.graph, &ids, source));
    let checked = tokio::task::spawn_blocking(find).await.map_err(|_| ApiError::broken())?;
    Ok((columns, rows, Ok(checked)))
}

/// Check a CSV file without saving anything
#[utoipa::path(post, path = "/api/sources/{id}/csv/check", tag = "Sources", params(("id" = String, Path), CsvQuery),
    request_body(content = String, content_type = "text/csv"),
    responses((status = 200, body = CsvCheck), (status = 404, body = ErrorBody), (status = 413, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn check_csv(
    _: Admin,
    State(app): State<App>,
    id: Result<Path<SourceId>, PathRejection>,
    query: Result<Query<CsvQuery>, QueryRejection>,
    file: Result<Bytes, BytesRejection>,
) -> Answer<CsvCheck> {
    let (Path(id), Query(query)) = (id?, query?);
    let (columns, rows, checked) = check(&app, id, &query, file).await?;
    let columns = shown(&columns);
    Ok(Json(match checked {
        Err(error) => CsvCheck {
            columns,
            rows,
            good: 0,
            problem_count: 0,
            problems: Vec::new(),
            blocked: Some(error.to_string()),
        },
        Ok(checked) => CsvCheck {
            columns,
            rows,
            good: checked.snapshot.assets.len() as u64,
            problem_count: checked.problems.len() as u64,
            blocked: checked.snapshot.assets.is_empty().then(|| "Every row has a problem.".to_owned()),
            problems: checked
                .problems
                .into_iter()
                .take(PROBLEMS)
                .map(|problem| CsvProblem { row: problem.row, message: problem.message })
                .collect(),
        },
    }))
}

/// Import the good rows of a CSV file. A newer file for the same source replaces the old one
#[utoipa::path(post, path = "/api/sources/{id}/csv/import", tag = "Sources", params(("id" = String, Path), CsvQuery),
    request_body(content = String, content_type = "text/csv"),
    responses((status = 200, body = CsvImport), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 413, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn import_csv(
    _: Admin,
    State(app): State<App>,
    id: Result<Path<SourceId>, PathRejection>,
    query: Result<Query<CsvQuery>, QueryRejection>,
    file: Result<Bytes, BytesRejection>,
) -> Answer<CsvImport> {
    let (Path(id), Query(query)) = (id?, query?);
    let (_, _, checked) = check(&app, id, &query, file).await?;
    let checked = checked.map_err(|error| file_error(&error))?;
    if checked.snapshot.assets.is_empty() {
        return Err(ApiError::bad_input("no_good_rows", "Every row has a problem, so there is nothing to import."));
    }
    let done = app.sync(id, checked.snapshot).await.map_err(error)?;
    Ok(Json(CsvImport {
        seen: done.seen,
        added: done.added,
        missing: done.missing,
        complete: done.complete,
        problems: done.problems,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_collector_can_only_read_and_never_asks_for_secrets() {
        let role = FILE.split("---").find(|part| part.contains("kind: ClusterRole\n")).unwrap();
        assert!(!role.to_lowercase().contains("secret"));
        assert!(!role.contains('*'));
        let verbs: Vec<&str> = role.lines().filter(|line| line.contains("verbs:")).map(str::trim).collect();
        assert_eq!(verbs.len(), 6);
        assert!(verbs.iter().all(|line| *line == "verbs: [get, list, watch]"));
        assert_eq!(role.matches("apiGroups:").count(), 6);
        assert!(!role.contains("configmaps"));
    }

    #[test]
    fn text_in_yaml_stays_text() {
        assert_eq!(quoted("a\"b\\c\nd"), "a\\\"b\\\\cd");
    }
}
