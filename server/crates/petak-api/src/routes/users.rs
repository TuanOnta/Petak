//! People who can sign in.

use axum::{
    Json,
    extract::{
        Path, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::StatusCode,
};
use petak_core::ids::UserId;
use petak_store::{StoreError, UserRow};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    auth::{self, Admin, Role},
    dto::cleaned,
    error::{Answer, ApiError, ErrorBody},
};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserItem {
    #[schema(value_type = String)]
    pub id: UserId,
    pub email: String,
    pub name: String,
    pub role: Role,
    pub disabled: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserList {
    pub items: Vec<UserItem>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewUser {
    pub email: String,
    pub name: String,
    pub role: Role,
    /// 12 characters or more. The person can change it after signing in.
    pub password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UserChange {
    pub name: String,
    pub role: Role,
    /// A disabled person is signed out at once and cannot sign in.
    pub disabled: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PasswordInput {
    pub password: String,
}

fn item(row: UserRow) -> Result<UserItem, ApiError> {
    Ok(UserItem {
        id: row.id,
        email: row.email,
        name: row.display_name,
        role: Role::from_id(&row.role).ok_or_else(ApiError::broken)?,
        disabled: row.disabled_at.is_some(),
        created_at: row.created_at,
    })
}

/// The email in the form that is stored, when it looks like one.
pub fn checked_email(email: &str) -> Option<String> {
    let email = cleaned(email, 320)?.to_lowercase();
    let (name, host) = email.split_once('@')?;
    let good = !name.is_empty() && !host.is_empty() && !host.contains('@') && !email.contains(char::is_whitespace);
    good.then_some(email)
}

fn checked_name(name: &str) -> Result<String, ApiError> {
    cleaned(name, 80).ok_or_else(|| ApiError::bad_input("bad_name", "Write a name of up to 80 characters."))
}

async fn checked_password(password: String) -> Result<String, ApiError> {
    match auth::password_problem(&password) {
        Some(problem) => Err(ApiError::bad_input("weak_password", problem)),
        None => auth::hash_password(password).await,
    }
}

fn error(error: StoreError, taken: (&'static str, &str)) -> ApiError {
    ApiError::store(error, ("user_not_found", "This person does not exist any more."), taken)
}

/// Everyone who can sign in
#[utoipa::path(get, path = "/api/users", tag = "People", responses((status = 200, body = UserList)))]
pub async fn list(_: Admin, State(app): State<App>) -> Answer<UserList> {
    let items = app.store().users().await?.into_iter().map(item).collect::<Result<_, _>>()?;
    Ok(Json(UserList { items }))
}

/// Add a person
#[utoipa::path(post, path = "/api/users", tag = "People", request_body = NewUser,
    responses((status = 201, body = UserItem), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    Admin(person): Admin,
    State(app): State<App>,
    body: Result<Json<NewUser>, JsonRejection>,
) -> Result<(StatusCode, Json<UserItem>), ApiError> {
    let Json(NewUser { email, name, role, password }) = body?;
    let email =
        checked_email(&email).ok_or_else(|| ApiError::bad_input("bad_email", "This is not an email address."))?;
    let name = checked_name(&name)?;
    let hash = checked_password(password).await?;
    let created_at = now();
    let id = app
        .store()
        .create_user(&email, &name, role.id(), &hash, person.actor(), created_at)
        .await
        .map_err(|one| error(one, ("user_exists", "Someone already uses this email address.")))?;
    Ok((StatusCode::CREATED, Json(UserItem { id, email, name, role, disabled: false, created_at })))
}

/// Change the name or role of a person, or stop them from signing in
#[utoipa::path(patch, path = "/api/users/{id}", tag = "People", params(("id" = String, Path)), request_body = UserChange,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn change(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<UserId>, PathRejection>,
    body: Result<Json<UserChange>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let (Path(id), Json(UserChange { name, role, disabled })) = (id?, body?);
    let name = checked_name(&name)?;
    app.store()
        .change_user(id, &name, role.id(), disabled, person.actor(), now())
        .await
        .map_err(|one| error(one, ("last_admin", "This is the last admin. Make someone else an admin first.")))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Give a person a new password. All their sessions end
#[utoipa::path(put, path = "/api/users/{id}/password", tag = "People", params(("id" = String, Path)), request_body = PasswordInput,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_password(
    Admin(person): Admin,
    State(app): State<App>,
    id: Result<Path<UserId>, PathRejection>,
    body: Result<Json<PasswordInput>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let (Path(id), Json(PasswordInput { password })) = (id?, body?);
    let hash = checked_password(password).await?;
    app.store().set_password(id, &hash, person.actor(), now()).await.map_err(|one| error(one, ("conflict", "")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::checked_email;

    #[test]
    fn emails() {
        assert_eq!(checked_email(" Ana@Example.com ").as_deref(), Some("ana@example.com"));
        for bad in ["", "ana", "@example.com", "ana@", "a b@example.com", "a@b@c"] {
            assert_eq!(checked_email(bad), None, "{bad}");
        }
    }
}
