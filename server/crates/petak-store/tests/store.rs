//! What must never break, against a real PostgreSQL.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

use std::collections::BTreeSet;

use petak_core::{
    graph::Graph,
    ids::{AssetId, SourceId, TeamId},
    impact::Start,
    owners::Field,
    snapshot::{End, Evidence, Snapshot, SnapshotAsset},
    types::EdgeKind,
};
use petak_store::{
    Actor, Assignment, ChangeFilter, MemberFilter, MemberPage, NewEdge, NewFlow, NewRule, Reach, SourceKind, Store,
    StoreError, SyncStatus,
};
use support::{Database, edge, group, member, snapshot};
use time::{Duration, OffsetDateTime, macros::datetime};

const NOW: OffsetDateTime = datetime!(2026-12-24 12:00 UTC);
const CLI: Actor = Actor(None);

async fn source(store: &Store, name: &str) -> SourceId {
    store.create_source(SourceKind::Kubernetes, name, None, CLI, NOW).await.unwrap()
}

async fn find(store: &Store, name: &str) -> AssetId {
    let found =
        store.search(&petak_core::text::search_words(name), &petak_core::text::search_form(name), 20).await.unwrap();
    found.iter().find(|one| one.name == name).unwrap_or_else(|| panic!("no {name}")).id
}

async fn owner(store: &Store, id: AssetId) -> (Option<TeamId>, Option<String>) {
    let row = store.asset(id).await.unwrap();
    (row.team, row.team_reason)
}

fn rule(patterns: &[&str], team: TeamId) -> NewRule {
    NewRule {
        id: None,
        enabled: true,
        field: Field::Namespace,
        patterns: patterns.iter().map(|text| (*text).to_owned()).collect(),
        team,
    }
}

async fn save_rules(store: &Store, rules: Vec<NewRule>) {
    store.save_rules(&[], move |_| Ok(rules), CLI, NOW).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_choice_by_a_person_survives_everything() {
    let db = Database::new().await;
    let store = &db.store;
    let (red, blue) = (
        store.create_team("Red", Reach::default(), CLI, NOW).await.unwrap(),
        store.create_team("Blue", Reach::default(), CLI, NOW).await.unwrap(),
    );
    let cluster = source(store, "cluster").await;
    let all = || snapshot(vec![group("app", "apps"), member("pod", "app"), group("other", "apps")], Vec::new());
    store.sync(cluster, all(), NOW).await.unwrap();
    save_rules(store, vec![rule(&["apps"], red)]).await;
    let app = find(store, "app").await;
    assert_eq!(owner(store, app).await, (Some(red), Some("rule".to_owned())));
    // Members have the team of their group.
    let pod = find(store, "pod").await;
    assert_eq!(owner(store, pod).await, (Some(red), Some("parent".to_owned())));

    store.assign(&[Assignment { asset: app, team: Some(blue) }], CLI, NOW).await.unwrap();
    let chosen = (Some(blue), Some("manual".to_owned()));
    assert_eq!(owner(store, app).await, chosen);
    assert_eq!(owner(store, pod).await.0, Some(blue));

    // A sync does not change it.
    store.sync(cluster, all(), NOW).await.unwrap();
    assert_eq!(owner(store, app).await, chosen);
    // A rule does not change it.
    save_rules(store, vec![rule(&["*"], red)]).await;
    assert_eq!(owner(store, app).await, chosen);
    // Deleting the workload and creating it again does not change it.
    store.sync(cluster, snapshot(vec![group("other", "apps")], Vec::new()), NOW).await.unwrap();
    assert!(store.asset(app).await.unwrap().missing_since.is_some());
    store.sync(cluster, all(), NOW).await.unwrap();
    assert!(store.asset(app).await.unwrap().missing_since.is_none());
    assert_eq!(owner(store, app).await, chosen);
    // Neither does any of it touch what people wrote down.
    store.set_note(app, "Restart it once.", None, CLI, NOW).await.unwrap();
    store.sync(cluster, all(), NOW).await.unwrap();
    assert_eq!(store.note(app).await.unwrap().unwrap().text, "Restart it once.");
    // Without the choice, the rules decide again.
    store.assign(&[Assignment { asset: app, team: None }], CLI, NOW).await.unwrap();
    assert_eq!(owner(store, app).await, (Some(red), Some("rule".to_owned())));
    // A member cannot have an owner of its own.
    let refused = store.assign(&[Assignment { asset: pod, team: Some(blue) }], CLI, NOW).await;
    assert!(matches!(refused, Err(StoreError::NotFound)));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_complete_sync_marks_something_missing() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let names = ["a", "b", "c", "d"];
    let all = snapshot(names.map(|name| group(name, "x")).into(), vec![edge("a", "b", EdgeKind::Calls)]);
    store.sync(cluster, all, NOW).await.unwrap();

    let fewer = snapshot(vec![group("a", "x"), group("c", "x"), group("d", "x")], Vec::new());
    let refused = Snapshot {
        complete: false,
        problems: vec!["Cannot read Ingresses in this cluster".to_owned()],
        ..fewer.clone()
    };
    let done = store.sync(cluster, refused, NOW).await.unwrap();
    assert!(!done.complete);
    let b = find(store, "b").await;
    assert_eq!(store.asset(b).await.unwrap().missing_since, None);
    assert_eq!(store.load_graph().await.unwrap().input.edges.len(), 1);
    let run = store.sources().await.unwrap()[0].last_run.clone().unwrap();
    assert_eq!(
        (run.status, run.problems),
        (SyncStatus::Partial, vec!["Cannot read Ingresses in this cluster".to_owned()])
    );

    let done = store.sync(cluster, fewer, NOW).await.unwrap();
    assert!(done.complete);
    assert_eq!(done.missing, 1);
    assert_eq!(store.asset(b).await.unwrap().missing_since, Some(NOW));
    assert_eq!(store.load_graph().await.unwrap().input.edges.len(), 0);
}

/// Without the permission to read Deployments, petak still learns from their pods that they exist. It learns nothing
/// about their labels, and that must not cost anybody their owner.
#[tokio::test(flavor = "multi_thread")]
async fn a_partial_sync_takes_nothing_away() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let app = |labels: &[(&str, &str)], technology: Option<&str>| {
        let labels = labels.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect();
        petak_core::snapshot::SnapshotAsset { labels, technology: technology.map(str::to_owned), ..group("app", "x") }
    };
    store.sync(cluster, snapshot(vec![app(&[("team", "red")], Some("redis"))], Vec::new()), NOW).await.unwrap();
    let red = store.create_team("Red", Reach::default(), CLI, NOW).await.unwrap();
    let field = Field::Label { key: "team".to_owned() };
    save_rules(store, vec![NewRule { field, ..rule(&["red"], red) }]).await;
    let id = find(store, "app").await;
    assert_eq!(owner(store, id).await.0, Some(red));

    let half = Snapshot { complete: false, ..snapshot(vec![app(&[("tier", "web")], None)], Vec::new()) };
    store.sync(cluster, half, NOW).await.unwrap();
    let row = store.asset(id).await.unwrap();
    assert_eq!(row.team, Some(red), "a missing permission took the owner away");
    assert_eq!(row.labels, serde_json::json!({ "team": "red", "tier": "web" }));
    assert_eq!(row.technology.map(|known| known.id()), Some("redis"));

    // A complete sync knows better.
    store.sync(cluster, snapshot(vec![app(&[], None)], Vec::new()), NOW).await.unwrap();
    let row = store.asset(id).await.unwrap();
    assert_eq!((row.team, row.labels, row.technology), (None, serde_json::json!({}), None));
}

#[tokio::test(flavor = "multi_thread")]
async fn far_fewer_assets_need_an_admin() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let many =
        |count: usize| snapshot((0..count).map(|number| group(&format!("g{number}"), "x")).collect(), Vec::new());
    store.sync(cluster, many(10), NOW).await.unwrap();
    let done = store.sync(cluster, many(4), NOW).await.unwrap();
    assert_eq!((done.complete, done.missing), (false, 0));
    assert_eq!(done.problems, [petak_core::sync::FAR_FEWER]);

    store.accept_small(done.run, CLI, NOW).await.unwrap();
    assert!(store.sources().await.unwrap()[0].accept_small);
    let done = store.sync(cluster, many(4), NOW).await.unwrap();
    assert_eq!((done.complete, done.missing), (true, 6));
    // It counts once.
    assert!(!store.sources().await.unwrap()[0].accept_small);
    assert!(!store.sync(cluster, many(1), NOW).await.unwrap().complete);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_by_a_person_survives_a_sync() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let all = || snapshot(vec![group("a", "x"), group("b", "x")], vec![edge("a", "b", EdgeKind::Calls)]);
    store.sync(cluster, all(), NOW).await.unwrap();
    let (a, b) = (find(store, "a").await, find(store, "b").await);
    let evidence = Evidence { found_in: Some("Added by Ana".to_owned()), ..Evidence::default() };
    let edge = |from, to| NewEdge { from, to, kind: EdgeKind::Calls, evidence: evidence.clone() };
    let id = store.add_edges(&[edge(b, a)], CLI, NOW).await.unwrap()[0];
    // All or nothing: the first of these two is new, and still it is not added.
    assert!(matches!(store.add_edges(&[edge(a, b), edge(b, a)], CLI, NOW).await, Err(StoreError::Taken)));
    assert_eq!(db.count("SELECT count(*) FROM edges WHERE source_id IS NULL").await, 1);
    store.sync(cluster, all(), NOW).await.unwrap();
    store.sync(cluster, snapshot(vec![group("a", "x"), group("b", "x")], Vec::new()), NOW).await.unwrap();
    let edges = store.load_graph().await.unwrap().input.edges;
    assert_eq!(edges.iter().map(|edge| edge.id).collect::<Vec<_>>(), [id]);

    // One that a source reported is not a person's to remove.
    store.sync(cluster, all(), NOW).await.unwrap();
    let reported = store.load_graph().await.unwrap().input.edges.into_iter().find(|edge| edge.id != id).unwrap().id;
    assert!(matches!(store.remove_edge(reported, CLI, NOW).await, Err(StoreError::NotFound)));
    store.remove_edge(id, CLI, NOW).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_syncs_of_one_source_never_run_together() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let many = || snapshot((0..4000).map(|number| group(&format!("g{number}"), "x")).collect(), Vec::new());
    let (one, two) = tokio::join!(store.sync(cluster, many(), NOW), store.sync(cluster, many(), NOW));
    let busy = [&one, &two].iter().filter(|done| matches!(done, Err(StoreError::Busy))).count();
    // The second one either waited for its turn by chance, or was turned away. It never failed otherwise.
    assert!([one.is_ok(), two.is_ok()].contains(&true));
    assert_eq!(busy, usize::from(one.is_err()) + usize::from(two.is_err()));
    assert_eq!(db.count("SELECT count(*) FROM assets").await, 4000);
    assert_eq!(db.count("SELECT count(*) FROM sync_runs WHERE status = 'running'").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn old_missing_things_are_removed_and_groups_stay() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let all = snapshot(
        vec![group("app", "x"), member("p1", "app"), member("p2", "app"), group("gone", "x"), group("db", "x")],
        vec![edge("app", "db", EdgeKind::Calls)],
    );
    store.sync(cluster, all, NOW).await.unwrap();
    let fewer = || snapshot(vec![group("app", "x"), member("p1", "app"), group("db", "x")], Vec::new());
    store.sync(cluster, fewer(), NOW + Duration::days(1)).await.unwrap();
    assert_eq!(db.count("SELECT count(*) FROM assets WHERE missing_since IS NOT NULL").await, 2);
    store.sync(cluster, fewer(), NOW + Duration::days(9)).await.unwrap();
    // The pod is gone for good, the group stays until an admin removes it.
    assert_eq!(db.count("SELECT count(*) FROM assets WHERE missing_since IS NOT NULL").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM edges").await, 1);
    store.sync(cluster, fewer(), NOW + Duration::days(32)).await.unwrap();
    assert_eq!(db.count("SELECT count(*) FROM edges").await, 0);

    let (app, gone) = (find(store, "app").await, find(store, "gone").await);
    assert!(matches!(store.remove_missing(app, CLI, NOW).await, Err(StoreError::NotFound)));
    store.remove_missing(gone, CLI, NOW).await.unwrap();
    assert_eq!(db.count("SELECT count(*) FROM assets").await, 3);
}

/// Many companies still have a database outside of the cluster, and a Service that leads there.
#[tokio::test(flavor = "multi_thread")]
async fn a_service_finds_the_server_at_its_address() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let file = store.create_source(SourceKind::Csv, "servers", None, CLI, NOW).await.unwrap();
    let at = |name: &str, kind: &str, addresses: &str| SnapshotAsset {
        asset_type: kind.to_owned(),
        details: [("addresses".to_owned(), addresses.to_owned())].into(),
        ..group(name, "x")
    };
    let leads = |from: &str, address: &str| {
        let mut one = edge(from, "", EdgeKind::Calls);
        one.to = End::At(address.to_owned());
        one
    };
    let sync = async || {
        let services = vec![group("db", "x"), at("cards", "external-api", "api.cards.example"), group("two", "x")];
        let edges = vec![leads("db", "10.9.8.7"), leads("cards", "api.cards.example"), leads("two", "10.0.0.1")];
        store.sync(cluster, snapshot(services, edges), NOW).await.unwrap();
        let graph = Graph::build(store.load_graph().await.unwrap().input);
        let name = |ix| graph.group(ix).unwrap().name.to_string();
        graph.links().iter().map(|link| (name(link.from), name(link.to))).collect::<Vec<_>>()
    };
    assert_eq!(sync().await, [], "nobody is there yet");
    let servers = vec![
        at("old-db", "server", "old-db.corp.example, 10.9.8.7"),
        at("gateway-1", "server", "10.0.0.1"),
        at("gateway-2", "server", "10.0.0.1"),
        at("cards-proxy", "server", "api.cards.example"),
    ];
    store.sync(file, snapshot(servers, Vec::new()), NOW).await.unwrap();
    // An address that two servers share leads to nobody. A Service with an outside name is not at that address itself.
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(sync().await, [pair("cards", "cards-proxy"), pair("db", "old-db")]);
}

/// Clusters start tasks all day long. Without this, every one of them would stay on the map forever.
#[tokio::test(flavor = "multi_thread")]
async fn tasks_go_away_by_themselves_unless_they_matter_to_someone() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let of = |name: &str, kind: &str| SnapshotAsset { asset_type: kind.to_owned(), ..group(name, "x") };
    let stay = || ["app", "front", "other"].map(|name| group(name, "x")).to_vec();
    let tasks = ["build-1", "legacy-pod", "noted-pod", "owned-pod", "calling-pod"].map(|name| of(name, "pod"));
    let more = [of("migrate", "job"), of("pipeline-x2x9k", "PipelineRun"), of("worker", "deployment")];
    let more = [more.as_slice(), &[of("node-1", "Node")]].concat();
    let all = [stay(), tasks.to_vec(), more.to_vec()].concat();
    // Something in the cluster calls this one, so it is no task, whatever it looks like.
    store.sync(cluster, snapshot(stay(), Vec::new()), NOW).await.unwrap();
    let calls = vec![edge("front", "legacy-pod", EdgeKind::Calls), edge("build-1", "node-1", EdgeKind::RunsOn)];
    store.sync(cluster, snapshot(all, calls), NOW + Duration::minutes(1)).await.unwrap();
    // Nobody can read about every task that starts. The others are news.
    assert_eq!(db.count("SELECT count(*) FROM changes WHERE kind = 'asset_added'").await, 3);

    let team = store.create_team("Red", Reach::default(), CLI, NOW).await.unwrap();
    let (owned, noted) = (find(store, "owned-pod").await, find(store, "noted-pod").await);
    store.assign(&[Assignment { asset: owned, team: Some(team) }], CLI, NOW).await.unwrap();
    store.set_note(noted, "Start it again by hand.", None, CLI, NOW).await.unwrap();
    let (from, to) = (find(store, "calling-pod").await, find(store, "app").await);
    let call = NewEdge { from, to, kind: EdgeKind::Calls, evidence: Evidence::default() };
    store.add_edges(&[call], CLI, NOW).await.unwrap();

    let left = async |after: Duration| {
        // Far fewer groups than before, but only tasks are gone, and that is normal.
        let done = store.sync(cluster, snapshot(stay(), Vec::new()), NOW + after).await.unwrap();
        assert!(done.complete, "{:?}", done.problems);
        let graph = Graph::build(store.load_graph().await.unwrap().input);
        graph.groups().filter(|(_, one)| one.is_missing()).map(|(_, one)| one.name.to_string()).collect::<Vec<_>>()
    };
    let matter = ["calling-pod", "legacy-pod", "noted-pod", "owned-pod"];
    // A kind that petak does not know may come back, and people ask which node is gone.
    let hour = [&matter[..3], &["node-1"], &matter[3..], &["pipeline-x2x9k", "worker"]].concat();
    assert_eq!(
        left(Duration::hours(1)).await.iter().collect::<BTreeSet<_>>(),
        hour.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>().iter().collect()
    );
    assert_eq!(left(Duration::days(9)).await, [&matter[..], &["worker"]].concat());

    // The rest waits for an admin.
    let before = NOW + Duration::days(1);
    assert_eq!(store.remove_all_missing(before, CLI, NOW).await.unwrap(), 5);
    assert_eq!(store.remove_all_missing(before, CLI, NOW).await.unwrap(), 0);
    assert_eq!(db.count("SELECT count(*) FROM assets").await, 3);
}

/// A collector sends a snapshot every few minutes, for years.
#[tokio::test(flavor = "multi_thread")]
async fn old_syncs_are_forgotten_but_never_the_last_good_one() {
    let db = Database::new().await;
    let store = &db.store;
    let (cluster, file) = (source(store, "cluster").await, source(store, "file").await);
    let all = || snapshot(vec![group("a", "x")], Vec::new());
    store.sync(file, all(), NOW).await.unwrap();
    for day in [0, 10, 20] {
        store.sync(cluster, all(), NOW + Duration::days(day)).await.unwrap();
    }
    let runs = async |of: SourceId| db.count(&format!("SELECT count(*) FROM sync_runs WHERE source_id = '{of}'")).await;
    assert_eq!(runs(cluster).await, 3);
    store.sync(cluster, all(), NOW + Duration::days(105)).await.unwrap();
    assert_eq!(runs(cluster).await, 2);
    // Without its last good sync, the next file would look like the first one, and nothing in it like news.
    store
        .sync(file, snapshot(vec![group("a", "x"), group("b", "x")], Vec::new()), NOW + Duration::days(200))
        .await
        .unwrap();
    assert_eq!(runs(file).await, 1);
    assert_eq!(store.changes(&ChangeFilter::default(), 10).await.unwrap()[0].kind, "asset_added");
}

#[tokio::test(flavor = "multi_thread")]
async fn news_is_written_once_per_group_and_never_for_the_first_sync() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let index = |pods: usize| {
        let mut assets = vec![group("index", "x"), group("web", "x")];
        assets.extend((0..pods).map(|number| member(&format!("index-{number}"), "index")));
        assets
    };
    store.sync(cluster, snapshot(index(12), Vec::new()), NOW).await.unwrap();
    assert_eq!(store.changes(&ChangeFilter::default(), 10).await.unwrap().len(), 0);
    store.sync(cluster, snapshot(index(11), vec![edge("web", "index", EdgeKind::Calls)]), NOW).await.unwrap();
    let mut kinds: Vec<String> =
        store.changes(&ChangeFilter::default(), 10).await.unwrap().into_iter().map(|change| change.kind).collect();
    kinds.sort();
    assert_eq!(kinds, ["edge_added", "members_missing"]);
    let id = find(store, "index").await;
    assert_eq!(store.shrunk(NOW - Duration::days(1)).await.unwrap(), [(id, 12)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn search_ignores_separators_and_special_letters() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let mut assets: Vec<_> =
        ["legacy-fraud-vm", "legacy-fraud-vm-copy", "fraud", "a%b", "a_b", "axb"].map(|name| group(name, "x")).into();
    assets.push(member("fraud-7d9f-abcde", "fraud"));
    store.sync(cluster, snapshot(assets, Vec::new()), NOW).await.unwrap();
    let search = async |typed: &str| -> Vec<String> {
        let words = petak_core::text::search_words(typed);
        let found = store.search(&words, petak_core::text::search_form(typed.trim()).as_str(), 20).await.unwrap();
        found.into_iter().map(|one| one.name).collect()
    };
    assert_eq!(search("legacy fraud VM").await, ["legacy-fraud-vm", "legacy-fraud-vm-copy"]);
    // Exact first, then groups before members, then shorter names.
    assert_eq!(search("fraud").await, ["fraud", "legacy-fraud-vm", "legacy-fraud-vm-copy", "fraud-7d9f-abcde"]);
    assert_eq!(search("a%b").await, ["a%b"]);
    assert_eq!(search("vm copy legacy fraud and more words here").await, Vec::<String>::new());
    assert_eq!(search("copy vm fraud legacy v m").await, ["legacy-fraud-vm-copy"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn members_come_in_pages_in_both_directions() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let mut assets = vec![group("app", "x"), group("node-01", "x"), group("node-02", "x")];
    assets.extend((0..25).map(|number| member(&format!("app-{number:02}"), "app")));
    let edges = (0..25)
        .map(|number| edge(&format!("app-{number:02}"), &format!("node-0{}", number % 2 + 1), EdgeKind::RunsOn))
        .collect();
    store.sync(cluster, snapshot(assets, edges), NOW).await.unwrap();
    let app = find(store, "app").await;
    let all = MemberFilter::default();
    let names = |rows: &[petak_store::MemberRow]| rows.iter().map(|row| row.name.clone()).collect::<Vec<_>>();
    let first = store.members(app, &all, &MemberPage::First, 10).await.unwrap();
    assert_eq!((names(&first)[0].as_str(), first.len()), ("app-00", 10));
    assert_eq!(first[0].hosts, ["node-01"]);
    let last = first.last().unwrap();
    let second = store.members(app, &all, &MemberPage::After(last.search_name.clone(), last.id), 10).await.unwrap();
    assert_eq!(names(&second)[0], "app-10");
    let start = &second[0];
    let back = store.members(app, &all, &MemberPage::Before(start.search_name.clone(), start.id), 10).await.unwrap();
    assert_eq!(names(&back), names(&first));
    assert_eq!(store.count_members(app, &all, Some((start.search_name.as_str(), start.id))).await.unwrap(), (25, 10));
    let on_node = MemberFilter { words: vec!["node".to_owned(), "02".to_owned()], missing: None };
    assert_eq!(store.count_members(app, &on_node, None).await.unwrap().0, 12);
    for (missing, some) in [(true, 0), (false, 25)] {
        let filter = MemberFilter { missing: Some(missing), ..MemberFilter::default() };
        assert_eq!(store.members(app, &filter, &MemberPage::First, 50).await.unwrap().len(), some);
        assert_eq!(store.count_members(app, &filter, None).await.unwrap().0, some as i64);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_graph_knows_where_members_run() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let assets = vec![
        group("app", "x"),
        member("p1", "app"),
        member("p2", "app"),
        group("single", "x"),
        member("s1", "single"),
        group("n1", "x"),
        group("n2", "x"),
    ];
    let edges = vec![
        edge("p1", "n1", EdgeKind::RunsOn),
        edge("p2", "n2", EdgeKind::RunsOn),
        edge("s1", "n1", EdgeKind::RunsOn),
        edge("app", "single", EdgeKind::Calls),
    ];
    store.sync(cluster, snapshot(assets, edges), NOW).await.unwrap();
    let graph = Graph::build(store.load_graph().await.unwrap().input);
    let at = |name: &str| graph.groups().find(|(_, group)| &*group.name == name).unwrap().0;
    let impact = graph.impact(Start::Group(at("n1")));
    let names: Vec<&str> = impact.groups.iter().map(|one| &*graph.group(one.group).unwrap().name).collect();
    // All of `single` runs there, and `app` calls it. Of `app` itself, only one of two pods does.
    assert_eq!(names, ["single", "app"]);
    let impact = graph.impact(Start::Group(at("n2")));
    assert_eq!(impact.groups.len(), 0);
    assert_eq!((impact.partly_hosted[0].lost, impact.partly_hosted[0].members), (1, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_can_point_to_assets_of_another_source() {
    let db = Database::new().await;
    let store = &db.store;
    let (cluster, file) = (source(store, "cluster").await, source(store, "file").await);
    store.sync(cluster, snapshot(vec![group("payment", "x")], Vec::new()), NOW).await.unwrap();
    let found = store.look_up(&["payment".to_owned(), "nobody".to_owned()], file).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "payment");
    assert_eq!(store.look_up(&["payment".to_owned()], cluster).await.unwrap().len(), 0);
    let mut call = edge("x", "vm", EdgeKind::Calls);
    call.from = End::Other(found[0].1);
    let team = store.create_team("Payment", Reach::default(), CLI, NOW).await.unwrap();
    let mut vm = group("vm", "y");
    vm.team = Some("PAYMENT".to_owned());
    store.sync(file, snapshot(vec![vm], vec![call]), NOW).await.unwrap();
    assert_eq!(store.load_graph().await.unwrap().input.edges.len(), 1);
    assert_eq!(owner(store, find(store, "vm").await).await, (Some(team), Some("source".to_owned())));
    // Deleting a source removes what it brought, and nothing else.
    store.delete_source(cluster, CLI, NOW).await.unwrap();
    assert_eq!(db.count("SELECT count(*) FROM assets").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM edges").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn teams_keep_their_place_and_never_take_the_one_without_an_owner() {
    let db = Database::new().await;
    let store = &db.store;
    for number in 0..10 {
        store.create_team(&format!("team {number}"), Reach::default(), CLI, NOW).await.unwrap();
    }
    let slots: Vec<Option<i32>> = store.teams().await.unwrap().iter().map(|team| team.city_slot).collect();
    assert_eq!(slots, [0, 1, 2, 3, 4, 5, 6, 7, 9, 10].map(Some));
    let third = store.teams().await.unwrap()[2].id;
    store.delete_team(third, CLI, NOW).await.unwrap();
    store.create_team("new", Reach::default(), CLI, NOW).await.unwrap();
    let new = store.teams().await.unwrap().into_iter().find(|team| team.name == "new").unwrap();
    assert_eq!(new.city_slot, Some(2));
    assert!(matches!(store.create_team("NEW", Reach::default(), CLI, NOW).await, Err(StoreError::Taken)));
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_are_saved_as_a_whole_and_keep_their_order() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    store.sync(cluster, snapshot(vec![group("a", "pay-prod"), group("b", "web")], Vec::new()), NOW).await.unwrap();
    let red = store.create_team("Red", Reach::default(), CLI, NOW).await.unwrap();
    store
        .save_rules(
            &["Blue".to_owned(), "RED".to_owned()],
            |teams| Ok(vec![rule(&["pay-*"], teams["blue"]), rule(&["*"], teams["red"])]),
            CLI,
            NOW,
        )
        .await
        .unwrap();
    assert_eq!(store.teams().await.unwrap().len(), 2);
    let a = find(store, "a").await;
    assert_ne!(owner(store, a).await.0, Some(red));
    // Turned around, the wide rule wins.
    let mut rows = store.rules().await.unwrap();
    rows.reverse();
    let turned = rows
        .into_iter()
        .map(|row| NewRule {
            id: Some(row.rule.id),
            enabled: true,
            field: row.rule.field,
            patterns: row.rule.patterns,
            team: row.rule.team,
        })
        .collect();
    save_rules(store, turned).await;
    assert_eq!(owner(store, a).await.0, Some(red));
    save_rules(store, Vec::new()).await;
    assert_eq!(owner(store, a).await, (None, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flow_follows_its_connections() {
    let db = Database::new().await;
    let store = &db.store;
    let cluster = source(store, "cluster").await;
    let all = snapshot(vec![group("a", "x"), group("b", "x")], vec![edge("a", "b", EdgeKind::Calls)]);
    store.sync(cluster, all, NOW).await.unwrap();
    let edges: Vec<_> = store.load_graph().await.unwrap().input.edges.iter().map(|edge| edge.id).collect();
    let flow = NewFlow { name: "Checkout".to_owned(), color: 1, edges };
    let id = store.create_flow(&flow, CLI, NOW).await.unwrap();
    assert!(matches!(store.create_flow(&flow, CLI, NOW).await, Err(StoreError::Taken)));
    assert_eq!(store.load_graph().await.unwrap().input.edges[0].flows, [id]);
    store.change_flow(id, &NewFlow { edges: Vec::new(), ..flow }, CLI, NOW).await.unwrap();
    assert_eq!(store.flows().await.unwrap()[0].edges.len(), 0);
    store.delete_flow(id, CLI, NOW).await.unwrap();
    assert!(matches!(store.delete_flow(id, CLI, NOW).await, Err(StoreError::NotFound)));
}

#[tokio::test(flavor = "multi_thread")]
async fn there_is_always_an_admin_left() {
    let db = Database::new().await;
    let store = &db.store;
    let ana = store.create_user("ana@example.com", "Ana", "admin", "x", CLI, NOW).await.unwrap();
    assert!(matches!(
        store.create_user("ANA@example.com", "Ana", "admin", "x", CLI, NOW).await,
        Err(StoreError::Taken)
    ));
    assert!(matches!(store.change_user(ana, "Ana", "viewer", false, CLI, NOW).await, Err(StoreError::Taken)));
    assert!(matches!(store.change_user(ana, "Ana", "admin", true, CLI, NOW).await, Err(StoreError::Taken)));
    let budi = store.create_user("budi@example.com", "Budi", "admin", "x", CLI, NOW).await.unwrap();
    store.start_session(ana, "ana@example.com", "hash", NOW, NOW + Duration::hours(12)).await.unwrap();
    assert!(store.session("hash", NOW).await.unwrap().is_some());
    assert!(store.session("hash", NOW + Duration::hours(13)).await.unwrap().is_none());
    // Disabling someone ends their sessions at once.
    store.change_user(ana, "Ana", "admin", true, Actor(Some(budi)), NOW).await.unwrap();
    assert!(store.session("hash", NOW).await.unwrap().is_none());
    assert!(store.account("ana@example.com").await.unwrap().is_none());
    let (log, total) = store.audit_log(None, 50).await.unwrap();
    assert_eq!(log.len() as i64, total);
    assert_eq!((log[0].who.as_deref(), log[0].action.as_str()), (Some("Budi"), "user_changed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_passwords_are_counted_until_one_is_right() {
    let db = Database::new().await;
    let store = &db.store;
    let ana = store.create_user("ana@example.com", "Ana", "admin", "x", CLI, NOW).await.unwrap();
    let day = NOW - Duration::days(1);
    for minute in 0..3 {
        store.record_wrong_password("ana@example.com", CLI, NOW + Duration::minutes(minute)).await.unwrap();
    }
    assert_eq!(store.wrong_passwords("ana@example.com", day).await.unwrap(), (3, Some(NOW + Duration::minutes(2))));
    assert_eq!(store.wrong_passwords("someone@example.com", day).await.unwrap(), (0, None));
    store
        .start_session(ana, "ana@example.com", "hash", NOW + Duration::minutes(3), NOW + Duration::hours(12))
        .await
        .unwrap();
    assert_eq!(store.wrong_passwords("ana@example.com", day).await.unwrap().0, 0);
    store.set_password(ana, "y", CLI, NOW).await.unwrap();
    assert!(store.session("hash", NOW + Duration::minutes(4)).await.unwrap().is_none());
}
