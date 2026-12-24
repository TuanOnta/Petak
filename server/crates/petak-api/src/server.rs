//! Puts the endpoints, the web app, and the headers together.

use std::{any::Any, path::Path};

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderName, HeaderValue, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::CompressionLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use utoipa::{
    Modify, OpenApi,
    openapi::security::{ApiKey, ApiKeyValue, Http, HttpAuthScheme, SecurityScheme},
};
use utoipa_axum::router::OpenApiRouter;

use crate::{app::App, auth::COOKIE, error::ApiError, routes};

const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
                      worker-src 'self' blob:; frame-ancestors 'none'";

#[derive(OpenApi)]
#[openapi(
    info(title = "petak", description = "The API behind the petak web app.", license(name = "Apache-2.0", identifier = "Apache-2.0")),
    modifiers(&SignIn),
    security(("session" = []))
)]
struct About;

struct SignIn;

impl Modify for SignIn {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        let parts = api.components.get_or_insert_with(Default::default);
        parts.add_security_scheme("session", SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(COOKIE))));
        for token in ["source_token", "bot_token"] {
            parts.add_security_scheme(token, SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)));
        }
    }
}

fn endpoints() -> (Router<App>, utoipa::openapi::OpenApi) {
    let (router, mut api) = OpenApiRouter::with_openapi(About::openapi()).merge(routes::all()).split_for_parts();
    // Several functions have the same name, but every operation needs an ID of its own.
    for (path, item) in &mut api.paths.paths {
        let methods = [
            ("get", &mut item.get),
            ("put", &mut item.put),
            ("post", &mut item.post),
            ("patch", &mut item.patch),
            ("delete", &mut item.delete),
        ];
        for (method, operation) in methods {
            if let Some(operation) = operation {
                operation.operation_id = Some(operation_id(method, path));
            }
        }
    }
    (router, api)
}

/// `get /api/teams/{id}/view` becomes `getTeamsIdView`.
fn operation_id(method: &str, path: &str) -> String {
    let words =
        path.split(|letter: char| !letter.is_ascii_alphanumeric()).filter(|word| !word.is_empty() && *word != "api");
    words.fold(method.to_owned(), |mut id, word| {
        let mut letters = word.chars();
        id.extend(letters.next().map(|first| first.to_ascii_uppercase()));
        id.push_str(letters.as_str());
        id
    })
}

/// The description of every endpoint. The web types are made from it.
pub fn openapi() -> Result<String, serde_json::Error> {
    let mut text = endpoints().1.to_pretty_json()?;
    text.push('\n');
    Ok(text)
}

/// The whole server. `web` is the folder with the built web app.
pub fn router(app: App, web: Option<&Path>) -> Router {
    let api = endpoints()
        .0
        .route("/api/health", get(health))
        .route("/api/{*rest}", axum::routing::any(async || ApiError::not_found("not_found", "This does not exist.")));
    let router = match web {
        // Every other address is a page of the web app, which finds out itself what to show.
        Some(folder) => api.fallback_service(
            ServeDir::new(folder)
                .append_index_html_on_directories(true)
                .fallback(ServeFile::new(folder.join("index.html"))),
        ),
        None => api.fallback(async || ApiError::not_found("not_found", "This server has no web app.")),
    };
    router
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn(headers))
        .layer(CatchPanicLayer::custom(panicked))
        .layer(TraceLayer::new_for_http().make_span_with(|request: &Request| {
            // Only the path. What people search for stays out of the log.
            tracing::info_span!("request", method = %request.method(), path = request.uri().path())
        }))
        .with_state(app)
}

async fn health(State(app): State<App>) -> Response {
    match app.store().pulse().await {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({ "ok": false }))).into_response(),
    }
}

fn panicked(_: Box<dyn Any + Send + 'static>) -> Response {
    ApiError::broken().into_response()
}

fn keep(uri: &Uri) -> HeaderValue {
    HeaderValue::from_static(if uri.path().starts_with("/api/") {
        "no-store"
    } else if uri.path().starts_with("/assets/") {
        // The name of such a file changes with its content.
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    })
}

async fn headers(request: Request, next: Next) -> Response {
    let keep = keep(request.uri());
    let mut response = next.run(request).await;
    // A missing file must not be remembered as missing.
    let keep = if response.status().is_success() { keep } else { HeaderValue::from_static("no-store") };
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (HeaderName::from_static("cross-origin-opener-policy"), "same-origin"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers.insert(header::CACHE_CONTROL, keep);
    response
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_operation_has_its_own_id() {
        assert_eq!(operation_id("get", "/api/teams/{id}/view"), "getTeamsIdView");
        assert_eq!(operation_id("post", "/api/sync-runs/{id}/accept"), "postSyncRunsIdAccept");
        let api = openapi().unwrap();
        let ids: Vec<&str> = api.lines().filter(|line| line.contains("\"operationId\"")).collect();
        assert!(ids.len() > 40);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    }
}
