//! Every endpoint, with every role: allowed and refused.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::collections::BTreeMap;

use axum::http::{Method, StatusCode};
use petak_api::{auth::Role, server};
use serde_json::{Value, json};
use support::{As, Server};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Needs {
    /// Anyone, even without an account.
    Nothing,
    Role(Role),
    /// The token of a source, and nothing else.
    Token,
    /// Anyone who is signed in, or the token of a bot.
    Asker,
}

use Needs::{Asker, Nothing, Token};
const VIEWER: Needs = Needs::Role(Role::Viewer);
const EDITOR: Needs = Needs::Role(Role::Editor);
const ADMIN: Needs = Needs::Role(Role::Admin);

/// A new endpoint fails this test until someone decides here who may use it.
const TABLE: &[(&str, &str, Needs)] = &[
    ("get", "/api/session", Nothing),
    ("post", "/api/session", Nothing),
    ("delete", "/api/session", Nothing),
    ("put", "/api/session/password", VIEWER),
    ("get", "/api/city", VIEWER),
    ("get", "/api/home", VIEWER),
    ("get", "/api/search", VIEWER),
    ("get", "/api/teams", VIEWER),
    ("post", "/api/teams", ADMIN),
    ("patch", "/api/teams/{id}", ADMIN),
    ("delete", "/api/teams/{id}", ADMIN),
    ("get", "/api/teams/{id}/view", VIEWER),
    ("get", "/api/teams/{id}/groups", VIEWER),
    ("get", "/api/unowned", VIEWER),
    ("get", "/api/unowned/view", VIEWER),
    ("get", "/api/assets/{id}", VIEWER),
    ("delete", "/api/assets/{id}", ADMIN),
    ("get", "/api/assets/{id}/impact", VIEWER),
    ("get", "/api/assets/{id}/members", VIEWER),
    ("get", "/api/assets/{id}/changes", VIEWER),
    ("get", "/api/changes", VIEWER),
    ("get", "/api/changes/days", VIEWER),
    ("get", "/api/weak-spots", VIEWER),
    ("get", "/api/missing", VIEWER),
    ("delete", "/api/missing", ADMIN),
    ("get", "/api/impact", VIEWER),
    ("get", "/api/export/{list}", VIEWER),
    ("put", "/api/assets/{id}/owner", EDITOR),
    ("put", "/api/assets/{id}/note", EDITOR),
    ("put", "/api/assets/{id}/calls", EDITOR),
    ("get", "/api/unknown-calls", VIEWER),
    ("get", "/api/ask", Asker),
    ("get", "/api/bots", ADMIN),
    ("post", "/api/bots", ADMIN),
    ("delete", "/api/bots/{id}", ADMIN),
    ("post", "/api/owners/batch", EDITOR),
    ("get", "/api/routes", VIEWER),
    ("get", "/api/routes/targets", VIEWER),
    ("get", "/api/team-rules", VIEWER),
    ("put", "/api/team-rules", ADMIN),
    ("post", "/api/team-rules/preview", ADMIN),
    ("get", "/api/team-rules/draft", ADMIN),
    ("get", "/api/flows", VIEWER),
    ("post", "/api/flows", EDITOR),
    ("patch", "/api/flows/{id}", EDITOR),
    ("delete", "/api/flows/{id}", EDITOR),
    ("post", "/api/edges", EDITOR),
    ("post", "/api/edges/batch", EDITOR),
    ("delete", "/api/edges/{id}", EDITOR),
    ("get", "/api/sources", VIEWER),
    ("post", "/api/sources", ADMIN),
    ("patch", "/api/sources/{id}", ADMIN),
    ("delete", "/api/sources/{id}", ADMIN),
    ("post", "/api/sources/{id}/token", ADMIN),
    ("get", "/api/sources/{id}/collector.yaml", ADMIN),
    ("post", "/api/sources/{id}/csv/check", ADMIN),
    ("post", "/api/sources/{id}/csv/import", ADMIN),
    ("post", "/api/sync-runs/{id}/accept", ADMIN),
    ("get", "/api/users", ADMIN),
    ("post", "/api/users", ADMIN),
    ("patch", "/api/users/{id}", ADMIN),
    ("put", "/api/users/{id}/password", ADMIN),
    ("get", "/api/audit", ADMIN),
    ("post", "/api/ingest/snapshot", Token),
];

#[test]
fn the_table_has_every_endpoint() {
    let api: Value = serde_json::from_str(&server::openapi().unwrap()).unwrap();
    let mut described: Vec<(String, String)> = api["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, methods)| {
            let methods = methods
                .as_object()
                .unwrap()
                .keys()
                .filter(|key| ["get", "put", "post", "patch", "delete"].contains(&key.as_str()));
            methods.map(|method| (path.clone(), method.clone())).collect::<Vec<_>>()
        })
        .collect();
    let mut table: Vec<(String, String)> =
        TABLE.iter().map(|(method, path, _)| ((*path).to_owned(), (*method).to_owned())).collect();
    described.sort();
    table.sort();
    assert_eq!(described, table);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_role_gets_what_it_may_and_nothing_else() {
    let server = Server::demo().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "cluster" })).await.ok();
    let token = source["token"].as_str().unwrap().to_owned();
    let bot = server.post(&admin, "/api/bots", json!({ "name": "chat" })).await.ok();
    let people: BTreeMap<&str, (As, Option<Role>)> = [
        ("nobody", (As::nobody(), None)),
        ("viewer", (server.person(Role::Viewer).await, Some(Role::Viewer))),
        ("editor", (server.person(Role::Editor).await, Some(Role::Editor))),
        ("admin", (admin, Some(Role::Admin))),
        ("collector", (As::collector(&token), None)),
        ("bot", (As::collector(bot["token"].as_str().unwrap()), None)),
        ("wrong token", (As::collector("0000"), None)),
    ]
    .into();
    for (method, path, needs) in TABLE {
        if path.starts_with("/api/session") && *method != "get" && *method != "put" {
            // Signing in and out would change who is asking. They have their own tests.
            continue;
        }
        for (name, (who, role)) in &people {
            // Nothing exists under this ID, and no body is valid, so an allowed request changes nothing.
            let path = path
                .replace("{list}", "unowned")
                .replace("{id}", if path.contains("sync-runs") { "0" } else { "00000000-0000-0000-0000-000000000000" });
            let body = (*method != "get").then(|| json!({ "nothing": "valid" }));
            let reply =
                server.send(who, Method::from_bytes(method.to_uppercase().as_bytes()).unwrap(), &path, body).await;
            let refused = [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN].contains(&reply.status);
            let allowed = match needs {
                Nothing => true,
                Needs::Role(needed) => role.is_some_and(|role| role >= *needed),
                Token => *name == "collector",
                Asker => role.is_some() || *name == "bot",
            };
            assert_eq!(!refused, allowed, "{name}: {method} {path} answered {} {}", reply.status, reply.text());
            if refused {
                // A token at the wrong door is refused. Everywhere else a token is nobody.
                let has_token = ["collector", "bot", "wrong token"].contains(name);
                let expected = match needs {
                    Token | Asker if has_token => StatusCode::FORBIDDEN,
                    Token | Asker => StatusCode::UNAUTHORIZED,
                    Nothing | Needs::Role(_) if role.is_none() => StatusCode::UNAUTHORIZED,
                    Nothing | Needs::Role(_) => StatusCode::FORBIDDEN,
                };
                assert_eq!(reply.status, expected, "{name}: {method} {path}");
            }
            assert_ne!(reply.status, StatusCode::INTERNAL_SERVER_ERROR, "{name}: {method} {path} {}", reply.text());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_of_another_site_cannot_change_anything() {
    let server = Server::demo().await;
    let admin = server.person(Role::Admin).await;
    for origin in [Some("https://evil.example"), Some("null"), None] {
        let mut request = server.request(&admin, Method::POST, "/api/teams").header("content-type", "application/json");
        request.headers_mut().unwrap().remove("origin");
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let reply = server.raw(request.body(json!({ "name": "Evil" }).to_string().into()).unwrap()).await;
        reply.fails(StatusCode::FORBIDDEN, "not_allowed");
    }
    // Reading needs no origin, because browsers do not send one.
    let mut request = server.request(&admin, Method::GET, "/api/teams");
    request.headers_mut().unwrap().remove("origin");
    let teams = server.raw(request.body(axum::body::Body::empty()).unwrap()).await.ok();
    assert_eq!(teams["items"].as_array().unwrap().len(), 8);
}
