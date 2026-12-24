//! Signing in and out.

use axum::{
    Json,
    extract::{FromRequestParts, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use petak_core::ids::UserId;
use petak_store::Actor;
use serde::{Deserialize, Serialize};
use time::Duration;
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::{self, COOKIE, Person, Role, Viewer},
    error::{Answer, ApiError, ErrorBody},
};

const LASTS: Duration = Duration::hours(12);
/// So many wrong passwords are free. After that, every new one takes longer.
const FREE_TRIES: i64 = 5;
const LONGEST_WAIT: i64 = 15 * 60;

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionUser {
    #[schema(value_type = String)]
    pub id: UserId,
    pub email: String,
    pub name: String,
    pub role: Role,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    /// `None` when nobody is signed in.
    pub user: Option<SessionUser>,
    /// False on a new install, until the first admin exists.
    pub has_accounts: bool,
    /// False until the first source is added. Only known to people who are signed in.
    pub has_sources: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SignIn {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewPassword {
    pub current: String,
    pub new: String,
}

/// The request comes from our own page.
pub struct OwnPage;

impl<S: Send + Sync> FromRequestParts<S> for OwnPage {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, ApiError> {
        auth::same_origin(parts).map(|()| Self)
    }
}

async fn info(app: &App, person: Option<Person>) -> Result<SessionInfo, ApiError> {
    let has_sources = if person.is_some() { Some(app.store().has_sources().await?) } else { None };
    Ok(SessionInfo {
        has_accounts: person.is_some() || app.store().has_users().await?,
        has_sources,
        user: person.map(|person| SessionUser {
            id: person.id,
            email: person.email,
            name: person.name,
            role: person.role,
        }),
    })
}

fn cookie(value: &str, seconds: i64) -> Result<HeaderValue, ApiError> {
    HeaderValue::from_str(&format!("{COOKIE}={value}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age={seconds}"))
        .map_err(|_| ApiError::broken())
}

/// Who is signed in
#[utoipa::path(get, path = "/api/session", tag = "Session", responses((status = 200, body = SessionInfo)))]
pub async fn read(State(app): State<App>, headers: HeaderMap) -> Answer<SessionInfo> {
    let person = auth::person(&app, &headers).await?;
    Ok(Json(info(&app, person).await?))
}

/// Sign in
#[utoipa::path(post, path = "/api/session", tag = "Session", request_body = SignIn, responses(
    (status = 200, body = SessionInfo), (status = 401, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn sign_in(
    _: OwnPage,
    State(app): State<App>,
    body: Result<Json<SignIn>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(SignIn { email, password }) = body?;
    let email = email.trim().to_lowercase();
    if email.chars().count() > 320 || password.chars().count() > auth::LONGEST_PASSWORD {
        return Err(ApiError::wrong_sign_in());
    }
    let user = try_password(&app, &email, password, Actor(None)).await?.ok_or_else(ApiError::wrong_sign_in)?;
    let token = auth::new_token();
    let started = now();
    app.store().start_session(user, &email, &auth::hash_token(&token), started, started + LASTS).await?;
    let session = app.store().session(&auth::hash_token(&token), started).await?.ok_or_else(ApiError::broken)?;
    let info = info(&app, Some(session.try_into()?)).await?;
    Ok(([(header::SET_COOKIE, cookie(&token, LASTS.whole_seconds())?)], Json(info)).into_response())
}

/// Whose password this is, when it is the right one. After five wrong ones for an account, every new try has to wait,
/// wherever it is given. The answer and the time it takes are the same with and without an account.
async fn try_password(app: &App, email: &str, password: String, actor: Actor) -> Result<Option<UserId>, ApiError> {
    let _turn = app.turnstile().enter(email).await?;
    let started = now();
    let (wrong, last) = app.store().wrong_passwords(email, started - Duration::days(1)).await?;
    if let Some(wait) =
        wait(wrong).zip(last).map(|(wait, last)| wait - (started - last)).filter(|wait| wait.is_positive())
    {
        return Err(ApiError::wait(wait.whole_seconds().unsigned_abs() + 1));
    }
    let (user, stored) = app.store().account(email).await?.unzip();
    if auth::check_password(password, stored).await? {
        return Ok(user);
    }
    app.store().record_wrong_password(email, actor, now()).await?;
    Ok(None)
}

/// How long the next try has to wait after so many wrong ones: 2 seconds, then twice as long each time.
fn wait(failed: i64) -> Option<Duration> {
    let over = failed - FREE_TRIES;
    (over >= 0).then(|| Duration::seconds(2_i64.saturating_pow(over.min(20) as u32 + 1).min(LONGEST_WAIT)))
}

/// Sign out
#[utoipa::path(delete, path = "/api/session", tag = "Session", responses((status = 204)))]
pub async fn sign_out(_: OwnPage, State(app): State<App>, headers: HeaderMap) -> Result<Response, ApiError> {
    if let Some(token) = auth::session_token(&headers) {
        app.store().end_session(&auth::hash_token(token), now()).await?;
    }
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie("", 0)?)]).into_response())
}

/// Change your own password. Every session ends, this one too.
#[utoipa::path(put, path = "/api/session/password", tag = "Session", request_body = NewPassword,
    responses((status = 204), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn change_password(
    Viewer(person): Viewer,
    State(app): State<App>,
    body: Result<Json<NewPassword>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(NewPassword { current, new }) = body?;
    if let Some(problem) = auth::password_problem(&new) {
        return Err(ApiError::bad_input("weak_password", problem));
    }
    let right = current.chars().count() <= auth::LONGEST_PASSWORD
        && try_password(&app, &person.email.to_lowercase(), current, person.actor()).await?.is_some();
    if !right {
        return Err(ApiError::bad_input("wrong_password", "Your current password is not right."));
    }
    let hash = auth::hash_password(new).await?;
    app.store().set_password(person.id, &hash, person.actor(), now()).await?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie("", 0)?)]).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_starts_after_five_wrong_passwords_and_grows() {
        assert_eq!(wait(4), None);
        assert_eq!(wait(5), Some(Duration::seconds(2)));
        assert_eq!(wait(6), Some(Duration::seconds(4)));
        assert_eq!(wait(9), Some(Duration::seconds(32)));
        assert_eq!(wait(1000), Some(Duration::seconds(LONGEST_WAIT)));
    }

    #[test]
    fn the_cookie_is_locked_down() {
        let text = cookie("abc", 60).unwrap();
        let text = text.to_str().unwrap();
        for part in ["petak_session=abc", "HttpOnly", "Secure", "SameSite=Lax", "Max-Age=60"] {
            assert!(text.contains(part), "{part}");
        }
    }
}
