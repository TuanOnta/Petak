//! Programs that ask on behalf of people: a command in the chat, or a pipeline before a deployment.

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use petak_core::ids::BotId;
use petak_store::{BotRow, StoreError};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{
    app::{App, now},
    ask::{self, Unanswered},
    auth::{self, Admin, Asker},
    dto::cleaned,
    error::{Answer, ApiError, ErrorBody},
    routes::search,
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BotItem {
    #[schema(value_type = String)]
    pub id: BotId,
    pub name: String,
    /// Who added it.
    pub by: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
}

impl From<BotRow> for BotItem {
    fn from(row: BotRow) -> Self {
        Self { id: row.id, name: row.name, by: row.by, created_at: row.created_at, last_used_at: row.last_used_at }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BotList {
    pub items: Vec<BotItem>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BotInput {
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NewBot {
    #[schema(value_type = String)]
    pub id: BotId,
    /// Shown once, and never again.
    pub token: String,
}

fn error(error: StoreError) -> ApiError {
    ApiError::store(
        error,
        ("bot_not_found", "This bot does not exist any more."),
        ("bot_exists", "Another bot already has this name."),
    )
}

/// The programs that may ask
#[utoipa::path(get, path = "/api/bots", tag = "Bots", responses((status = 200, body = BotList)))]
pub async fn list(_: Admin, State(app): State<App>) -> Answer<BotList> {
    Ok(Json(BotList { items: app.store().bots().await?.into_iter().map(BotItem::from).collect() }))
}

/// Add a program. Its token is only in this answer
#[utoipa::path(post, path = "/api/bots", tag = "Bots", request_body = BotInput,
    responses((status = 201, body = NewBot), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    Admin(person): Admin,
    State(app): State<App>,
    body: Result<Json<BotInput>, JsonRejection>,
) -> Result<(StatusCode, Json<NewBot>), ApiError> {
    let Json(BotInput { name }) = body?;
    let name = cleaned(&name, 80)
        .ok_or_else(|| ApiError::bad_input("bad_name", "Give the bot a name of up to 80 characters."))?;
    let token = auth::new_token();
    let id = app.store().create_bot(&name, &auth::hash_token(&token), person.actor(), now()).await.map_err(error)?;
    Ok((StatusCode::CREATED, Json(NewBot { id, token })))
}

/// Remove a program. Its token stops working at once
#[utoipa::path(delete, path = "/api/bots/{id}", tag = "Bots", params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn remove(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<BotId>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    app.store().remove_bot(id, person.actor(), now()).await.map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Text,
    Json,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AskQuery {
    /// What fails: a name, a pod, an address, or the line of an alert that names one of them.
    pub q: String,
    /// `text` for people, and `json` for programs.
    #[serde(default)]
    #[param(inline)]
    pub form: Form,
}

/// "there is no asset called x" becomes "There is no asset called x."
fn whole_sentence(text: &str) -> String {
    let mut letters = text.chars();
    let mut whole: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    if !whole.ends_with(['.', '?']) {
        whole.push('.');
    }
    whole
}

fn plain(mut text: String) -> impl IntoResponse {
    text.push('\n');
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text)
}

/// Ask what is affected when something fails, and whom to call. A bot can do this with its token, and nothing else
#[utoipa::path(get, path = "/api/ask", tag = "Bots", params(AskQuery), security(("session" = []), ("bot_token" = [])),
    responses((status = 200, description = "The same words as `petak impact` prints", body = String, content_type = "text/plain"),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody),
        (status = 404, description = "Nothing has this name, or several things do. It says what to try", body = String, content_type = "text/plain")))]
pub async fn ask(
    _: Asker,
    State(app): State<App>,
    query: Result<Query<AskQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Query(AskQuery { q, form }) = query?;
    let asked = search::cleaned(&q);
    if asked.trim().is_empty() {
        return Err(ApiError::bad_input("nothing_asked", "Say what fails, such as ?q=payment."));
    }
    let copy = app.copy();
    let answer = match ask::answer(&copy.graph, app.store(), &[asked]).await {
        Ok(answer) => answer,
        Err(Unanswered::Store(error)) => return Err(error.into()),
        Err(Unanswered::Unclear(why)) => {
            let why = whole_sentence(&why);
            return match form {
                Form::Json => Err(ApiError::not_found("asset_not_found", &why)),
                // A command in a chat shows whatever comes back.
                Form::Text => Ok((StatusCode::NOT_FOUND, plain(why)).into_response()),
            };
        }
    };
    let link = app.settings().public_url.as_deref().and_then(|url| answer.link(url));
    Ok(match form {
        Form::Json => {
            let mut body = ask::as_json(&copy.graph, &answer);
            if let Some(body) = body.as_object_mut() {
                body.insert("map".to_owned(), link.into());
            }
            Json(body).into_response()
        }
        Form::Text => {
            let mut text = ask::as_text(&copy.graph, &answer);
            if let Some(link) = link {
                text.push_str("\n\nSee it on the map: ");
                text.push_str(&link);
            }
            plain(text).into_response()
        }
    })
}
