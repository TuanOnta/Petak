//! What the web app and the collectors rely on.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::{fs, io::Write};

use axum::{
    body::Body,
    http::{Method, StatusCode, header},
};
use flate2::{Compression, write::GzEncoder};
use petak_api::auth::Role;
use serde_json::{Value, json};
use support::{As, PASSWORD, Server};

fn names(list: &Value, key: &str) -> Vec<String> {
    list.as_array().unwrap().iter().map(|one| one.pointer(key).unwrap().as_str().unwrap().to_owned()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_expected_answer_comes_back_over_http() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let expected: Value = serde_json::from_str(include_str!("../../../../fixtures/demo/expected.json")).unwrap();
    let teams = json!({ "mob": "Mobile", "mer": "Merchant", "sea": "Search", "pla": "Platform", "pay": "Payment", "dat": "Data", "par": "Partner", "int": "Internal tools" });
    for (name, answer) in expected["impact"].as_object().unwrap() {
        let impact = server.get(&viewer, &format!("/api/assets/{}/impact", server.id(name))).await.ok();
        let mut groups = names(&impact["groups"], "/group/name");
        groups.sort();
        assert_eq!(json!(groups), answer["groups"], "{name}");
        assert_eq!(impact["assetCount"], answer["assetCount"], "{name}");
        let found = server.get(&viewer, &format!("/api/search?q={name}")).await.ok();
        let item = found["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["group"]["name"] == **name && item["kind"] == "group")
            .unwrap()
            .clone();
        let view = answer["bestView"].as_str().map_or("No owner", |key| teams[key].as_str().unwrap());
        assert_eq!(item["view"]["name"], view, "{name}");
    }
    for answer in expected["routes"].as_array().unwrap() {
        let (from, to) = (answer["from"].as_str().unwrap(), answer["to"].as_str().unwrap());
        let found =
            server.get(&viewer, &format!("/api/routes?from={}&to={}", server.id(from), server.id(to))).await.ok();
        assert_eq!(found["reversed"], answer["reversed"], "{from} to {to}");
        if found["reversed"] == false {
            assert_eq!(found["total"], answer["total"], "{from} to {to}");
            let shortest: Vec<Vec<String>> = serde_json::from_value(answer["shortest"].clone()).unwrap();
            let ids: Vec<Vec<String>> =
                shortest.iter().map(|route| route.iter().map(|name| server.id(name)).collect()).collect();
            assert_eq!(found["routes"], json!(ids), "{from} to {to}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_view_of_a_failing_server() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let (payment, fraud) = (server.team("Payment"), server.id("legacy-fraud-vm"));
    let view = server.get(&viewer, &format!("/api/teams/{payment}/view?asset={fraud}")).await.ok();
    let impact = &view["impact"];
    assert_eq!((&impact["assetCount"], &impact["groupCount"]), (&json!(630), &json!(13)));
    assert_eq!(names(&impact["teams"], "/team/name"), ["Payment", "Merchant", "Platform", "Mobile"]);
    assert_eq!(names(&impact["teams"][0]["groups"], "/name"), ["payment", "payment-api"]);
    assert_eq!(impact["teams"][0]["team"]["channel"], "#team-payment");
    let shown = view["buildings"].as_array().unwrap().iter().filter(|building| building["state"] == "affected").count();
    assert_eq!(shown as u64 + impact["outside"].as_u64().unwrap(), 13);
    assert_eq!(
        view["buildings"].as_array().unwrap().iter().filter(|building| building["state"] == "selected").count(),
        1
    );
    // A failure travels along lines between affected buildings only.
    let state = |id: &Value| {
        view["buildings"].as_array().unwrap().iter().find(|one| one["id"] == *id).unwrap()["state"].clone()
    };
    for line in view["lines"].as_array().unwrap() {
        if line["lanes"].as_array().unwrap().iter().any(|lane| lane["affected"] == true) {
            assert_eq!(state(&line["from"]), "affected");
            assert_ne!(state(&line["to"]), "normal");
        }
    }
    let nobody = server.get(&viewer, &format!("/api/unowned/view?asset={fraud}")).await.ok();
    assert_eq!(nobody["impact"]["betterView"]["name"], "Payment");
    server
        .get(&viewer, "/api/teams/00000000-0000-0000-0000-000000000000/view")
        .await
        .fails(StatusCode::NOT_FOUND, "team_not_found");
    server
        .get(&viewer, &format!("/api/teams/{payment}/view?part=nonsense"))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_part");
    server.get(&viewer, "/api/teams/nonsense/view").await.fails(StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_asset_says_who_owns_it_and_how_we_know() {
    let server = Server::demo().await;
    let editor = server.person(Role::Editor).await;
    let payment = server.id("payment");
    let one = server.get(&editor, &format!("/api/assets/{payment}")).await.ok();
    assert_eq!(one["owner"]["team"]["name"], "Payment");
    assert_eq!(one["owner"]["text"], "Rule: namespace payment-*");
    assert_eq!((&one["assets"], &one["unit"]["many"]), (&json!(96), &json!("pods")));
    assert_eq!(names(&one["neededBy"], "/asset/name"), ["payment-api"]);
    assert_eq!(one["neededBy"][0]["proof"][0]["foundIn"], "Service selector");
    assert_eq!(one["callsUnknown"], false);

    let fraud = server.id("legacy-fraud-vm");
    let team = json!({ "teamId": server.team("Data") });
    server.send(&editor, Method::PUT, &format!("/api/assets/{fraud}/owner"), Some(team)).await.ok();
    let one = server.get(&editor, &format!("/api/assets/{fraud}")).await.ok();
    assert_eq!((&one["owner"]["team"]["name"], &one["owner"]["text"]), (&json!("Data"), &json!("Chosen by editor")));
    server
        .send(&editor, Method::PUT, &format!("/api/assets/{fraud}/owner"), Some(json!({ "teamId": null })))
        .await
        .ok();
    assert_eq!(server.get(&editor, &format!("/api/assets/{fraud}")).await.ok()["owner"]["team"], Value::Null);
    let gone = json!({ "teamId": "00000000-0000-0000-0000-000000000000" });
    server
        .send(&editor, Method::PUT, &format!("/api/assets/{fraud}/owner"), Some(gone))
        .await
        .fails(StatusCode::NOT_FOUND, "team_not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_suggestions_is_all_or_nothing() {
    let server = Server::demo().await;
    let editor = server.person(Role::Editor).await;
    let list = server.get(&editor, "/api/unowned").await.ok();
    assert_eq!((&list["total"], &list["assets"]), (&json!(3), &json!(3)));
    assert_eq!(names(&list["items"], "/group/name"), ["legacy-report-vm", "legacy-fraud-vm", "legacy-batch-vm"]);
    assert_eq!(
        names(&list["items"], "/suggestion/reason"),
        ["Only ledger calls it", "Only payment calls it", "Only ops-runner calls it"]
    );
    let choices = |extra: Option<Value>| {
        let mut items: Vec<Value> = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| json!({ "assetId": item["group"]["id"], "teamId": item["suggestion"]["team"]["id"] }))
            .collect();
        items.extend(extra);
        json!({ "items": items })
    };
    let bad = json!({ "assetId": "00000000-0000-0000-0000-000000000000", "teamId": null });
    server.post(&editor, "/api/owners/batch", choices(Some(bad))).await.fails(StatusCode::NOT_FOUND, "asset_not_found");
    assert_eq!(server.get(&editor, "/api/unowned").await.ok()["total"], 3);
    server.post(&editor, "/api/owners/batch", choices(None)).await.ok();
    assert_eq!(server.get(&editor, "/api/unowned").await.ok()["total"], 0);
    server
        .post(&editor, "/api/owners/batch", json!({ "items": [] }))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_batch");
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_can_be_tried_before_they_are_saved() {
    let server = Server::demo().await;
    let admin = server.person(Role::Admin).await;
    let now = server.get(&admin, "/api/team-rules").await.ok();
    assert_eq!((now["items"].as_array().unwrap().len(), &now["owned"], &now["unowned"]), (8, &json!(1344), &json!(3)));
    let mut items = now["items"].clone();
    let payment = items.as_array().unwrap().iter().position(|rule| rule["teamName"] == "Payment").unwrap();
    let found = items[payment]["assets"].as_u64().unwrap();
    items[payment]["enabled"] = json!(false);
    let tried = server.post(&admin, "/api/team-rules/preview", json!({ "items": items })).await.ok();
    assert_eq!(tried["unowned"].as_u64().unwrap(), found + 3);
    assert!(!names(&tried["districts"], "/name").contains(&"Payment".to_owned()));
    // Nothing was saved.
    assert_eq!(server.get(&admin, "/api/team-rules").await.ok()["unowned"], 3);

    items
        .as_array_mut()
        .unwrap()
        .push(json!({ "enabled": true, "field": "name", "patterns": ["legacy-*"], "teamName": "Old things" }));
    let saved = server.send(&admin, Method::PUT, "/api/team-rules", Some(json!({ "items": items }))).await.ok();
    assert_eq!(saved["items"][8]["assets"], 3);
    assert!(saved["items"][8]["teamId"].is_string());
    let bad = json!({ "items": [{ "enabled": true, "field": "label", "patterns": ["x"], "teamName": "X" }] });
    let error =
        server.post(&admin, "/api/team-rules/preview", bad).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_rule");
    assert_eq!(error["details"]["rule"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn drafts_leave_alone_what_is_already_decided() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "csv", "name": "Servers" })).await.ok();
    assert_eq!(source["token"], Value::Null);
    let id = source["id"].as_str().unwrap();
    let file = "name,type,namespace\na,server,payment-prod\nb,server,payment-staging\nc,server,search\n";
    server.file(&admin, &format!("/api/sources/{id}/csv/import"), file).await.ok();
    let draft = server.get(&admin, "/api/team-rules/draft").await.ok();
    assert_eq!(names(&draft["items"], "/teamName"), ["Payment", "Search"]);
    assert_eq!((&draft["items"][0]["assets"], &draft["unowned"]), (&json!(2), &json!(0)));
    assert_eq!(names(&draft["districts"], "/name"), ["Payment", "Search"]);
    server.send(&admin, Method::PUT, "/api/team-rules", Some(json!({ "items": [draft["items"][0]] }))).await.ok();
    let draft = server.get(&admin, "/api/team-rules/draft").await.ok();
    assert_eq!(names(&draft["items"], "/teamName"), ["Payment", "Search"]);
    assert!(draft["items"][0]["id"].is_string() && draft["items"][1]["id"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_csv_file_is_checked_and_then_imported() {
    let server = Server::demo().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "csv", "name": "Servers" })).await.ok();
    let path = format!("/api/sources/{}/csv", source["id"].as_str().unwrap());
    let file = "Hostname,Kind,Owner,Upstream\nsrv-1,server,Merchant,payment\nsrv-2,server,Nobody,\n";
    let check = server.file(&admin, &format!("{path}/check"), file).await.ok();
    assert_eq!(
        (&check["rows"], &check["good"], &check["problemCount"], &check["blocked"]),
        (&json!(2), &json!(1), &json!(1), &Value::Null)
    );
    assert_eq!(names(&check["columns"], "/holds"), ["name", "type", "team", "called_by"]);
    assert_eq!(check["problems"][0], json!({ "row": 3, "message": "There is no team called Nobody" }));
    let done = server.file(&admin, &format!("{path}/import"), file).await.ok();
    assert_eq!((&done["seen"], &done["complete"]), (&json!(1), &json!(false)));
    // Leaving the team out makes both rows fine.
    let done = server.file(&admin, &format!("{path}/import?columns=name,type,,called_by"), file).await.ok();
    assert_eq!((&done["seen"], &done["added"], &done["complete"]), (&json!(2), &json!(1), &json!(true)));
    let one = server.get(&admin, &format!("/api/assets/{}", server.id("srv-1"))).await.ok();
    assert_eq!(names(&one["neededBy"], "/asset/name"), ["payment"]);
    assert_eq!(one["neededBy"][0]["proof"][0]["foundIn"], "CSV file");

    let blocked = server.file(&admin, &format!("{path}/check"), "a,b\n1,2\n").await.ok();
    assert_eq!(blocked["blocked"], "Choose which column holds the name.");
    server
        .file(&admin, &format!("{path}/import"), "a,b\n1,2\n")
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_file");
    server
        .file(&admin, &format!("{path}/check?columns=x"), file)
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_columns");
    let huge = "a".repeat(51 * 1024 * 1024);
    server.file(&admin, &format!("{path}/check"), &huge).await.fails(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_collector_sends_snapshots_for_its_own_source_only() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let token = source["token"].as_str().unwrap();
    let file = source["collectorFile"].as_str().unwrap();
    assert!(
        file.contains(token)
            && file.contains("https://petak.example")
            && file.contains("petak:test")
            && !file.contains("{{")
    );
    // The token is never shown again.
    let again = server.get(&admin, &format!("/api/sources/{}/collector.yaml", source["id"].as_str().unwrap())).await;
    assert_eq!(again.headers[header::CONTENT_TYPE], "application/yaml");
    assert!(!again.text().contains(token));

    let collector = As::collector(token);
    let snapshot = json!({
        "complete": true,
        "assets": [{ "externalId": "a", "type": "service", "name": "a" }, { "externalId": "b", "type": "database", "name": "b" }],
        "edges": [{ "from": { "here": "a" }, "to": { "here": "b" }, "kind": "calls", "evidence": { "over": "TCP 5432" } }],
        "problems": []
    });
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    packed.write_all(snapshot.to_string().as_bytes()).unwrap();
    let request = server
        .request(&collector, Method::POST, "/api/ingest/snapshot")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_ENCODING, "gzip")
        .body(Body::from(packed.finish().unwrap()))
        .unwrap();
    assert_eq!(server.raw(request).await.ok()["seen"], 2);
    assert_eq!(server.app.copy().graph.len(), 2);

    let mut foreign = snapshot.clone();
    foreign["edges"][0]["from"] = json!({ "other": server.id("a") });
    server.post(&collector, "/api/ingest/snapshot", foreign).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "not_yours");
    server
        .post(&collector, "/api/ingest/snapshot", json!({ "assets": 1 }))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_input");

    // A new token replaces the old one at once.
    let path = format!("/api/sources/{}/token", source["id"].as_str().unwrap());
    let new = server.post(&admin, &path, json!({})).await.ok();
    server.post(&collector, "/api/ingest/snapshot", snapshot.clone()).await.fails(StatusCode::FORBIDDEN, "not_allowed");
    server.post(&As::collector(new["token"].as_str().unwrap()), "/api/ingest/snapshot", snapshot).await.ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn unpacking_a_small_file_cannot_fill_the_memory() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    let spaces = vec![b' '; 1024 * 1024];
    for _ in 0..201 {
        packed.write_all(&spaces).unwrap();
    }
    let request = server
        .request(&As::collector(source["token"].as_str().unwrap()), Method::POST, "/api/ingest/snapshot")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_ENCODING, "gzip")
        .body(Body::from(packed.finish().unwrap()))
        .unwrap();
    server.raw(request).await.fails(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_gives_nothing_away() {
    let server = Server::new().await;
    server.person(Role::Admin).await;
    let sign_in = async |email: &str, password: &str| {
        server.post(&As::nobody(), "/api/session", json!({ "email": email, "password": password })).await
    };
    let known = sign_in("admin@example.com", "wrong password").await.fails(StatusCode::UNAUTHORIZED, "wrong_sign_in");
    let unknown =
        sign_in("someone@example.com", "wrong password").await.fails(StatusCode::UNAUTHORIZED, "wrong_sign_in");
    assert_eq!(known, unknown);
    for _ in 0..4 {
        sign_in("admin@example.com", "wrong password").await.fails(StatusCode::UNAUTHORIZED, "wrong_sign_in");
        sign_in("someone@example.com", "wrong password").await.fails(StatusCode::UNAUTHORIZED, "wrong_sign_in");
    }
    // Now even the right password has to wait, and an account that does not exist behaves the same.
    let known = sign_in("ADMIN@example.com ", PASSWORD).await.fails(StatusCode::TOO_MANY_REQUESTS, "try_later");
    let unknown = sign_in("someone@example.com", PASSWORD).await.fails(StatusCode::TOO_MANY_REQUESTS, "try_later");
    assert_eq!(known["code"], unknown["code"]);
    let seconds = known["details"]["seconds"].as_u64().unwrap();
    assert!((1..=3).contains(&seconds), "{seconds}");
    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    let reply = sign_in("admin@example.com", PASSWORD).await;
    let cookie = reply.headers[header::SET_COOKIE].to_str().unwrap().to_owned();
    for part in ["HttpOnly", "Secure", "SameSite=Lax", "Max-Age=43200"] {
        assert!(cookie.contains(part), "{part}");
    }
    // The database never holds the value of the cookie.
    let value = cookie.split(['=', ';']).nth(1).unwrap();
    assert_eq!(server.db.count(&format!("SELECT count(*) FROM sessions WHERE token_hash = '{value}'")).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_end() {
    let server = Server::new().await;
    let (admin, viewer) = (server.person(Role::Admin).await, server.person(Role::Viewer).await);
    assert_eq!(server.get(&viewer, "/api/session").await.ok()["user"]["role"], "viewer");
    server.send(&viewer, Method::DELETE, "/api/session", None).await.ok();
    assert_eq!(
        server.get(&viewer, "/api/session").await.ok(),
        json!({ "user": null, "hasAccounts": true, "hasSources": null })
    );

    let viewer = server.person(Role::Viewer).await;
    let change = json!({ "current": "nonsense nonsense", "new": "another long password" });
    server
        .send(&viewer, Method::PUT, "/api/session/password", Some(change))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "wrong_password");
    let change = json!({ "current": PASSWORD, "new": "short" });
    server
        .send(&viewer, Method::PUT, "/api/session/password", Some(change))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "weak_password");
    let change = json!({ "current": PASSWORD, "new": "another long password" });
    server.send(&viewer, Method::PUT, "/api/session/password", Some(change)).await.ok();
    server.get(&viewer, "/api/city").await.fails(StatusCode::UNAUTHORIZED, "not_signed_in");

    // A disabled person is signed out at once.
    let editor = server.person(Role::Editor).await;
    let users = server.get(&admin, "/api/users").await.ok();
    let id = |role: &str| {
        users["items"].as_array().unwrap().iter().find(|user| user["role"] == role).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let off = json!({ "name": "Ed", "role": "editor", "disabled": true });
    server.send(&admin, Method::PATCH, &format!("/api/users/{}", id("editor")), Some(off)).await.ok();
    server.get(&editor, "/api/city").await.fails(StatusCode::UNAUTHORIZED, "not_signed_in");
    let off = json!({ "name": "Ad", "role": "viewer", "disabled": false });
    server
        .send(&admin, Method::PATCH, &format!("/api/users/{}", id("admin")), Some(off))
        .await
        .fails(StatusCode::CONFLICT, "last_admin");

    let log = server.get(&admin, "/api/audit").await.ok();
    assert_eq!(log["items"][0]["text"], "Disabled Ed");
    assert_eq!(log["items"][0]["who"], "admin");
    let text = log.to_string();
    assert!(!text.contains(PASSWORD) && !text.contains("argon2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn connections_and_flows_by_people() {
    let server = Server::demo().await;
    let editor = server.person(Role::Editor).await;
    let (a, b) = (server.id("notif"), server.id("legacy-batch-vm"));
    let input = json!({ "from": a, "to": b, "kind": "calls", "over": "TCP 22" });
    let made = server.post(&editor, "/api/edges", input.clone()).await.ok();
    server.post(&editor, "/api/edges", input).await.fails(StatusCode::CONFLICT, "connection_exists");
    server
        .post(&editor, "/api/edges", json!({ "from": a, "to": a, "kind": "calls" }))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "same_asset");
    let routes = server.get(&editor, &format!("/api/routes?from={a}&to={b}")).await.ok();
    assert_eq!(routes["steps"][0]["proof"][0]["foundIn"], "Added by editor");
    assert_eq!(routes["steps"][0]["proof"][0]["manual"], true);

    let edge = made["id"].as_str().unwrap();
    let flow = server.post(&editor, "/api/flows", json!({ "name": "Backup", "color": 3, "edges": [edge] })).await.ok();
    server
        .post(&editor, "/api/flows", json!({ "name": "Backup", "color": 3, "edges": [edge] }))
        .await
        .fails(StatusCode::CONFLICT, "flow_exists");
    server
        .post(&editor, "/api/flows", json!({ "name": "X", "color": 4, "edges": [edge] }))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_color");
    let routes = server.get(&editor, &format!("/api/routes?from={a}&to={b}")).await.ok();
    assert_eq!(routes["flows"][0]["name"], "Backup");
    let path = format!("/api/flows/{}", flow["id"].as_str().unwrap());
    server
        .send(&editor, Method::PATCH, &path, Some(json!({ "name": "Backups", "color": 2, "edges": [edge] })))
        .await
        .ok();
    server.send(&editor, Method::DELETE, &format!("/api/edges/{edge}"), None).await.ok();
    let flows = server.get(&editor, "/api/flows").await.ok();
    let mine = flows["items"].as_array().unwrap().iter().find(|flow| flow["name"] == "Backups").unwrap().clone();
    assert_eq!(mine["edges"], json!([]));
    // A connection that a source reported stays.
    let one = server.get(&editor, &format!("/api/assets/{}", server.id("payment"))).await.ok();
    let reported = one["needs"][0]["proof"][0]["id"].as_str().unwrap();
    server
        .send(&editor, Method::DELETE, &format!("/api/edges/{reported}"), None)
        .await
        .fails(StatusCode::NOT_FOUND, "connection_not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_picker_shows_connected_assets_first() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let from = server.id("lb-public");
    let targets = server.get(&viewer, &format!("/api/routes/targets?from={from}")).await.ok();
    let steps: Vec<u64> =
        targets["items"].as_array().unwrap().iter().map(|one| one["steps"].as_u64().unwrap()).collect();
    assert!(steps.is_sorted() && steps[0] == 1);
    let found = server.get(&viewer, &format!("/api/routes/targets?from={from}&q=database")).await.ok();
    let steps: Vec<Option<u64>> = found["items"].as_array().unwrap().iter().map(|one| one["steps"].as_u64()).collect();
    let first_without = steps.iter().position(Option::is_none).unwrap();
    assert!(first_without > 0 && steps[first_without..].iter().all(Option::is_none));
    let back = server.get(&viewer, &format!("/api/routes/targets?to={from}&q=payment")).await.ok();
    assert_eq!(back["items"][0]["steps"], Value::Null);
    assert_eq!(back["items"][0]["reversed"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_home_page_says_what_needs_attention() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let home = server.get(&viewer, "/api/home").await.ok();
    assert_eq!(names(&home["attention"], "/group/name"), ["legacy-report-vm", "pg-transactions", "search-index"]);
    assert_eq!((&home["attention"][2]["lost"], &home["attention"][2]["of"]), (&json!(1), &json!(13)));
    assert_eq!(
        names(&home["changes"], "/text"),
        [
            "search-index lost 1 of 13 instances",
            "payment started calling legacy-fraud-vm",
            "refund-api was added",
            "redis-session moved to the Data team"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn members_have_pages() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let path = format!("/api/assets/{}/members", server.id("payment"));
    let first = server.get(&viewer, &format!("{path}?limit=11")).await.ok();
    assert_eq!((&first["first"], &first["total"], &first["previous"]), (&json!(1), &json!(96), &Value::Null));
    let next = first["next"].as_str().unwrap().replace(' ', "%20");
    let second = server.get(&viewer, &format!("{path}?limit=11&cursor={next}")).await.ok();
    assert_eq!(second["first"], 12);
    let previous = second["previous"].as_str().unwrap().replace(' ', "%20");
    assert_eq!(server.get(&viewer, &format!("{path}?limit=11&cursor={previous}")).await.ok()["items"], first["items"]);
    server.get(&viewer, &format!("{path}?cursor=nonsense")).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_cursor");
    let index = format!("/api/assets/{}/members?missing=true", server.id("search-index"));
    let missing = server.get(&viewer, &index).await.ok();
    assert_eq!(missing["total"], 1);
    assert!(missing["items"][0]["missingSince"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_web_app_and_its_headers() {
    let folder = std::env::temp_dir().join(format!("petak-web-{}", std::process::id()));
    fs::create_dir_all(folder.join("assets")).unwrap();
    fs::write(folder.join("index.html"), "<title>petak</title>").unwrap();
    fs::write(folder.join("assets/app-1a2b.js"), "1").unwrap();
    let server = Server::with_web(Some(folder.clone())).await;
    let nobody = As::nobody();
    for page in ["/", "/city", "/teams/some-id/view?asset=1"] {
        let reply = server.get(&nobody, page).await;
        assert_eq!((reply.status, reply.text().as_str()), (StatusCode::OK, "<title>petak</title>"), "{page}");
        assert_eq!(reply.headers[header::CACHE_CONTROL], "no-cache");
        assert!(reply.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap().contains("default-src 'self'"));
        assert_eq!(reply.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(reply.headers[header::REFERRER_POLICY], "no-referrer");
    }
    let script = server.get(&nobody, "/assets/app-1a2b.js").await;
    assert!(script.headers[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));
    server.get(&nobody, "/api/nonsense").await.fails(StatusCode::NOT_FOUND, "not_found");
    let health = server.get(&nobody, "/api/health").await;
    assert_eq!(health.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(health.ok(), json!({ "ok": true }));
    let _ = fs::remove_dir_all(folder);
}
