//! The speed targets, with a company of 200,000 assets. Slow, so it only runs with `just speed`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::{
    cmp::Reverse,
    time::{Duration, Instant},
};

use petak_api::{app::App, auth::Role, seed};
use support::{As, Server};

const ASSETS: u32 = 200_000;
const WORDS: [&str; 10] = [
    "order",
    "legacy report",
    "payments",
    "worker 0",
    "deployment data",
    "ledger price export api",
    "zz",
    "a",
    "queue",
    "session status",
];

/// Everything that took too long.
#[derive(Default)]
struct Report {
    late: Vec<String>,
}

impl Report {
    fn note(&mut self, what: &str, took: Duration, target: Duration) {
        println!("{what:<34} {took:>10.1?}   target {target:?}");
        if took > target {
            self.late.push(format!("{what} took {took:.1?}, but the target is {target:?}"));
        }
    }

    /// The time that 95 of 100 answers stay under.
    async fn requests(&mut self, server: &Server, who: &As, what: &str, target: u64, paths: &[String]) {
        let mut times = Vec::new();
        for path in paths {
            let start = Instant::now();
            let reply = server.get(who, path).await;
            times.push(start.elapsed());
            assert!(reply.status.is_success(), "{path}: {}", reply.text());
        }
        times.sort_unstable();
        let place = (times.len() * 95).div_ceil(100) - 1;
        self.note(what, times[place], Duration::from_millis(target));
    }
}

/// Every so many of them, so that all parts of the company take part.
fn spread(all: &[String], many: usize) -> impl Iterator<Item = &String> {
    all.iter().step_by((all.len() / many).max(1)).take(many)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "takes minutes, and only means something in a release build"]
async fn the_speed_targets_hold_with_200000_assets() {
    let mut report = Report::default();
    let server = Server::new().await;
    let store = &server.db.store;
    let took = seed::big(store, ASSETS).await.expect("the large company");
    report.note("Save 200,000 new assets", took, Duration::from_secs(60));

    let start = Instant::now();
    let fresh = App::start(store.clone(), server.app.settings().clone()).await.expect("the app");
    report.note("Load the graph", start.elapsed(), Duration::from_secs(3));
    let start = Instant::now();
    assert!(fresh.copy().holds().len() > 1000);
    report.note("What everything holds up", start.elapsed(), Duration::from_secs(1));
    let start = Instant::now();
    assert!(!fresh.copy().fits(fresh.copy().graph.groups().next().unwrap().0, &["zzz".to_owned()]));
    report.note("Search texts", start.elapsed(), Duration::from_secs(1));
    server.app.refresh().await.expect("the graph");

    let viewer = server.person(Role::Viewer).await;
    let copy = server.app.copy();
    let mut groups: Vec<_> = copy.graph.groups().map(|(ix, group)| (Reverse(copy.holds_of(ix)), group)).collect();
    groups.sort_by_key(|(holds, _)| *holds);
    // Those that hold up the most are the hardest, and the ones that people ask for.
    let (top, rest) = groups.split_at(40);
    let of = |some: &[(Reverse<_>, &petak_core::graph::Group)]| -> Vec<String> {
        some.iter().map(|(_, group)| group.id.to_string()).collect()
    };
    let assets: Vec<String> = of(top).iter().chain(spread(&of(rest), 60)).cloned().collect();
    let views: Vec<String> = groups[..40]
        .iter()
        .map(|(_, group)| {
            let team = group.team.and_then(|team| copy.graph.team(team));
            let view = team.map_or("/api/unowned/view".to_owned(), |team| format!("/api/teams/{}/view", team.id));
            format!("{view}?asset={}", group.id)
        })
        .collect();
    let teams: Vec<String> = copy.graph.teams().map(|(_, team)| format!("/api/teams/{}/view", team.id)).collect();
    let each = |path: &dyn Fn(&String) -> String| assets.iter().map(path).collect::<Vec<_>>();
    let words = |times: usize| WORDS.iter().cycle().take(times).map(|word| word.replace(' ', "%20"));

    let search: Vec<String> = words(60).map(|word| format!("/api/search?q={word}")).collect();
    report.requests(&server, &viewer, "Search", 100, &search).await;
    // Nothing has these words, so the search goes on to what the text could mean.
    let pasted: Vec<String> = groups
        .iter()
        .step_by(groups.len() / 30)
        .map(|(_, group)| match group.name.len() % 3 {
            0 => format!("/api/search?q=shop/{}-7d9f8b6c5d-x2x9k", group.name),
            1 => format!("/api/search?q=10.{}.3.17:9100", group.name.len()),
            _ => format!("/api/search?q={}", group.name.replace('e', "ee")),
        })
        .collect();
    report.requests(&server, &viewer, "Search for what an alert says", 200, &pasted).await;
    report.requests(&server, &viewer, "City", 150, &vec!["/api/city".to_owned(); 20]).await;
    report.requests(&server, &viewer, "Team views", 150, &teams).await;
    report.requests(&server, &viewer, "Team views with a selected asset", 150, &views).await;
    report.requests(&server, &viewer, "Impact", 150, &each(&|id| format!("/api/assets/{id}/impact"))).await;
    report.requests(&server, &viewer, "One asset", 150, &each(&|id| format!("/api/assets/{id}"))).await;
    let ends: Vec<String> =
        assets.iter().zip(assets.iter().rev()).map(|(from, to)| format!("/api/routes?from={from}&to={to}")).collect();
    report.requests(&server, &viewer, "Routes", 300, &ends).await;
    report.requests(&server, &viewer, "Without an owner", 150, &vec!["/api/unowned".to_owned(); 20]).await;
    report.requests(&server, &viewer, "Home", 150, &vec!["/api/home".to_owned(); 20]).await;
    report.requests(&server, &viewer, "Changes", 150, &vec!["/api/changes".to_owned(); 20]).await;
    report
        .requests(
            &server,
            &viewer,
            "What changed in what it needs",
            150,
            &each(&|id| format!("/api/assets/{id}/changes")),
        )
        .await;
    report.requests(&server, &viewer, "Weak spots", 150, &vec!["/api/weak-spots".to_owned(); 20]).await;
    report
        .requests(&server, &viewer, "What nobody has described", 150, &vec!["/api/unknown-calls".to_owned(); 20])
        .await;
    let together = format!("/api/impact?assets={}", assets[..50].join(","));
    report.requests(&server, &viewer, "50 failures at once", 150, &vec![together; 20]).await;

    // Someone who clears a long list of assets without an owner waits for this again and again.
    let editor = server.person(Role::Editor).await;
    let team = copy.graph.teams().next().unwrap().1.id;
    let mut times = Vec::new();
    for asset in &assets[..20] {
        let start = Instant::now();
        let path = format!("/api/assets/{asset}/owner");
        let body = serde_json::json!({ "teamId": team });
        server.send(&editor, axum::http::Method::PUT, &path, Some(body)).await.ok();
        times.push(start.elapsed());
    }
    times.sort_unstable();
    report.note("Choose an owner", times[18], Duration::from_millis(300));

    // And someone who describes what everything calls.
    let mut times = Vec::new();
    for (from, to) in assets.iter().zip(assets.iter().rev()).take(20) {
        let start = Instant::now();
        let connection = serde_json::json!({ "from": from, "to": to, "kind": "calls" });
        let reply = server.post(&editor, "/api/edges", connection).await;
        let list = server.get(&editor, "/api/unknown-calls").await;
        times.push(start.elapsed());
        assert!(reply.status.is_success() && list.status.is_success(), "{}", reply.text());
    }
    times.sort_unstable();
    report.note("Add a connection, and see the list", times[18], Duration::from_millis(600));

    assert!(report.late.is_empty(), "{}", report.late.join("\n"));
}
