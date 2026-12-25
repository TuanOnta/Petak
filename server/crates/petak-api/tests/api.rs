//! What the web app and the collectors rely on.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::{collections::BTreeMap, fs, io::Write};

use axum::{
    body::Body,
    http::{Method, StatusCode, header},
};
use flate2::{Compression, write::GzEncoder};
use petak_api::{app::now, auth::Role};
use petak_core::snapshot::{Snapshot, SnapshotAsset};
use serde_json::{Value, json};
use support::{As, PASSWORD, Server, database};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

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
    assert_eq!(
        (&one["needsTotal"], &one["neededByTotal"]),
        (&json!(one["needs"].as_array().unwrap().len()), &json!(1))
    );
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
async fn people_write_down_what_to_do() {
    let server = Server::demo().await;
    let (editor, admin) = (server.person(Role::Editor).await, server.person(Role::Admin).await);
    let payment = server.id("payment");
    let path = format!("/api/assets/{payment}/note");
    let set = async |note: Value| server.send(&editor, Method::PUT, &path, Some(note)).await;
    let read = async || server.get(&editor, &format!("/api/assets/{payment}")).await.ok()["note"].clone();
    assert_eq!(read().await, Value::Null);
    set(json!({ "text": "  Restart it once.\r\nThen call the bank.  ", "link": " https://wiki.example/payment " }))
        .await
        .ok();
    let note = read().await;
    assert_eq!(note["text"], "Restart it once.\nThen call the bank.");
    assert_eq!((&note["link"], &note["by"]), (&json!("https://wiki.example/payment"), &json!("editor")));

    // Only something that a browser opens as a page, and never a secret.
    for link in ["javascript:alert(1)", "wiki.example", "file:///etc/passwd", "https://"] {
        set(json!({ "link": link })).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_link");
    }
    let error = set(json!({ "link": "https://ana:secret@wiki.example/" })).await;
    assert!(!error.text().contains("secret"));
    error.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_link");
    set(json!({ "text": "x".repeat(2_001) })).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_note");
    assert_eq!(read().await, note);

    set(json!({ "text": " ", "link": "" })).await.ok();
    assert_eq!(read().await, Value::Null);
    let log = server.get(&admin, "/api/audit").await.ok();
    let texts = names(&log["items"], "/text");
    assert_eq!(texts[0], "Removed the note about payment");
    assert!(texts.contains(&"Changed the note about payment".to_owned()));
    // A pod has no note of its own.
    let pod = server.get(&editor, &format!("/api/assets/{payment}/members?limit=1")).await.ok();
    let pod = pod["items"][0]["id"].as_str().unwrap().to_owned();
    server
        .send(&editor, Method::PUT, &format!("/api/assets/{pod}/note"), Some(json!({ "text": "x" })))
        .await
        .fails(StatusCode::NOT_FOUND, "asset_not_found");
}

/// Only a few owners change in memory. That must look the same as loading everything again.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_owner_is_the_same_in_memory_and_in_the_database() {
    let server = Server::demo().await;
    let editor = server.person(Role::Editor).await;
    let (fraud, payment) = (server.id("legacy-fraud-vm"), server.id("payment"));
    let choose = async |team: Option<String>| {
        let items = [&fraud, &payment].map(|asset| json!({ "assetId": asset, "teamId": team }));
        server.post(&editor, "/api/owners/batch", json!({ "items": items })).await.ok();
    };
    let shown = async || {
        let mut all = Vec::new();
        for path in ["/api/city", "/api/teams", "/api/unowned", "/api/search?q=data"] {
            all.push(server.get(&editor, path).await.ok());
        }
        json!(all)
    };
    for team in [Some(server.team("Data")), None] {
        choose(team).await;
        let quick = shown().await;
        let fresh = petak_api::app::App::start(server.db.store.clone(), server.app.settings().clone()).await.unwrap();
        assert_eq!(server.app.copy().pulse, fresh.copy().pulse);
        let same = petak_api::server::router(fresh, None);
        let whole = Server::over(&server, same);
        let mut all = Vec::new();
        for path in ["/api/city", "/api/teams", "/api/unowned", "/api/search?q=data"] {
            all.push(whole.get(&editor, path).await.ok());
        }
        assert_eq!(quick, json!(all));
    }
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
async fn a_failing_host_lights_up_the_lines_to_what_runs_on_it() {
    let server = Server::demo().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "csv", "name": "Servers" })).await.ok();
    let path = format!("/api/sources/{}/csv/import", source["id"].as_str().unwrap());
    let file = "name,type,team,called_by,runs_on\n\
        box,server,Data,,\n\
        orders-db,database,Data,orders,box\n\
        orders-cache,cache,Data,orders,\n\
        orders,service,Data,,\n";
    server.file(&admin, &path, file).await.ok();
    let lit = async |asset: &str| -> Vec<String> {
        let path = format!("/api/teams/{}/view?asset={}", server.team("Data"), server.id(asset));
        let view = server.get(&admin, &path).await.ok();
        let name = |id: &Value| {
            let all = view["buildings"].as_array().unwrap();
            all.iter().find(|one| one["id"] == *id).unwrap()["name"].as_str().unwrap().to_owned()
        };
        let lines = view["lines"].as_array().unwrap().iter();
        let lit = lines.filter(|line| line["lanes"].as_array().unwrap().iter().any(|lane| lane["affected"] == true));
        let mut lit: Vec<String> = lit.map(|line| format!("{} > {}", name(&line["from"]), name(&line["to"]))).collect();
        lit.sort();
        lit
    };
    assert_eq!(lit("box").await, ["orders > orders-db", "orders-db > box"]);
    // The database fails, and the server below it goes on.
    assert_eq!(lit("orders-db").await, ["orders > orders-db"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_import_goes_on_when_the_page_is_closed() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "csv", "name": "Servers" })).await.ok();
    let path = format!("/api/sources/{}/csv/import", source["id"].as_str().unwrap());
    let rows: String = (0..20_000).map(|number| format!("server-{number},server\n")).collect();
    let file = format!("name,type\n{rows}");
    let running = "SELECT count(*) FROM sync_runs WHERE status = 'running'";
    let mut request = Box::pin(server.file(&admin, &path, &file));
    loop {
        tokio::select! {
            _ = &mut request => panic!("the import was too quick to interrupt"),
            () = tokio::time::sleep(std::time::Duration::from_millis(2)) => {}
        }
        if server.db.count(running).await == 1 {
            break;
        }
    }
    drop(request);
    // First it is saved, and right after that it is on the map.
    for _ in 0..300 {
        if server.db.count(running).await == 0 && !server.app.copy().graph.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let run = server.get(&admin, "/api/sources").await.ok()["items"][0]["lastRun"].clone();
    assert_eq!((&run["state"], &run["seen"]), (&json!("complete"), &json!(20_000)));
    // The time it took is real, and people see the new assets.
    let time = |key: &str| time::OffsetDateTime::parse(run[key].as_str().unwrap(), &Rfc3339).unwrap();
    assert!(time("finishedAt") > time("startedAt"));
    assert_eq!(server.app.copy().graph.len(), 20_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_collector_that_stops_is_noticed() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let id: petak_core::ids::SourceId = source["id"].as_str().unwrap().parse().unwrap();
    let quiet = async || server.get(&admin, "/api/sources").await.ok()["items"][0]["quietSince"].clone();
    let now = petak_api::app::now();
    let sync = async |minutes_ago: i64| {
        let all = petak_core::snapshot::Snapshot {
            complete: true,
            assets: vec![database::group("a", "x")],
            ..petak_core::snapshot::Snapshot::default()
        };
        server.db.store.sync(id, all, now - time::Duration::minutes(minutes_ago)).await.unwrap();
    };
    assert_eq!(quiet().await, Value::Null);
    sync(130).await;
    // Once can be a person who tried it. Nobody expects a second time.
    assert_eq!(quiet().await, Value::Null);
    sync(120).await;
    assert!(quiet().await.is_string());
    // The command line warns too. When a cluster fails, its collector fails with it.
    let line = <Line as clap::Parser>::parse_from(["petak", "a"]);
    let ask = async || petak_api::ask::impact(&server.db.store, &line.args).await.unwrap();
    let answer = ask().await;
    assert!(answer.starts_with("Careful: Production has sent nothing since "), "{answer}");
    assert!(answer.ends_with("a holds up nothing else that petak knows of."), "{answer}");
    sync(1).await;
    assert_eq!(quiet().await, Value::Null);
    assert!(ask().await.starts_with("a holds up"));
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
    // A clue is no way around that.
    let mut foreign = snapshot.clone();
    foreign["clues"] = json!([{ "from": { "here": "a" }, "to": { "other": server.id("b") }, "kind": "calls" }]);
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

/// Sending many guesses at the same moment must not get around the wait, and must not fill the memory.
#[tokio::test(flavor = "multi_thread")]
async fn guessing_in_parallel_does_not_help() {
    let server = Server::new().await;
    let viewer = server.person(Role::Viewer).await;
    let guess = json!({ "email": "viewer@example.com", "password": "wrong password" });
    let nobody = As::nobody();
    let guesses = (0..30).map(|_| server.post(&nobody, "/api/session", guess.clone()));
    let mut answers: Vec<StatusCode> = Vec::new();
    for reply in futures_util::future::join_all(guesses).await {
        answers.push(reply.status);
    }
    let checked = answers.iter().filter(|status| **status == StatusCode::UNAUTHORIZED).count();
    assert_eq!(checked, 5, "{answers:?}");
    assert!(answers.iter().all(|status| [401, 429].contains(&status.as_u16())));

    // Someone with a stolen session cannot guess the password on another page either.
    let change = json!({ "current": "wrong password", "new": "another long password" });
    let path = "/api/session/password";
    server.send(&viewer, Method::PUT, path, Some(change)).await.fails(StatusCode::TOO_MANY_REQUESTS, "try_later");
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
async fn weak_spots_say_why_one_failure_is_enough() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let all = server.get(&viewer, "/api/weak-spots").await.ok();
    assert_eq!(names(&all["items"], "/group/name")[..2], ["legacy-report-vm", "legacy-fraud-vm"]);
    assert_eq!(
        (&all["items"][1]["reason"], &all["items"][1]["holdsAssets"]),
        (&json!("There is only one"), &json!(630))
    );
    let nobody = server.get(&viewer, "/api/weak-spots?team=nobody").await.ok();
    assert_eq!(nobody["total"], 3);

    // Four pods look safe, until they turn out to share one node.
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Small" })).await.ok();
    let asset = |id: &str, kind: &str, parent: Option<&str>| json!({ "externalId": id, "type": kind, "name": id, "parent": parent });
    let edge =
        |from: &str, to: &str, kind: &str| json!({ "from": { "here": from }, "to": { "here": to }, "kind": kind });
    let pods: Vec<String> = (1..=4).map(|number| format!("api-{number}")).collect();
    let mut assets = vec![
        asset("api", "deployment", None),
        asset("shop", "service", None),
        asset("node-77", "kubernetes-node", None),
    ];
    assets.extend(pods.iter().map(|pod| asset(pod, "pod", Some("api"))));
    let mut edges = vec![edge("shop", "api", "calls")];
    edges.extend(pods.iter().map(|pod| edge(pod, "node-77", "runs_on")));
    let collector = As::collector(source["token"].as_str().unwrap());
    let snapshot = json!({ "complete": true, "assets": assets, "edges": edges });
    server.post(&collector, "/api/ingest/snapshot", snapshot).await.ok();
    let all = server.get(&viewer, "/api/weak-spots").await.ok();
    let found = all["items"].as_array().unwrap().iter().find(|one| one["group"]["name"] == "api").unwrap();
    assert_eq!((&found["reason"], &found["host"]["name"]), (&json!("All 4 pods run on node-77"), &json!("node-77")));
}

#[tokio::test(flavor = "multi_thread")]
async fn several_things_can_fail_at_once() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let ids = |names: &[&str]| names.iter().map(|name| server.id(name)).collect::<Vec<_>>().join(",");
    let ask = async |assets: String| server.get(&viewer, &format!("/api/impact?assets={assets}")).await;
    // One alone is the same as on the map.
    let one = ask(ids(&["legacy-fraud-vm"])).await.ok();
    assert_eq!((&one["assetCount"], &one["groupCount"]), (&json!(630), &json!(13)));
    assert_eq!(names(&one["teams"], "/team/name"), ["Payment", "Merchant", "Platform", "Mobile"]);
    let first = &one["crossings"][0];
    assert_eq!((&first["from"], &first["to"]), (&json!("nobody"), &json!(server.team("Payment"))));
    assert_eq!((&first["distance"], first["flows"].as_array().unwrap().len()), (&json!(0), 1));
    assert_eq!(one["crossings"].as_array().unwrap().len(), 4);

    // What fails itself is not counted as affected, although it relies on the other one.
    let two = ask(ids(&["legacy-fraud-vm", "payment"])).await.ok();
    assert_eq!(names(&two["assets"], "/name"), ["legacy-fraud-vm", "payment"]);
    assert_eq!((&two["assetCount"], &two["groupCount"]), (&json!(534), &json!(12)));
    let payment = &two["districts"][0];
    assert_eq!((&payment["id"], &payment["distance"]), (&json!(server.team("Payment")), &json!(1)));
    assert_eq!((&payment["assets"], &payment["types"]), (&json!(4), &json!(["service"])));
    let sum: u64 = two["districts"].as_array().unwrap().iter().map(|one| one["assets"].as_u64().unwrap()).sum();
    assert_eq!(sum, 534);

    ask(String::new()).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_assets");
    ask("nonsense".to_owned()).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_assets");
    ask(vec![server.id("payment"); 51].join(",")).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_assets");
    let gone = "00000000-0000-0000-0000-000000000000".to_owned();
    ask(gone).await.fails(StatusCode::NOT_FOUND, "asset_not_found");
}

#[derive(clap::Parser)]
struct Line {
    #[command(flatten)]
    args: petak_api::ask::ImpactArgs,
}

#[tokio::test(flavor = "multi_thread")]
async fn the_command_line_says_whom_to_call() {
    let server = Server::demo().await;
    let editor = server.person(Role::Editor).await;
    let note = json!({ "text": "Restart it once.", "link": "https://wiki.example/fraud" });
    let path = format!("/api/assets/{}/note", server.id("legacy-fraud-vm"));
    server.send(&editor, Method::PUT, &path, Some(note)).await.ok();
    let ask = async |words: &[&str]| {
        let line = <Line as clap::Parser>::parse_from([&["petak"], words].concat());
        petak_api::ask::impact(&server.db.store, &line.args).await.map_err(|error| error.to_string())
    };
    let answer = ask(&["legacy-fraud-vm"]).await.unwrap();
    let start = "legacy-fraud-vm holds up 630 assets in 4 teams.\n\n\
        \x20 Call Payment (#team-payment)    payment, payment-api\n\
        \x20 Call Merchant (#team-merchant)  merchant, merchant-api, merchant-gw\n";
    assert!(answer.starts_with(start), "{answer}");
    assert!(
        answer
            .contains("What to do about legacy-fraud-vm:\n  Restart it once.\n  Runbook: https://wiki.example/fraud\n")
    );
    assert!(answer.ends_with("payment started calling legacy-fraud-vm"), "{answer}");

    let both: Value = serde_json::from_str(&ask(&["Legacy Fraud VM", "payment", "--json"]).await.unwrap()).unwrap();
    assert_eq!((&both["assets"], &both["failing"]), (&json!(534), &json!(["legacy-fraud-vm", "payment"])));
    assert_eq!(both["teams"][0]["channel"], "#team-payment");
    // It never takes something that is only similar.
    assert_eq!(
        ask(&["legacy-fraud"]).await.unwrap_err(),
        "there is no asset called legacy-fraud. Did you mean legacy-fraud-vm?"
    );
    assert_eq!(ask(&["nonsense"]).await.unwrap_err(), "there is no asset called nonsense");
    assert_eq!(
        ask(&["paymnet"]).await.unwrap_err(),
        "there is no asset called paymnet. Did you mean payment or payment-api?"
    );
    // An alert has the name of a pod, and that pod may be gone by now.
    let pod = ask(&["payment-prod/payment-7d9f8b6c5d-x2x9k"]).await.unwrap();
    assert!(pod.starts_with("payment holds up 534 assets in 4 teams."), "{pod}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_can_ask_and_do_nothing_else() {
    let server = Server::demo().await;
    let admin = server.person(Role::Admin).await;
    let made = server.post(&admin, "/api/bots", json!({ "name": "Chat" })).await.ok();
    server.post(&admin, "/api/bots", json!({ "name": "Chat" })).await.fails(StatusCode::CONFLICT, "bot_exists");
    let bot = As::collector(made["token"].as_str().unwrap());

    let said = server.get(&bot, "/api/ask?q=payment-prod/payment-7d9f8b6c5d-x2x9k").await;
    assert_eq!(said.headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
    let text = said.text();
    assert!(text.starts_with("payment holds up 534 assets in 4 teams.\n\n  Call Payment (#team-payment)"), "{text}");
    let place = format!("/teams/{}?asset={}", server.team("Payment"), server.id("payment"));
    assert!(text.ends_with(&format!("See it on the map: https://petak.example{place}\n")), "{text}");
    let json = server.get(&bot, "/api/ask?q=legacy-fraud-vm&form=json").await.ok();
    assert_eq!((&json["assets"], &json["teams"][0]["channel"]), (&json!(630), &json!("#team-payment")));
    assert!(json["map"].as_str().unwrap().starts_with("https://petak.example/teams/"));

    // Whatever comes back can be shown in a chat as it is.
    let unclear = server.get(&bot, "/api/ask?q=paymnet").await;
    assert_eq!(unclear.status, StatusCode::NOT_FOUND);
    assert_eq!(unclear.text(), "There is no asset called paymnet. Did you mean payment or payment-api?\n");
    let several = server.get(&bot, "/api/ask?q=checkout-api%20cannot%20reach%20ledger-api").await.text();
    assert_eq!(several, "This names several assets, such as checkout-api and ledger-api. Ask about one of them.\n");
    server.get(&bot, "/api/ask?q=ghost&form=json").await.fails(StatusCode::NOT_FOUND, "asset_not_found");
    server.get(&bot, "/api/ask?q=%20").await.fails(StatusCode::UNPROCESSABLE_ENTITY, "nothing_asked");

    // Its token opens this one door. The token of a source does not, and a person needs none.
    for path in ["/api/city", "/api/search?q=payment", "/api/bots", "/api/audit"] {
        server.get(&bot, path).await.fails(StatusCode::UNAUTHORIZED, "not_signed_in");
    }
    server.post(&bot, "/api/ingest/snapshot", json!({})).await.fails(StatusCode::FORBIDDEN, "not_allowed");
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Second" })).await.ok();
    let collector = As::collector(source["token"].as_str().unwrap());
    server.get(&collector, "/api/ask?q=payment").await.fails(StatusCode::FORBIDDEN, "not_allowed");
    let viewer = server.person(Role::Viewer).await;
    assert_eq!(server.get(&viewer, "/api/ask?q=payment").await.status, StatusCode::OK);

    let all = server.get(&admin, "/api/bots").await.ok();
    assert!(all["items"][0]["lastUsedAt"].is_string() && all["items"][0].get("token").is_none(), "{all}");
    let path = format!("/api/bots/{}", made["id"].as_str().unwrap());
    server.send(&admin, Method::DELETE, &path, None).await.ok();
    server.get(&bot, "/api/ask?q=payment").await.fails(StatusCode::FORBIDDEN, "not_allowed");
    let history = server.get(&admin, "/api/audit").await.ok().to_string();
    assert!(history.contains("Added the bot Chat") && history.contains("Removed the bot Chat"));
    assert!(!history.contains(made["token"].as_str().unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_application_in_a_cluster_is_found_as_one_thing() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let asset = |id: &str, kind: &str, parent: Option<&str>, name: &str| json!({ "externalId": id, "type": kind, "name": name, "namespace": "shop", "parent": parent });
    let calls = |from: &str, to: &str| json!({ "from": { "here": from }, "to": { "here": to }, "kind": "calls" });
    // The Service comes first by its ID, so nothing here works by chance.
    let snapshot = json!({
        "complete": true,
        "assets": [
            asset("a", "kubernetes-service", None, "payment"),
            asset("b", "ingress", None, "payment"),
            asset("c", "deployment", None, "payment"),
            asset("d", "pod", Some("c"), "payment-7d9f8b6c5d-x2x9k"),
        ],
        "edges": [calls("a", "c"), calls("b", "a")],
    });
    server.post(&As::collector(source["token"].as_str().unwrap()), "/api/ingest/snapshot", snapshot).await.ok();
    for text in
        ["payment", "shop/payment", "payment-7d9f8b6c5d-x2x9k", "shop/payment-6c5d7d9f8b-kq7zt", "pod/payment-0"]
    {
        let found = server.get(&admin, &format!("/api/search?q={text}")).await.ok();
        assert_eq!(found["items"][0]["group"]["type"], "deployment", "{text}");
        assert_eq!(found["items"][0]["group"]["id"], found["only"], "{text}");
        let said = server.get(&admin, &format!("/api/ask?q={text}")).await;
        assert!(said.text().starts_with("payment holds up 2 assets"), "{text}: {}", said.text());
    }
    // Whoever is called reads the name once, although the Service and the Ingress are both affected.
    let deployment = server.get(&admin, "/api/search?q=shop/payment").await.ok()["only"].clone();
    let path = format!("/api/assets/{}/impact", deployment.as_str().unwrap());
    let impact = server.get(&admin, &path).await.ok();
    assert_eq!((&impact["groupCount"], &impact["teams"][0]["groupCount"]), (&json!(2), &json!(1)));
    assert_eq!(names(&impact["teams"][0]["groups"], "/name"), ["payment"]);
    let service = server.get(&admin, "/api/search?q=svc/payment").await.ok();
    assert_eq!(service["items"][0]["group"]["type"], "kubernetes-service");
    // It also has one owner, or none.
    let unowned = server.get(&admin, "/api/unowned?q=ingress").await.ok();
    assert_eq!((&unowned["total"], &unowned["items"][0]["group"]["id"]), (&json!(1), &deployment));
    let mut with = names(&unowned["items"][0]["with"], "/type");
    with.sort_unstable();
    assert_eq!(with, ["ingress", "kubernetes-service"]);
    assert_eq!((&unowned["assets"], &unowned["items"][0]["holdsAssets"]), (&json!(3), &json!(2)));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_clusters_with_the_same_names_are_told_apart() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let asset = |id: &str, kind: &str, parent: Option<&str>, name: &str| json!({ "externalId": id, "type": kind, "name": name, "namespace": "shop", "parent": parent });
    let calls = |from: &str, to: &str| json!({ "from": { "here": from }, "to": { "here": to }, "kind": "calls" });
    let snapshot = json!({
        "complete": true,
        "assets": [
            asset("payment", "deployment", None, "payment"),
            asset("payment-0", "pod", Some("payment"), "payment-7d9f8b6c5d-x2x9k"),
            asset("svc", "kubernetes-service", None, "payment"),
            asset("cart", "deployment", None, "cart"),
            asset("cart-0", "pod", Some("cart"), "cart-7d9f8b6c5d-x2x9k"),
        ],
        "edges": [calls("svc", "payment"), calls("cart", "svc")],
    });
    for name in ["Production", "Staging"] {
        let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": name })).await.ok();
        let collector = As::collector(source["token"].as_str().unwrap());
        server.post(&collector, "/api/ingest/snapshot", snapshot.clone()).await.ok();
    }
    let search = async |text: &str| server.get(&admin, &format!("/api/search?q={text}")).await.ok();
    let found = search("payment").await;
    assert_eq!((names(&found["items"], "/group/within").len(), &found["only"]), (6, &Value::Null), "{found}");
    // The label in the alert decides.
    let alert = "cluster%3D%22staging%22%2C%20pod%3D%22payment-7d9f8b6c5d-kq7zt%22";
    let found = search(alert).await;
    assert_eq!((&found["items"][0]["group"]["within"], &found["total"]), (&json!("Staging"), &Value::Null));
    assert_eq!(found["items"][0]["group"]["id"], found["only"]);
    // Two letters or a whole word, the name of the cluster helps to find it.
    let found = search("cart%20staging").await;
    assert_eq!(names(&found["items"], "/group/within"), ["Staging"]);

    let ask = async |text: &str| server.get(&admin, &format!("/api/ask?q={text}")).await.text();
    assert!(ask(alert).await.starts_with("payment (Staging) holds up 2 assets.\n"));
    assert_eq!(
        ask("payment").await,
        "2 places have something called payment: Production and Staging. Write the place in front of it, as in \
         Production/payment.\n"
    );
    let staging = search(alert).await["only"].as_str().unwrap().to_owned();
    let view = server.get(&admin, &format!("/api/unowned/view?asset={staging}")).await.ok();
    let seen: Vec<(String, String)> = view["buildings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|one| one["state"] != "normal")
        .map(|one| (one["name"].as_str().unwrap().to_owned(), one["within"].as_str().unwrap().to_owned()))
        .collect();
    let there = |name: &str| (name.to_owned(), "Staging".to_owned());
    assert_eq!(seen, [there("cart"), there("payment"), there("payment")]);

    // Somebody looks at only one of them.
    let ids = names(&server.get(&admin, "/api/sources").await.ok()["items"], "/id");
    let only = |id: &str| admin.with_cookie(&format!("petak_only={id}"));
    let (whole, one) = (server.get(&admin, "/api/city").await.ok(), server.get(&only(&ids[1]), "/api/city").await.ok());
    assert_eq!((&whole["assets"], &one["assets"]), (&json!(6), &json!(3)));
    let found = server.get(&only(&ids[1]), "/api/search?q=payment").await.ok();
    assert_eq!((&found["items"][0]["group"]["within"], found["only"] == json!(staging)), (&Value::Null, true));
    assert_eq!(server.get(&only(&ids[1]), "/api/unowned").await.ok()["total"], 2);
    // A link that leads to the other one says so, and so does the page of one of its pods.
    let elsewhere = only(&ids[0]);
    let path = format!("/api/unowned/view?asset={staging}");
    server.get(&elsewhere, &path).await.fails(StatusCode::CONFLICT, "other_cluster");
    server.get(&elsewhere, &format!("/api/assets/{staging}")).await.fails(StatusCode::CONFLICT, "other_cluster");
    server.get(&elsewhere, &format!("/api/impact?assets={staging}")).await.fails(StatusCode::CONFLICT, "other_cluster");
    let pods = server.get(&admin, &format!("/api/assets/{staging}/members")).await.ok();
    let pod = format!("/api/assets/{}", pods["items"][0]["id"].as_str().unwrap());
    server.get(&elsewhere, &pod).await.fails(StatusCode::CONFLICT, "other_cluster");
    assert_eq!(server.get(&only(&ids[1]), &pod).await.ok()["group"]["id"], json!(staging));
    // An alert about another cluster still leads there.
    let found = server.get(&elsewhere, &format!("/api/search?q={alert}")).await.ok();
    assert_eq!(found["only"], json!(staging));
    // A cluster that is gone, or nonsense, hides nothing.
    for wrong in ["", "x", "00000000-0000-0000-0000-000000000000"] {
        assert_eq!(server.get(&only(wrong), "/api/city").await.ok()["assets"], 6);
    }

    // Another name is known everywhere at once, and what a rule says about the source goes on.
    let team = server.post(&admin, "/api/teams", json!({ "name": "Tests" })).await.ok()["id"].clone();
    let rule =
        json!({ "enabled": true, "field": "source", "patterns": ["staging"], "teamId": team, "teamName": "Tests" });
    server.send(&admin, Method::PUT, "/api/team-rules", Some(json!({ "items": [rule] }))).await.ok();
    let sources = server.get(&admin, "/api/sources").await.ok();
    let place = names(&sources["items"], "/name").iter().position(|name| name == "Staging").unwrap();
    let path = format!("/api/sources/{}", sources["items"][place]["id"].as_str().unwrap());
    let rename = async |name: &str| server.send(&admin, Method::PATCH, &path, Some(json!({ "name": name }))).await;
    rename("Production").await.fails(StatusCode::CONFLICT, "source_exists");
    rename(" ").await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_name");
    rename("Tests EU").await.ok();
    let found = search("tests-eu/payment").await;
    assert_eq!(found["items"][0]["group"]["within"], "Tests EU");
    assert_eq!(found["items"][0]["group"]["team"]["name"], "Tests");
    assert_eq!(server.get(&admin, "/api/team-rules").await.ok()["items"][0]["patterns"], json!(["Tests EU"]));
    let history = server.get(&admin, "/api/audit").await.ok();
    assert_eq!(history["items"][0]["text"], "Renamed the source Staging to Tests EU");
    rename("Staging").await.ok();

    // A file names what runs in a cluster the way people write it.
    let file = server.post(&admin, "/api/sources", json!({ "kind": "csv", "name": "Servers" })).await.ok();
    let path = format!("/api/sources/{}/csv", file["id"].as_str().unwrap());
    let rows = "name,type,called_by\nvm-1,server,staging/payment\nvm-2,server,payment\n";
    let check = server.file(&admin, &format!("{path}/check"), rows).await.ok();
    assert_eq!(check["good"], 1, "{check}");
    assert!(check["problems"][0]["message"].as_str().unwrap().contains("as in Production/payment"), "{check}");
    server.file(&admin, &format!("{path}/import"), rows).await.ok();
    let vm = server.get(&admin, &format!("/api/assets/{}", server.id("vm-1"))).await.ok();
    assert_eq!((&vm["neededBy"][0]["asset"]["id"], &vm["neededByTotal"]), (&json!(staging), &json!(1)));
}

/// New versions replace every pod, and autoscalers remove them when there is less to do. Neither is a loss.
#[tokio::test(flavor = "multi_thread")]
async fn pods_that_nobody_needs_are_not_missed() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let collector = As::collector(source["token"].as_str().unwrap());
    let sync = async |wanted: &str, pods: std::ops::Range<usize>| {
        let mut assets = vec![json!({
            "externalId": "payment", "type": "deployment", "name": "payment", "details": { "wanted": wanted }
        })];
        assets.extend(pods.map(|number| {
            json!({ "externalId": format!("pod-{number}"), "parent": "payment", "type": "pod", "name": format!("pod-{number}") })
        }));
        let snapshot = json!({ "complete": true, "assets": assets, "edges": [] });
        server.post(&collector, "/api/ingest/snapshot", snapshot).await.ok();
        let id = server.get(&admin, "/api/search?q=payment").await.ok()["only"].as_str().unwrap().to_owned();
        let asset = server.get(&admin, &format!("/api/assets/{id}")).await.ok();
        let members = server.get(&admin, &format!("/api/assets/{id}/members")).await.ok();
        let home = server.get(&admin, "/api/home").await.ok();
        let said = server.get(&admin, "/api/ask?q=payment").await.text();
        let worries = home["attention"].as_array().unwrap().iter().any(|one| one["concern"] == "membersMissing");
        (
            asset["lost"].clone(),
            members["total"].clone(),
            members["replaced"].clone(),
            worries,
            said.contains("missing"),
        )
    };
    let whole = |there: u32, replaced: u32| (json!(0), json!(there), json!(replaced), false, false);
    assert_eq!(sync("4", 0..4).await, whole(4, 0));
    assert_eq!(sync("4", 4..8).await, whole(4, 4), "a new version");
    assert_eq!(sync("2", 4..6).await, whole(2, 6), "less to do");
    assert_eq!(sync("0", 0..0).await, whole(0, 8), "switched off");
    assert_eq!(sync("4", 0..4).await, whole(4, 4), "and on again");
    // Now one is really missing. Whoever is gone is shown among the others.
    assert_eq!(sync("4", 0..3).await, (json!(1), json!(8), json!(0), true, true));
    let said = server.get(&admin, "/api/ask?q=payment").await.text();
    assert!(said.contains("\n1 of 4 pods of payment is missing.\n"), "{said}");
    let changes = server.get(&admin, "/api/changes").await.ok();
    assert_eq!(names(&changes["items"], "/text"), ["payment lost 1 of 4 pods"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_clears_away_what_is_gone_for_good() {
    let server = Server::new().await;
    let (viewer, admin) = (server.person(Role::Viewer).await, server.person(Role::Admin).await);
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let id: petak_core::ids::SourceId = source["id"].as_str().unwrap().parse().unwrap();
    // One day after the other, one more of them is gone.
    let sync = async |names: &[&str], days: i64| {
        let assets = names.iter().map(|name| SnapshotAsset {
            external_id: (*name).to_owned(),
            asset_type: "deployment".to_owned(),
            name: (*name).to_owned(),
            ..SnapshotAsset::default()
        });
        let snapshot = Snapshot { complete: true, assets: assets.collect(), ..Snapshot::default() };
        server.db.store.sync(id, snapshot, now() - Duration::days(days)).await.unwrap();
    };
    sync(&["cart", "old", "older", "web"], 12).await;
    sync(&["cart", "old", "web"], 10).await;
    sync(&["cart", "web"], 8).await;
    sync(&["web"], 2).await;
    server.app.refresh().await.unwrap();
    let list = server.get(&viewer, "/api/missing").await.ok();
    assert_eq!(names(&list["items"], "/group/name"), ["cart", "old", "older"], "what vanished last comes first");
    assert_eq!((&list["total"], &list["long"]), (&json!(3), &json!(2)));
    assert_eq!(list["items"][0]["source"], "Production");
    assert_eq!(server.get(&viewer, "/api/missing?q=old&limit=1").await.ok()["total"], 2);

    let clear = async || server.send(&admin, Method::DELETE, "/api/missing", None).await.ok();
    assert_eq!((clear().await["groups"].clone(), clear().await["groups"].clone()), (json!(2), json!(0)));
    let left = server.get(&viewer, "/api/missing").await.ok();
    assert_eq!((names(&left["items"], "/group/name"), &left["long"]), (vec!["cart".to_owned()], &json!(0)));
    let history = server.get(&admin, "/api/audit").await.ok();
    assert_eq!(history["items"][0]["text"], "Removed 2 groups that had been missing for more than 7 days");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_leads_to_the_team() {
    let server = Server::demo().await;
    let (viewer, admin) = (server.person(Role::Viewer).await, server.person(Role::Admin).await);
    let path = format!("/api/teams/{}", server.team("Payment"));
    let save = async |link: &str| {
        let body = json!({ "name": "Payment", "channel": "#team-payment", "link": link });
        server.send(&admin, Method::PATCH, &path, Some(body)).await
    };
    for bad in ["javascript:alert(1)", "chat.example", "https://ana:secret@chat.example", "ftp://chat.example"] {
        save(bad).await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_link");
    }
    save(" https://chat.example/room?id=7 ").await.ok();
    let impact = server.get(&viewer, &format!("/api/assets/{}/impact", server.id("legacy-fraud-vm"))).await.ok();
    let first = &impact["teams"][0]["team"];
    assert_eq!(
        (&first["channel"], &first["link"]),
        (&json!("#team-payment"), &json!("https://chat.example/room?id=7"))
    );
    save("").await.ok();
    let teams = server.get(&viewer, "/api/teams").await.ok();
    let payment = teams["items"].as_array().unwrap().iter().find(|one| one["name"] == "Payment").unwrap().clone();
    assert_eq!((&payment["channel"], &payment["link"]), (&json!("#team-payment"), &Value::Null));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_says_what_software_calls() {
    let server = Server::demo().await;
    let (viewer, editor) = (server.person(Role::Viewer).await, server.person(Role::Editor).await);
    let list = async || server.get(&viewer, "/api/unknown-calls").await.ok();
    let push = server.id("push");
    let is_unknown = async || server.get(&viewer, &format!("/api/assets/{push}")).await.ok()["callsUnknown"].clone();
    let settle = async |known: bool| {
        let body = Some(json!({ "known": known }));
        server.send(&editor, Method::PUT, &format!("/api/assets/{push}/calls"), body).await.ok();
    };
    let all = list().await;
    assert_eq!((names(&all["items"], "/group/name"), &all["software"]), (vec!["push".to_owned()], &json!(15)));
    assert_eq!(is_unknown().await, json!(true));

    settle(true).await;
    assert_eq!((&list().await["total"], is_unknown().await), (&json!(0), json!(false)));
    // It is about what the asset calls, so the next sync has nothing to say about it.
    server.app.refresh().await.unwrap();
    assert!(server.app.copy().graph.groups().any(|(_, group)| &*group.name == "push" && group.calls_known));
    settle(false).await;
    assert_eq!(list().await["total"], 1);

    let connection = |to: &str| json!({ "from": push, "to": server.id(to), "kind": "calls", "over": "TCP 9092" });
    let all = json!({ "items": [connection("kafka-events"), connection("redis-session")] });
    let ids = server.post(&editor, "/api/edges/batch", all.clone()).await.ok()["ids"].clone();
    assert_eq!((ids.as_array().unwrap().len(), &list().await["total"]), (2, &json!(0)));
    server.post(&editor, "/api/edges/batch", all).await.fails(StatusCode::CONFLICT, "connection_exists");
    server
        .post(&editor, "/api/edges/batch", json!({ "items": [] }))
        .await
        .fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_batch");
    let admin = server.person(Role::Admin).await;
    let history = server.get(&admin, "/api/audit").await.ok().to_string();
    assert!(history.contains("Said that petak knows everything push calls"), "{history}");
    server
        .send(
            &editor,
            Method::PUT,
            &format!("/api/assets/{}/calls", server.team("Payment")),
            Some(json!({ "known": true })),
        )
        .await
        .fails(StatusCode::NOT_FOUND, "asset_not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_can_have_clues_about_calls() {
    let server = Server::new().await;
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "kubernetes", "name": "Production" })).await.ok();
    let collector = As::collector(source["token"].as_str().unwrap());
    let asset =
        |id: &str, kind: &str, name: &str| json!({ "externalId": id, "type": kind, "name": name, "namespace": "shop" });
    let database = json!({ "externalId": "pg", "type": "statefulset", "name": "pg-data", "namespace": "shop", "technology": "postgresql" });
    let mut snapshot = json!({
        "complete": true,
        "assets": [asset("web", "deployment", "web"), asset("ledger", "deployment", "ledger"), asset("door", "kubernetes-service", "pg"), database],
        "edges": [{ "from": { "here": "door" }, "to": { "here": "pg" }, "kind": "calls" }],
        "clues": [
            { "from": { "here": "web" }, "to": { "here": "pg" }, "kind": "calls",
              "evidence": { "over": "TCP 5432", "found_in": "Network policy", "object": "shop/allow-web" } },
            { "from": { "here": "web" }, "to": { "here": "not-there" }, "kind": "calls" },
        ],
    });
    let clues = async || {
        let all = server.get(&admin, "/api/unknown-calls").await.ok();
        let web = all["items"].as_array().unwrap().iter().find(|one| one["group"]["name"] == "web").unwrap().clone();
        web["clues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|clue| {
                let text = |key: &str| clue[key].as_str().unwrap_or("-").to_owned();
                format!(
                    "{} {} {} {}",
                    clue["asset"]["type"].as_str().unwrap(),
                    clue["asset"]["name"].as_str().unwrap(),
                    text("reason"),
                    text("over")
                )
            })
            .collect::<Vec<_>>()
    };
    let done = server.post(&collector, "/api/ingest/snapshot", snapshot.clone()).await.ok();
    assert_eq!(
        (&done["complete"], &done["problems"]),
        (&json!(true), &json!([])),
        "a clue that leads nowhere is no problem"
    );
    // The Service is what others talk to. The same database is not named twice, although it is also the only one here.
    assert_eq!(clues().await, ["kubernetes-service pg Network policy allow-web allows it TCP 5432"]);
    // It is no connection, so nothing is affected by it.
    let database = server.get(&admin, &format!("/api/assets/{}/impact", server.id("pg-data"))).await.ok();
    assert_eq!(database["assetCount"], 1);

    // A sync that did not see everything does not take the rule away. One that did does.
    snapshot["clues"] = json!([]);
    snapshot["complete"] = json!(false);
    server.post(&collector, "/api/ingest/snapshot", snapshot.clone()).await.ok();
    assert_eq!(clues().await.len(), 1);
    snapshot["complete"] = json!(true);
    server.post(&collector, "/api/ingest/snapshot", snapshot).await.ok();
    assert_eq!(clues().await, ["kubernetes-service pg The only PostgreSQL in shop -"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_understands_what_an_alert_says() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let search = async |text: &str| {
        let text: String = text.bytes().map(|byte| format!("%{byte:02X}")).collect();
        server.get(&viewer, &format!("/api/search?q={text}")).await.ok()
    };
    let payment = json!(server.id("payment"));
    for alert in [
        "payment-7d9f8b6c5d-x2x9k",
        "payment-prod/payment-7d9f8b6c5d-x2x9k",
        "[FIRING:1] KubePodCrashLooping namespace=\"payment-prod\" pod=\"payment-7d9f8b6c5d-x2x9k\"",
        "deployment.apps/payment",
    ] {
        let found = search(alert).await;
        assert_eq!((&found["fit"], &found["only"]), (&json!("named"), &payment), "{alert}");
        assert_eq!(names(&found["items"], "/group/name"), ["payment"], "{alert}");
        assert_eq!(found["items"][0]["group"]["namespace"], "payment-prod");
    }
    // Whoever types a name gets what they always got, and a link can tell when it is the whole name.
    let typed = search("payment").await;
    assert_eq!((&typed["fit"], &typed["only"]), (&json!("words"), &payment));
    let part = search("paym").await;
    assert_eq!((&part["fit"], &part["only"]), (&json!("words"), &Value::Null));
    // The same name in another place is shown, but a link does not open it.
    let elsewhere = search("staging/payment-7d9f8b6c5d-x2x9k").await;
    assert_eq!((names(&elsewhere["items"], "/group/name"), &elsewhere["only"]), (vec!["payment".into()], &Value::Null));
    let mistake = search("legacy-frud").await;
    assert_eq!((&mistake["fit"], &mistake["only"]), (&json!("similar"), &Value::Null));
    assert_eq!(names(&mistake["items"], "/group/name"), ["legacy-fraud-vm"]);
    assert!(search("zebra").await["items"].as_array().unwrap().is_empty());
    // Whoever chooses the end of a route, or what will be away, can paste the same things.
    let ends = server.get(&viewer, "/api/routes/targets?q=pod%2Fpayment-7d9f8b6c5d-x2x9k").await.ok();
    assert_eq!((&ends["fit"], &ends["total"]), (&json!("named"), &json!(1)));
    assert_eq!(names(&ends["items"], "/asset/name"), ["payment"]);
    // Some alerts name nothing at all, only where it is.
    let fraud = server.get(&viewer, &format!("/api/assets/{}", server.id("legacy-fraud-vm"))).await.ok();
    let address = fraud["addresses"][0].as_str().unwrap().to_owned();
    for (text, name) in [
        (format!("{address}:9100"), "legacy-fraud-vm"),
        (format!("probe failed: https://checkout.example/cart?ip={address}1"), "ing-checkout"),
    ] {
        let found = search(&text).await;
        assert_eq!((names(&found["items"], "/group/name"), &found["fit"]), (vec![name.to_owned()], &json!("named")));
        assert_eq!(found["only"], json!(server.id(name)));
        let text: String = text.bytes().map(|byte| format!("%{byte:02X}")).collect();
        let ends = server.get(&viewer, &format!("/api/routes/targets?q={text}")).await.ok();
        assert_eq!(names(&ends["items"], "/asset/name"), [name]);
    }
    assert!(search(&format!("{address}1")).await["items"].as_array().unwrap().is_empty());
    // The namespace alone lists what is in it.
    assert!(names(&search("payment-prod checkout").await["items"], "/group/name").contains(&"checkout-api".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_leave_as_csv_files() {
    let server = Server::demo().await;
    let (viewer, admin) = (server.person(Role::Viewer).await, server.person(Role::Admin).await);
    let file = async |path: String| {
        let reply = server.get(&viewer, &format!("/api/export/{path}")).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.text());
        assert_eq!(reply.headers[header::CONTENT_TYPE], "text/csv; charset=utf-8");
        assert!(
            reply.headers[header::CONTENT_DISPOSITION].to_str().unwrap().starts_with("attachment; filename=\"petak-")
        );
        reply.text().trim_start_matches('\u{feff}').lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let fraud = server.id("legacy-fraud-vm");
    let impact = file(format!("impact?assets={fraud}")).await;
    assert_eq!(impact.len(), 14);
    assert_eq!(
        impact[..2],
        [
            "name,type,namespace,source,team,reach them at,assets,steps away",
            "payment,Workload,payment-prod,Demo company,Payment,#team-payment,96,1"
        ]
    );
    let unowned = file("unowned".to_owned()).await;
    assert_eq!(unowned[1], "legacy-report-vm,Server,,Demo company,1,661,Data,Only ledger calls it");
    assert_eq!(file("unowned?q=fraud".to_owned()).await.len(), 2);
    let weak = file("weak-spots".to_owned()).await;
    assert_eq!(weak[2], "legacy-fraud-vm,Server,,Demo company,No owner,There is only one,630");
    assert_eq!(file(format!("groups?team={}", server.team("Payment"))).await.len(), 9);
    assert_eq!(file(format!("members?assets={}", server.id("payment"))).await.len(), 97);
    assert_eq!(file("changes".to_owned()).await.len(), 5);
    server.get(&viewer, "/api/export/users").await.fails(StatusCode::NOT_FOUND, "not_found");
    server.get(&viewer, "/api/export/groups").await.fails(StatusCode::UNPROCESSABLE_ENTITY, "no_team");
    server.get(&viewer, "/api/export/impact").await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_assets");
    // Whoever takes the map out of petak leaves a trace.
    let log = server.get(&admin, "/api/audit").await.ok();
    assert_eq!(
        (&log["items"][0]["who"], &log["items"][0]["text"]),
        (&json!("viewer"), &json!("Downloaded the list changes with 4 rows"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_that_changed_has_a_list() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let all = server.get(&viewer, "/api/changes").await.ok();
    assert_eq!(names(&all["items"], "/kind"), ["members_missing", "edge_added", "asset_added", "owner_changed"]);
    assert_eq!((&all["total"], &all["next"]), (&json!(4), &Value::Null));
    assert_eq!(all["items"][3]["team"]["name"], "Data");

    let first = server.get(&viewer, "/api/changes?limit=3").await.ok();
    let next = first["next"].as_i64().unwrap();
    let second = server.get(&viewer, &format!("/api/changes?limit=3&cursor={next}")).await.ok();
    assert_eq!(names(&second["items"], "/text"), ["redis-session moved to the Data team"]);
    assert_eq!((&second["total"], &second["next"]), (&json!(4), &Value::Null));

    let team = server.team("Payment");
    let payment = server.get(&viewer, &format!("/api/changes?team={team}")).await.ok();
    assert_eq!(names(&payment["items"], "/kind"), ["edge_added", "asset_added"]);
    // It is found by either end of a connection.
    let found = server.get(&viewer, "/api/changes?q=legacy%20fraud").await.ok();
    assert_eq!(names(&found["items"], "/text"), ["payment started calling legacy-fraud-vm"]);
    assert_eq!(server.get(&viewer, "/api/changes?team=nobody").await.ok()["total"], 0);

    // One day of them. A day starts when the clock of the reader says so.
    let times = names(&all["items"], "/at");
    let from = &times[2];
    let some = server.get(&viewer, &format!("/api/changes?from={from}&to={}", times[0])).await.ok();
    assert_eq!((names(&some["items"], "/at"), &some["total"]), (times[1..3].to_vec(), &json!(2)));
    let days = async |query: &str| -> Vec<(String, u64)> {
        let days = server.get(&viewer, &format!("/api/changes/days?{query}")).await.ok();
        let items = days["items"].as_array().unwrap().clone();
        items.iter().map(|one| (one["day"].as_str().unwrap().to_owned(), one["changes"].as_u64().unwrap())).collect()
    };
    for ahead in [0, 420, -660] {
        let mut expected: BTreeMap<String, u64> = BTreeMap::new();
        for time in &times {
            let there = OffsetDateTime::parse(time, &Rfc3339).unwrap() + Duration::minutes(ahead);
            *expected.entry(there.date().to_string()).or_default() += 1;
        }
        assert_eq!(days(&format!("ahead={ahead}")).await, expected.into_iter().collect::<Vec<_>>(), "{ahead}");
    }
    assert_eq!(days(&format!("team={team}")).await.iter().map(|(_, changes)| changes).sum::<u64>(), 2);
    assert_eq!(days("q=nothing").await, []);
    server.get(&viewer, "/api/changes/days?ahead=9000").await.fails(StatusCode::UNPROCESSABLE_ENTITY, "bad_clock");
    server.get(&viewer, "/api/changes?team=nonsense").await.fails(StatusCode::NOT_FOUND, "team_not_found");
}

/// Impact follows the calls backwards, to who is affected. The reason is found the other way.
#[tokio::test(flavor = "multi_thread")]
async fn what_changed_in_the_things_that_an_asset_needs() {
    let server = Server::demo().await;
    let viewer = server.person(Role::Viewer).await;
    let suspects = async |name: &str| {
        let found = server.get(&viewer, &format!("/api/assets/{}/changes", server.id(name))).await.ok();
        let items = found["items"].as_array().unwrap().clone();
        items.iter().map(|one| format!("{} {}", one["distance"], one["text"].as_str().unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(suspects("payment").await, ["0 payment started calling legacy-fraud-vm"]);
    assert_eq!(suspects("payment-api").await, ["1 payment started calling legacy-fraud-vm"]);
    // A new caller is more load, so the server that is called wants to know it too.
    assert_eq!(suspects("legacy-fraud-vm").await, ["0 payment started calling legacy-fraud-vm"]);
    assert_eq!(suspects("legacy-batch-vm").await, Vec::<String>::new());

    // Something that is gone took its connections with it. Whoever needed it still wants to know.
    let admin = server.person(Role::Admin).await;
    let source = server.post(&admin, "/api/sources", json!({ "kind": "csv", "name": "Servers" })).await.ok();
    let path = format!("/api/sources/{}/csv/import", source["id"].as_str().unwrap());
    server.file(&admin, &path, "name,type,called_by\nold-db,database,payment\nx,server,\n").await.ok();
    server.file(&admin, &path, "name,type,called_by\nx,server,\n").await.ok();
    let texts = suspects("payment").await;
    assert_eq!(texts[0], "1 old-db was not seen any more");
    assert_eq!(suspects("payment-api").await[0], "2 old-db was not seen any more");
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
    // What a page says about a pod is when it was last seen, not that it runs.
    let seen = |item: &Value| time::OffsetDateTime::parse(item["lastSeenAt"].as_str().unwrap(), &Rfc3339).unwrap();
    assert!(seen(&missing["items"][0]) < seen(&first["items"][0]));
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
