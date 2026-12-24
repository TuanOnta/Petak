//! The whole server without a network, on a real PostgreSQL.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

#[path = "../../../petak-store/tests/support/mod.rs"]
pub mod database;

use std::path::PathBuf;

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
pub use database::Database;
use http_body_util::BodyExt;
use petak_api::{
    app::{App, Settings, now},
    auth::{self, Role},
    server,
};
use petak_store::Actor;
use serde_json::Value;
use tower::ServiceExt;

pub const PASSWORD: &str = "correct horse battery";
const HOST: &str = "petak.example";

pub struct Server {
    pub db: Database,
    pub app: App,
    router: Router,
}

/// Who sends a request.
#[derive(Clone, Debug, Default)]
pub struct As {
    cookie: Option<String>,
    token: Option<String>,
}

impl As {
    pub fn nobody() -> Self {
        Self::default()
    }

    /// The same person, with one more cookie.
    pub fn with_cookie(&self, more: &str) -> Self {
        Self { cookie: self.cookie.as_ref().map(|cookie| format!("{more}; {cookie}")), ..self.clone() }
    }

    pub fn collector(token: &str) -> Self {
        Self { cookie: None, token: Some(token.to_owned()) }
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    #[track_caller]
    pub fn ok(self) -> Value {
        assert!(self.status.is_success(), "{} {}", self.status, self.text());
        if self.bytes.is_empty() { Value::Null } else { self.json() }
    }

    #[track_caller]
    pub fn fails(self, status: StatusCode, code: &str) -> Value {
        assert_eq!(self.status, status, "{}", self.text());
        let body = self.json();
        assert_eq!(body.get("code").and_then(Value::as_str), Some(code), "{body}");
        assert!(body.get("message").and_then(Value::as_str).is_some_and(|text| !text.is_empty()));
        assert!(body.get("details").is_some_and(Value::is_object));
        body
    }
}

impl Server {
    /// Nobody told it its own address, so it takes the one that a request came to.
    pub async fn new() -> Self {
        Self::with_web(None).await
    }

    pub async fn with_web(web: Option<PathBuf>) -> Self {
        Self::start(web, None).await
    }

    async fn start(web: Option<PathBuf>, public_url: Option<&str>) -> Self {
        let db = Database::new().await;
        let settings = Settings { public_url: public_url.map(str::to_owned), collector_image: "petak:test".to_owned() };
        let app = App::start(db.store.clone(), settings).await.expect("the app");
        let router = server::router(app.clone(), web.as_deref());
        Self { db, app, router }
    }

    /// Another server on the same database.
    pub fn over(other: &Self, router: Router) -> Self {
        Self { db: other.db.clone(), app: other.app.clone(), router }
    }

    /// A server with the demo company.
    pub async fn demo() -> Self {
        let server = Self::start(None, Some("https://petak.example")).await;
        petak_api::seed::demo(&server.db.store).await.expect("demo data");
        server.app.refresh().await.expect("the graph");
        server
    }

    pub async fn person(&self, role: Role) -> As {
        let email = format!("{}@example.com", role.id());
        // Hashing is slow on purpose. Once per role is enough.
        if self.db.store.account(&email).await.expect("an answer").is_none() {
            let hash = auth::hash_password(PASSWORD.to_owned()).await.expect("a hash");
            self.db
                .store
                .create_user(&email, role.id(), role.id(), &hash, Actor(None), now())
                .await
                .expect("an account");
        }
        let body = serde_json::json!({ "email": email, "password": PASSWORD });
        let reply = self.send(&As::nobody(), Method::POST, "/api/session", Some(body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        let cookie = reply.headers.get(header::SET_COOKIE).expect("a cookie").to_str().expect("text");
        As { cookie: cookie.split(';').next().map(str::to_owned), token: None }
    }

    pub async fn raw(&self, request: Request<Body>) -> Reply {
        let response = self.router.clone().oneshot(request).await.expect("an answer");
        let (parts, body) = response.into_parts();
        let bytes = body.collect().await.expect("a body").to_bytes().to_vec();
        Reply { status: parts.status, headers: parts.headers, bytes }
    }

    pub fn request(&self, who: &As, method: Method, path: &str) -> axum::http::request::Builder {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, HOST)
            .header(header::ORIGIN, format!("https://{HOST}"));
        if let Some(cookie) = &who.cookie {
            request = request.header(header::COOKIE, cookie);
        }
        if let Some(token) = &who.token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        request
    }

    pub async fn send(&self, who: &As, method: Method, path: &str, body: Option<Value>) -> Reply {
        let request = self.request(who, method, path);
        let request = match body {
            Some(body) => request.header(header::CONTENT_TYPE, "application/json").body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        };
        self.raw(request.expect("a request")).await
    }

    pub async fn get(&self, who: &As, path: &str) -> Reply {
        self.send(who, Method::GET, path, None).await
    }

    pub async fn post(&self, who: &As, path: &str, body: Value) -> Reply {
        self.send(who, Method::POST, path, Some(body)).await
    }

    pub async fn file(&self, who: &As, path: &str, file: &str) -> Reply {
        let request = self.request(who, Method::POST, path).header(header::CONTENT_TYPE, "text/csv");
        self.raw(request.body(Body::from(file.to_owned())).expect("a request")).await
    }

    /// The ID of a group.
    pub fn id(&self, name: &str) -> String {
        let copy = self.app.copy();
        let found = copy.graph.groups().find(|(_, group)| &*group.name == name);
        found.unwrap_or_else(|| panic!("no {name}")).1.id.to_string()
    }

    pub fn team(&self, name: &str) -> String {
        let copy = self.app.copy();
        let found = copy.graph.teams().find(|(_, team)| &*team.name == name);
        found.unwrap_or_else(|| panic!("no team {name}")).1.id.to_string()
    }
}
