//! Who is asking, and what they may do. Every endpoint names the role it needs as an argument.

use std::{
    hash::{BuildHasher, RandomState},
    time::Duration,
};

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    extract::{FromRef, FromRequestParts},
    http::{HeaderMap, Method, header, request::Parts},
};
use petak_core::ids::{SourceId, UserId};
use petak_store::{Actor, Session};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::{
    sync::{Mutex, MutexGuard, Semaphore, SemaphorePermit},
    time::timeout,
};
use utoipa::ToSchema;

use crate::{
    app::{App, now},
    error::ApiError,
};

pub const COOKIE: &str = "petak_session";
pub const SHORTEST_PASSWORD: usize = 12;
/// Longer ones would only keep the server busy.
pub const LONGEST_PASSWORD: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Editor,
    Admin,
}

impl Role {
    pub const fn id(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Editor => "editor",
            Role::Admin => "admin",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "viewer" => Some(Role::Viewer),
            "editor" => Some(Role::Editor),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }
}

/// Someone who is signed in.
#[derive(Clone, Debug)]
pub struct Person {
    pub id: UserId,
    pub email: String,
    pub name: String,
    pub role: Role,
}

impl Person {
    pub const fn actor(&self) -> Actor {
        Actor(Some(self.id))
    }
}

impl TryFrom<Session> for Person {
    type Error = ApiError;

    fn try_from(session: Session) -> Result<Self, ApiError> {
        let role = Role::from_id(&session.role).ok_or_else(ApiError::broken)?;
        Ok(Self { id: session.user, email: session.email, name: session.display_name, role })
    }
}

/// Can see everything on the map.
#[derive(Clone, Debug)]
pub struct Viewer(pub Person);
/// Can also set owners, connections, and flows.
#[derive(Clone, Debug)]
pub struct Editor(pub Person);
/// Can also manage teams, rules, sources, and people.
#[derive(Clone, Debug)]
pub struct Admin(pub Person);
/// A collector that sends snapshots for one source. It is not a person and can do nothing else.
#[derive(Clone, Copy, Debug)]
pub struct Collector(pub SourceId);

/// May ask what is affected when something fails: anyone who is signed in, or a bot with its token. A bot is not a
/// person and can do nothing else.
#[derive(Clone, Copy, Debug)]
pub struct Asker;

/// What stands behind `Bearer`, when a program sends a token.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ").map(str::trim)
}

/// The value of the session cookie, when there is one.
pub fn session_token(headers: &HeaderMap) -> Option<&str> {
    cookie(headers, COOKIE)
}

pub fn cookie<'h>(headers: &'h HeaderMap, wanted: &str) -> Option<&'h str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|cookie| cookie.trim().split_once('='))
        .find(|(name, _)| *name == wanted)
        .map(|(_, value)| value)
}

pub async fn person(app: &App, headers: &HeaderMap) -> Result<Option<Person>, ApiError> {
    let Some(token) = session_token(headers) else { return Ok(None) };
    app.store().session(&hash_token(token), now()).await?.map(Person::try_from).transpose()
}

/// A browser says which page a request comes from. Another site must not change anything here.
pub fn same_origin(parts: &Parts) -> Result<(), ApiError> {
    if matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return Ok(());
    }
    let text = |name| parts.headers.get(name).and_then(|value| value.to_str().ok());
    let origin = text(header::ORIGIN).and_then(|origin| origin.split_once("://")).map(|(_, host)| host);
    let host = text(header::HOST).or_else(|| parts.uri.authority().map(|authority| authority.as_str()));
    match (origin, host) {
        (Some(origin), Some(host)) if origin.eq_ignore_ascii_case(host) => Ok(()),
        (Some(_) | None, Some(_) | None) => Err(ApiError::not_allowed("This request came from another site.")),
    }
}

async fn allowed<S>(parts: &mut Parts, state: &S, needed: Role) -> Result<Person, ApiError>
where
    App: FromRef<S>,
    S: Send + Sync,
{
    let person = person(&App::from_ref(state), &parts.headers).await?.ok_or_else(ApiError::not_signed_in)?;
    same_origin(parts)?;
    if person.role < needed {
        return Err(ApiError::not_allowed(match needed {
            Role::Admin => "Only an admin can do this.",
            Role::Editor => "You can look at everything, but only an editor or an admin can change this.",
            Role::Viewer => "You do not have access.",
        }));
    }
    Ok(person)
}

macro_rules! role {
    ($name:ident, $role:expr) => {
        impl<S> FromRequestParts<S> for $name
        where
            App: FromRef<S>,
            S: Send + Sync,
        {
            type Rejection = ApiError;

            async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
                allowed(parts, state, $role).await.map(Self)
            }
        }
    };
}
role!(Viewer, Role::Viewer);
role!(Editor, Role::Editor);
role!(Admin, Role::Admin);

impl<S> FromRequestParts<S> for Collector
where
    App: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let refused = || ApiError::not_allowed("This needs the token of a source.");
        let hash = hash_token(bearer(&parts.headers).ok_or_else(ApiError::not_signed_in)?);
        // Every hash is compared, and every comparison takes the same time.
        let mut found = None;
        for (source, stored) in App::from_ref(state).store().token_hashes().await? {
            if bool::from(stored.as_bytes().ct_eq(hash.as_bytes())) {
                found = Some(source);
            }
        }
        found.map(Self).ok_or_else(refused)
    }
}

impl<S> FromRequestParts<S> for Asker
where
    App: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let Some(token) = bearer(&parts.headers) else {
            return allowed(parts, state, Role::Viewer).await.map(|_| Self);
        };
        if App::from_ref(state).store().is_bot(&hash_token(token), now()).await? {
            return Ok(Self);
        }
        Err(ApiError::not_allowed("This needs the token of a bot."))
    }
}

/// 32 random bytes, written as text.
pub fn new_token() -> String {
    hex(&rand::random::<[u8; 32]>())
}

pub fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Hashing takes time on purpose, so it runs where it does not hold up other requests.
pub async fn hash_password(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || {
        Argon2::default().hash_password(password.as_bytes()).map(|hash| hash.to_string())
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(ApiError::broken)
}

/// So many passwords are checked at the same moment. Each one needs 19 MB while it is checked.
const AT_ONCE: usize = 4;
/// Accounts in the same lane wait for each other. A check is so short that nobody notices.
const LANES: usize = 64;
/// Longer than this, nobody waits in line.
const PATIENCE: Duration = Duration::from_secs(10);

/// Lets passwords through one after the other for each account. So sending many guesses at once does not get around the
/// wait after a wrong one, and a flood of them does not fill the memory.
#[derive(Debug)]
pub struct Turnstile {
    lanes: Vec<Mutex<()>>,
    /// Random, so that nobody can find accounts that share a lane.
    lane_of: RandomState,
    seats: Semaphore,
}

/// Held while one password is checked.
pub struct Turn<'a> {
    _lane: MutexGuard<'a, ()>,
    _seat: SemaphorePermit<'a>,
}

impl Default for Turnstile {
    fn default() -> Self {
        Self {
            lanes: (0..LANES).map(|_| Mutex::new(())).collect(),
            lane_of: RandomState::new(),
            seats: Semaphore::new(AT_ONCE),
        }
    }
}

impl Turnstile {
    pub async fn enter(&self, email: &str) -> Result<Turn<'_>, ApiError> {
        let place = self.lane_of.hash_one(email) % self.lanes.len() as u64;
        let lane = self.lanes.get(place as usize).ok_or_else(ApiError::broken)?;
        timeout(PATIENCE, async {
            let lane = lane.lock().await;
            let seat = self.seats.acquire().await.map_err(|_| ApiError::broken())?;
            Ok(Turn { _lane: lane, _seat: seat })
        })
        .await
        .map_err(|_| ApiError::wait(PATIENCE.as_secs()))?
    }
}

/// Takes as long without an account as with one, so the time does not tell who has an account.
pub async fn check_password(password: String, stored: Option<String>) -> Result<bool, ApiError> {
    const NOBODY: &str =
        "$argon2id$v=19$m=19456,t=2,p=1$cGV0YWstbm8tYWNjb3VudA$UFNhd2VhNmZ0dGhpc2lzbm90YXBhc3N3b3JkMTI";
    tokio::task::spawn_blocking(move || {
        let known = stored.is_some();
        let text = stored.unwrap_or_else(|| NOBODY.to_owned());
        let fits = PasswordHash::new(&text)
            .is_ok_and(|hash| Argon2::default().verify_password(password.as_bytes(), &hash).is_ok());
        known && fits
    })
    .await
    .map_err(|_| ApiError::broken())
}

pub fn password_problem(password: &str) -> Option<String> {
    let length = password.chars().count();
    if length < SHORTEST_PASSWORD {
        Some(format!("Use {SHORTEST_PASSWORD} characters or more."))
    } else if length > LONGEST_PASSWORD {
        Some(format!("Use at most {LONGEST_PASSWORD} characters."))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn passwords() {
        let hash = hash_password("correct horse battery".to_owned()).await.unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(check_password("correct horse battery".to_owned(), Some(hash.clone())).await.unwrap());
        assert!(!check_password("wrong horse battery".to_owned(), Some(hash)).await.unwrap());
        assert!(!check_password("anything".to_owned(), None).await.unwrap());
        assert!(password_problem("short").is_some());
        assert!(password_problem("long enough now").is_none());
    }

    #[test]
    fn tokens_are_long_and_never_the_same() {
        assert_eq!(new_token().len(), 64);
        assert_ne!(new_token(), new_token());
        assert_eq!(hash_token("a"), "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb");
    }

    #[test]
    fn finds_the_cookie_between_others() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, "a=1; petak_session=abc; b=2".parse().unwrap());
        assert_eq!(session_token(&headers), Some("abc"));
        headers.insert(header::COOKIE, "xpetak_session=abc".parse().unwrap());
        assert_eq!(session_token(&headers), None);
    }
}
