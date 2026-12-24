//! Invented data: the demo company, and one that is very large.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Context, bail};
use petak_core::{
    graph::Graph,
    ids::EdgeId,
    owners::Field,
    snapshot::{ADDRESSES, End, Evidence, Snapshot, SnapshotAsset, SnapshotEdge, WANTED},
    types::{AssetType, EdgeKind, KnownType, Shape},
};
use petak_store::{Actor, NewFlow, NewRule, Reach, SourceKind, Store, StoreError};
use serde::Deserialize;
use time::Duration;

use crate::app::now;

const WORLD: &str = include_str!("../../../../fixtures/demo/world.json");
const DEMO: &str = "Demo company";
const BIG: &str = "Generated company";
pub(crate) const SHOP: &str = "Invented shop";

#[derive(Deserialize)]
struct World {
    teams: Vec<WorldTeam>,
    groups: Vec<WorldGroup>,
    edges: Vec<WorldEdge>,
}

#[derive(Deserialize)]
struct WorldTeam {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct WorldGroup {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    members: u32,
    team: Option<String>,
    technology: Option<String>,
}

#[derive(Deserialize)]
struct WorldEdge {
    from: String,
    to: String,
    kind: EdgeKind,
    #[serde(default)]
    flows: Vec<String>,
}

/// Random numbers that are the same on every computer.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// From zero up to, but not including, `end`.
    fn below(&mut self, end: u64) -> u64 {
        self.next() % end.max(1)
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        from.get(self.below(from.len() as u64) as usize)
    }

    /// True about once in `times`.
    fn once_in(&mut self, times: u64) -> bool {
        self.below(times) == 0
    }

    /// Five letters, as at the end of the name of a pod.
    fn letters(&mut self) -> String {
        const LETTERS: &[u8] = b"bcdfghjklmnpqrstvwxz2456789";
        (0..5).filter_map(|_| self.pick(LETTERS).copied()).map(char::from).collect()
    }
}

/// Demo data must never mix with what someone really runs.
pub(crate) async fn empty(store: &Store) -> anyhow::Result<()> {
    if let Some(other) = store.sources().await?.iter().find(|source| ![DEMO, BIG, SHOP].contains(&source.name.as_str()))
    {
        bail!("this database holds {}. Demo data only goes into an empty one", other.name);
    }
    store.clear_map().await?;
    Ok(())
}

fn asset(id: &str, kind: &str, name: &str, namespace: Option<&str>) -> SnapshotAsset {
    SnapshotAsset {
        external_id: id.to_owned(),
        asset_type: kind.to_owned(),
        name: name.to_owned(),
        namespace: namespace.map(str::to_owned),
        ..SnapshotAsset::default()
    }
}

fn edge(
    from: &str,
    to: &str,
    kind: EdgeKind,
    over: Option<&str>,
    found_in: &str,
    object: Option<String>,
) -> SnapshotEdge {
    SnapshotEdge {
        from: End::Here(from.to_owned()),
        to: End::Here(to.to_owned()),
        kind,
        evidence: Evidence { over: over.map(str::to_owned), found_in: Some(found_in.to_owned()), object },
    }
}

/// The port that a shape usually answers on, and where such a connection is written down.
const fn port(to: Shape) -> &'static str {
    match to {
        Shape::Net | Shape::Gate => "HTTPS 443",
        Shape::Svc => "HTTP 80",
        Shape::Work => "TCP 8080",
        Shape::Cache => "TCP 6379",
        Shape::Db => "TCP 5432",
        Shape::Queue => "TCP 9092",
        Shape::Vm => "TCP 8443",
    }
}

const fn found_in(from: Shape) -> &'static str {
    match from {
        Shape::Net => "Load balancer settings",
        Shape::Gate => "Ingress rule",
        Shape::Svc => "Service selector",
        // Kubernetes cannot tell what these call, so a file says it.
        Shape::Work | Shape::Db | Shape::Cache | Shape::Queue | Shape::Vm => "CSV file",
    }
}

/// Where a group of the demo company is reached. These numbers and names are kept free for examples, so they never lead
/// to anybody.
fn address(name: &str, shape: Shape, number: usize) -> Option<String> {
    match shape {
        Shape::Net => Some(format!("203.0.113.{}", number + 10)),
        Shape::Gate => Some(format!("{}.example", name.trim_start_matches("ing-"))),
        Shape::Vm => Some(format!("192.0.2.{}", number + 10)),
        Shape::Svc | Shape::Work | Shape::Db | Shape::Cache | Shape::Queue => None,
    }
}

/// "Internal tools" runs in the namespace `internal-tools-prod`.
fn namespace(team: &str) -> String {
    format!("{}-prod", team.to_lowercase().replace(' ', "-"))
}

fn demo_snapshot(world: &World, moment: Moment) -> Snapshot {
    let team = |id: &str| world.teams.iter().find(|team| team.id == id).map(|team| team.name.as_str());
    let shape = |name: &str| {
        world
            .groups
            .iter()
            .find(|group| group.name == name)
            .map_or(Shape::Svc, |group| AssetType::from_text(&group.kind).shape())
    };
    let here = |name: &str| moment >= Moment::RefundApiAdded || name != "refund-api";
    let mut assets = Vec::new();
    for (number, group) in world.groups.iter().enumerate().filter(|(_, group)| here(&group.name)) {
        let home = match group.name.as_str() {
            // It started out with the Platform team.
            "redis-session" if moment < Moment::RedisMoved => Some("Platform"),
            _ => group.team.as_deref().and_then(team),
        };
        let home = home.map(namespace);
        let address = address(&group.name, shape(&group.name), number).map(|address| (ADDRESSES.to_owned(), address));
        // One instance of the index is lost, and somebody should look after that.
        let wanted = group.members + u32::from(group.name == "search-index");
        let wanted = (group.members > 1).then(|| (WANTED.to_owned(), wanted.to_string()));
        assets.push(SnapshotAsset {
            technology: group.technology.clone(),
            details: address.into_iter().chain(wanted).collect(),
            ..asset(&group.name, &group.kind, &group.name, home.as_deref())
        });
        // A group with one member is one real asset.
        let before = u32::from(group.name == "search-index" && moment < Moment::IndexLost);
        let members = if group.members == 1 { 0 } else { group.members + before };
        let mut dice = Dice(group.name.bytes().fold(7, |sum, byte| sum * 31 % 1_000_003 + u64::from(byte)));
        let work = shape(&group.name) == Shape::Work;
        for number in 1..=members {
            let name = if work {
                format!("{}-7d9f-{}", group.name, dice.letters())
            } else {
                format!("{}-{number}", group.name)
            };
            let node = format!("node-{:02}", dice.below(12) + 1);
            assets.push(SnapshotAsset {
                parent: Some(group.name.clone()),
                details: BTreeMap::from([("node".to_owned(), node)]),
                ..asset(&name, if work { "pod" } else { &group.kind }, &name, home.as_deref())
            });
        }
    }
    let edges = world
        .edges
        .iter()
        .filter(|one| here(&one.from) && here(&one.to))
        .filter(|one| {
            moment >= Moment::FraudCalled || (one.from.as_str(), one.to.as_str()) != ("payment", "legacy-fraud-vm")
        })
        .map(|one| edge(&one.from, &one.to, one.kind, Some(port(shape(&one.to))), found_in(shape(&one.from)), None))
        .collect();
    Snapshot { complete: true, assets, edges, ..Snapshot::default() }
}

/// What has happened so far. The demo company has a few days of history.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Moment {
    Start,
    RedisMoved,
    RefundApiAdded,
    FraudCalled,
    IndexLost,
    Now,
}

/// Loads `fixtures/demo`, with a few days of history.
pub async fn demo(store: &Store) -> anyhow::Result<()> {
    empty(store).await?;
    let world: World = serde_json::from_str(WORLD)?;
    let nobody = Actor(None);
    let today = now();
    let start = today - Duration::days(3);

    let mut rules = Vec::new();
    for team in &world.teams {
        let room = format!("team-{}", team.name.to_lowercase().split(' ').next().unwrap_or_default());
        let (channel, link) = (format!("#{room}"), format!("https://chat.example/{room}"));
        let reach = Reach { channel: Some(&channel), link: Some(&link) };
        let id = store.create_team(&team.name, reach, nobody, start).await?;
        rules.push(NewRule {
            id: None,
            enabled: true,
            field: Field::Namespace,
            patterns: vec![format!("{}-*", team.name.to_lowercase().replace(' ', "-"))],
            team: id,
        });
    }
    store.save_rules(&[], move |_| Ok(rules), nobody, start).await?;
    let source = store.create_source(SourceKind::Kubernetes, DEMO, None, nobody, start).await?;
    for (moment, at) in [
        (Moment::Start, start),
        (Moment::RedisMoved, today - Duration::days(2)),
        (Moment::RefundApiAdded, today - Duration::hours(30)),
        (Moment::FraudCalled, today - Duration::hours(24)),
        (Moment::IndexLost, today - Duration::hours(4)),
        (Moment::Now, today - Duration::minutes(4)),
    ] {
        store.sync(source, demo_snapshot(&world, moment), at).await?;
    }

    let graph = Graph::build(store.load_graph().await?.input);
    let edge_ids: HashMap<(String, String), EdgeId> = graph
        .links()
        .iter()
        .filter_map(|link| {
            let names = (graph.group(link.from)?.name.to_string(), graph.group(link.to)?.name.to_string());
            Some((names, link.edges.first()?.id))
        })
        .collect();
    // The journey "Internal" of the fixture is what every connection without a flow is.
    for (color, name) in ["Checkout", "Payment", "Refund", "Search"].into_iter().enumerate() {
        let edges = world
            .edges
            .iter()
            .filter(|edge| edge.flows.iter().any(|flow| flow == name))
            .filter_map(|edge| edge_ids.get(&(edge.from.clone(), edge.to.clone())).copied())
            .collect();
        store.create_flow(&NewFlow { name: name.to_owned(), color: color as i16, edges }, nobody, start).await?;
    }
    println!(
        "The demo company is ready: {} teams, {} groups, {} assets.",
        world.teams.len(),
        graph.len(),
        graph.assets()
    );
    Ok(())
}

const TEAMS: [&str; 40] = [
    "Accounts",
    "Ads",
    "Analytics",
    "Billing",
    "Booking",
    "Cards",
    "Catalog",
    "Chat",
    "Checkout",
    "Claims",
    "Compliance",
    "Content",
    "Data",
    "Delivery",
    "Disputes",
    "Fraud",
    "Gifts",
    "Growth",
    "Identity",
    "Insurance",
    "Inventory",
    "Ledger",
    "Loans",
    "Loyalty",
    "Maps",
    "Merchant",
    "Messaging",
    "Mobile",
    "Network",
    "Notifications",
    "Orders",
    "Partner",
    "Payments",
    "Platform",
    "Pricing",
    "Reports",
    "Returns",
    "Search",
    "Support",
    "Web",
];
const WORDS: [&str; 24] = [
    "account", "address", "audit", "basket", "batch", "event", "export", "feed", "history", "import", "invoice",
    "limit", "lookup", "notice", "offer", "order", "price", "profile", "queue", "quote", "report", "rule", "session",
    "status",
];
const NODES: u64 = 400;

/// Generates a company with about `size` assets. It is the same company every time.
pub fn big_snapshot(size: u32) -> Snapshot {
    let mut dice = Dice(20_261_224);
    let mut assets: Vec<SnapshotAsset> = Vec::with_capacity(size as usize);
    let mut edges: Vec<SnapshotEdge> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let node = KnownType::KubernetesNode.id();
    for number in 0..NODES {
        let name = format!("worker-{number:03}");
        assets.push(asset(&format!("core/Node/-/{name}"), node, &name, None));
    }
    let host = |dice: &mut Dice| format!("core/Node/-/worker-{:03}", dice.below(NODES));

    // Old servers that nobody claims, each called by some application.
    let mut servers: Vec<String> = Vec::new();
    for number in 0..u64::from(size) / 700 {
        let word = dice.pick(&WORDS).copied().unwrap_or_default();
        let id = format!("server/legacy-{word}-{number:03}");
        assets.push(asset(&id, KnownType::Server.id(), &format!("legacy-{word}-{number:03}"), None));
        servers.push(id);
    }

    // The services that other teams can call. Mostly older ones are called, so loops stay rare.
    let mut services: Vec<String> = Vec::new();
    // One team has a single asset.
    assets.push(asset("static-site/web-prod/web-status", "static-site", "web-status", Some(&namespace("Web"))));
    while assets.len() < size as usize {
        // A few teams are much larger than the others.
        let place = (dice.below(39) * dice.below(39) / 39) as usize;
        let team = TEAMS.get(place).copied().unwrap_or_default();
        let space = namespace(team);
        let words = [dice.pick(&WORDS), dice.pick(&WORDS)].map(|word| word.copied().unwrap_or_default());
        let mut app = format!("{}-{}-{}", team.to_lowercase(), words[0], words[1]);
        if dice.once_in(50) {
            app = format!("{app}-with-a-very-long-name-that-does-not-fit-anywhere");
            app.truncate(60);
        }
        if !used.insert(app.clone()) {
            app = format!("{app}-{}", used.len());
            used.insert(app.clone());
        }
        let id = |kind: &str, name: &str| format!("{kind}/{space}/{name}");
        let labels = BTreeMap::from([
            ("app.kubernetes.io/name".to_owned(), app.clone()),
            ("app.kubernetes.io/part-of".to_owned(), format!("{}-{}", team.to_lowercase(), words[0])),
        ]);
        let mut group = |kind: &str, name: &str| {
            let one = id(kind, name);
            assets.push(SnapshotAsset { labels: labels.clone(), ..asset(&one, kind, name, Some(&space)) });
            one
        };
        let api = group("kubernetes-service", &format!("{app}-api"));
        let work = group("deployment", &app);
        edges.push(edge(&api, &work, EdgeKind::Calls, Some("TCP 8080"), "Service selector", None));
        if dice.once_in(3) {
            let gate = group("ingress", &format!("{app}-web"));
            edges.push(edge(&gate, &api, EdgeKind::Calls, Some("HTTP 80"), "Ingress rule", None));
        }
        for (kind, chance, over) in [("database", 3, "TCP 5432"), ("cache", 5, "TCP 6379"), ("queue", 9, "TCP 9092")] {
            if dice.once_in(chance) {
                let store = group(kind, &format!("{app}-{kind}"));
                edges.push(edge(&work, &store, EdgeKind::Calls, Some(over), "CSV file", None));
            }
        }
        for _ in 0..dice.below(3) {
            if let Some(other) = dice.pick(&services) {
                edges.push(edge(&work, other, EdgeKind::Calls, Some("HTTP 80"), "CSV file", None));
            }
        }
        if dice.once_in(12)
            && let Some(server) = dice.pick(&servers)
        {
            edges.push(edge(&work, server, EdgeKind::Calls, Some("TCP 8443"), "CSV file", None));
        }
        // Now and then something older calls something newer, and that can close a loop.
        if dice.once_in(200)
            && let Some(other) = dice.pick(&services).cloned()
        {
            let caller = other.replace("kubernetes-service/", "deployment/").replace("-api", "");
            if assets.iter().rev().take(20_000).any(|one| one.external_id == caller) {
                edges.push(edge(&caller, &api, EdgeKind::Calls, Some("HTTP 80"), "CSV file", None));
            }
        }
        services.push(api);
        let pods = 1 + dice.below(12) * dice.below(12) / 2;
        for _ in 0..pods {
            let name = format!("{app}-{}-{}", dice.letters(), dice.letters());
            let pod = format!("pod/{space}/{name}");
            if !used.insert(pod.clone()) {
                continue;
            }
            edges.push(edge(&pod, &host(&mut dice), EdgeKind::RunsOn, None, "Pod", None));
            assets.push(SnapshotAsset {
                parent: Some(work.clone()),
                ..asset(&pod, KnownType::Pod.id(), &name, Some(&space))
            });
        }
    }
    let known: HashSet<&str> = assets.iter().map(|asset| asset.external_id.as_str()).collect();
    edges.retain(|edge| {
        [&edge.from, &edge.to].iter().all(|end| matches!(end, End::Here(id) if known.contains(id.as_str())))
    });
    Snapshot { complete: true, assets, edges, ..Snapshot::default() }
}

/// Loads a very large company, and says how long saving it took.
pub async fn big(store: &Store, size: u32) -> anyhow::Result<std::time::Duration> {
    empty(store).await?;
    let nobody = Actor(None);
    let mut rules = Vec::new();
    for team in TEAMS {
        let channel = format!("#team-{}", team.to_lowercase());
        let reach = Reach { channel: Some(&channel), link: None };
        let id = store.create_team(team, reach, nobody, now()).await?;
        let patterns = vec![format!("{}-*", team.to_lowercase())];
        rules.push(NewRule { id: None, enabled: true, field: Field::Namespace, patterns, team: id });
        if team == "Platform" {
            let patterns = vec![KnownType::KubernetesNode.id().to_owned()];
            rules.push(NewRule { id: None, enabled: true, field: Field::Type, patterns, team: id });
        }
    }
    store.save_rules(&[], move |_| Ok(rules), nobody, now()).await?;
    let source = store.create_source(SourceKind::Kubernetes, BIG, None, nobody, now()).await?;
    let snapshot =
        tokio::task::spawn_blocking(move || big_snapshot(size)).await.context("cannot generate the company")?;
    let start = std::time::Instant::now();
    let done = store.sync(source, snapshot, now()).await.map_err(|error: StoreError| anyhow::Error::from(error))?;
    let took = start.elapsed();
    println!("{} assets saved in {:.1} seconds.", done.seen, took.as_secs_f32());
    Ok(took)
}

#[cfg(test)]
mod tests {
    use petak_core::sync::{Known, plan};

    use super::*;

    #[test]
    fn the_demo_company_has_what_its_readme_says() {
        let world: World = serde_json::from_str(WORLD).unwrap();
        let done = plan(demo_snapshot(&world, Moment::Now), &Known::default());
        assert!(done.complete, "{:?}", done.problems);
        let alone = done
            .groups
            .iter()
            .filter(|group| !done.members.iter().any(|one| one.parent.as_ref() == Some(&group.external_id)));
        assert_eq!((done.groups.len(), done.edges.len()), (51, 52));
        assert_eq!(done.members.len() + alone.count(), 1347);
    }

    #[test]
    fn the_large_company_is_valid_and_always_the_same() {
        let snapshot = big_snapshot(20_000);
        assert!(snapshot.assets.len() >= 20_000);
        assert_eq!(snapshot, big_snapshot(20_000));
        let done = plan(snapshot, &Known::default());
        assert!(done.complete, "{:?}", done.problems);
        assert!(done.groups.iter().any(|group| group.name.len() == 60));
        assert_eq!(done.groups.iter().filter(|group| group.namespace.as_deref() == Some("web-prod")).count(), 1);
    }
}
