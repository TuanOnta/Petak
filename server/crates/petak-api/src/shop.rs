//! A small invented cluster, exactly as a collector sends it. Every application is a workload and a Service with the same
//! name, and nobody has said yet which one calls which.

use petak_core::{
    owners::Field,
    snapshot::{ADDRESSES, ANY, End, Evidence, Snapshot, SnapshotAsset, SnapshotEdge, WANTED},
    types::{EdgeKind, KnownType},
};
use petak_store::{Actor, NewRule, Reach, SourceKind, Store};
use time::Duration;

use crate::{
    app::now,
    seed::{SHOP, empty},
};

/// Namespace, name, pods, and technology.
type App = (&'static str, &'static str, usize, &'static str);

const DEPLOYMENTS: [App; 11] = [
    ("shop-prod", "storefront", 12, "nginx"),
    ("shop-prod", "cart", 6, "nodejs"),
    ("shop-prod", "checkout", 8, "java"),
    ("shop-prod", "payment", 6, "java"),
    ("shop-prod", "catalog", 9, "go"),
    ("shop-prod", "search", 4, "python"),
    ("shop-prod", "recommendations", 3, "python"),
    ("shop-prod", "mailer", 2, "go"),
    ("warehouse-prod", "stock", 4, "java"),
    ("warehouse-prod", "shipping", 3, "java"),
    // Everybody comes in through here, nobody owns it, and there is only one.
    (DOOR.0, DOOR.1, 1, "nginx"),
];
const DOOR: (&str, &str) = ("ingress-nginx", "ingress-nginx-controller");
const DOOR_ADDRESS: &str = "203.0.113.20";
const STATEFUL_SETS: [App; 5] = [
    ("shop-prod", "cart-redis", 3, "redis"),
    ("shop-prod", "checkout-postgresql", 3, "postgresql"),
    ("events-prod", "kafka", 5, "kafka"),
    ("search-prod", "elasticsearch", 3, "elasticsearch"),
    // There is only one, and two applications want it.
    ("warehouse-prod", "postgresql", 1, "postgresql"),
];
/// What network policies allow: who, whom, over which port, and the name of the policy.
const POLICIES: [(&str, &str, &str, &str); 8] = [
    ("shop-prod/storefront", "shop-prod/cart", "TCP 8080", "shop-prod/allow-storefront"),
    ("shop-prod/storefront", "shop-prod/catalog", "TCP 8080", "shop-prod/allow-storefront"),
    ("shop-prod/storefront", "shop-prod/checkout", "TCP 8080", "shop-prod/allow-storefront"),
    ("shop-prod/checkout", "shop-prod/payment", "TCP 8080", "shop-prod/payment-in"),
    ("shop-prod/checkout", "events-prod/kafka", "TCP 9092", "events-prod/producers"),
    ("shop-prod/payment", "events-prod/kafka", "TCP 9092", "events-prod/producers"),
    ("warehouse-prod/shipping", "events-prod/kafka", "TCP 9092", "events-prod/producers"),
    ("shop-prod/catalog", "search-prod/elasticsearch", "TCP 9200", "search-prod/allow-catalog"),
];
const NODES: usize = 5;
const TEAMS: [(&str, &str); 4] =
    [("Shop", "shop-*"), ("Events", "events-*"), ("Search", "search-*"), ("Warehouse", "warehouse-*")];

/// The end of a pod name, as Kubernetes makes it up.
fn ending(number: usize) -> String {
    const LETTERS: [char; 20] =
        ['b', 'c', 'd', 'f', 'g', 'h', 'j', 'k', 'l', 'm', 'n', 'p', 'q', 'r', 's', 't', 'v', 'w', 'x', 'z'];
    (0..5).filter_map(|place| LETTERS.get((number * 7 + place * 11 + place * number) % LETTERS.len())).collect()
}

fn asset(id: String, kind: KnownType, namespace: Option<&str>, name: String) -> SnapshotAsset {
    SnapshotAsset {
        external_id: id,
        asset_type: kind.id().to_owned(),
        name,
        namespace: namespace.map(str::to_owned),
        ..SnapshotAsset::default()
    }
}

fn reached_at(mut asset: SnapshotAsset, address: String) -> SnapshotAsset {
    asset.details.insert(ADDRESSES.to_owned(), address);
    asset
}

fn edge(from: String, to: String, kind: EdgeKind, evidence: Evidence) -> SnapshotEdge {
    SnapshotEdge { from: End::Here(from), to: End::Here(to), kind, evidence }
}

fn evidence(over: &str, found_in: &str, object: &str) -> Evidence {
    Evidence { over: Some(over.to_owned()), found_in: Some(found_in.to_owned()), object: Some(object.to_owned()) }
}

fn service(place: &str) -> String {
    format!("core/Service/{place}")
}

/// What the collector would send. Addresses and names are kept free for examples, so they never lead to anybody.
pub fn snapshot() -> Snapshot {
    let node = |number: usize| format!("node-{}", number % NODES + 1);
    let mut all = Snapshot { complete: true, ..Snapshot::default() };
    for number in 0..NODES {
        let name = node(number);
        let place = format!("core/Node/-/{name}");
        all.assets
            .push(reached_at(asset(place, KnownType::KubernetesNode, None, name), format!("192.0.2.{}", number + 11)));
    }
    let apps = DEPLOYMENTS.iter().map(|app| (app, KnownType::Deployment, "Deployment"));
    let apps = apps.chain(STATEFUL_SETS.iter().map(|app| (app, KnownType::Statefulset, "StatefulSet")));
    for (number, ((namespace, name, pods, technology), kind, word)) in apps.enumerate() {
        let place = format!("{namespace}/{name}");
        let id = format!("apps/{word}/{place}");
        let mut workload = asset(id.clone(), kind, Some(namespace), (*name).to_owned());
        workload.technology = Some((*technology).to_owned());
        workload.labels.insert("app".to_owned(), (*name).to_owned());
        workload.details.insert(WANTED.to_owned(), pods.to_string());
        all.assets.push(workload);
        for pod in 0..*pods {
            let name = if kind == KnownType::Statefulset {
                format!("{name}-{pod}")
            } else {
                format!("{name}-7d9f8b6c5d-{}", ending(number * 13 + pod))
            };
            let pod_id = format!("core/Pod/{namespace}/{name}");
            let mut one = asset(pod_id.clone(), KnownType::Pod, Some(namespace), name);
            one.parent = Some(id.clone());
            all.assets.push(one);
            // Every pod of kafka ended up on the same node. That is a weak spot, and petak finds it.
            let host = if place == "events-prod/kafka" { node(1) } else { node(number + pod) };
            all.edges.push(edge(pod_id, format!("core/Node/-/{host}"), EdgeKind::RunsOn, Evidence::default()));
        }
        let front = asset(service(&place), KnownType::KubernetesService, Some(namespace), (*name).to_owned());
        all.assets.push(reached_at(front, format!("198.51.100.{}", number + 20)));
        all.edges.push(edge(service(&place), id, EdgeKind::Calls, evidence("TCP 8080", "Service selector", &place)));
    }
    let (tools, report) = ("tools-prod", "nightly-report");
    let id = format!("batch/CronJob/{tools}/{report}");
    let mut nightly = asset(id, KnownType::Cronjob, Some(tools), report.to_owned());
    nightly.details.insert(WANTED.to_owned(), ANY.to_owned());
    all.assets.push(nightly);
    let gate = "networking.k8s.io/Ingress/shop-prod/shop".to_owned();
    let ingress = asset(gate.clone(), KnownType::Ingress, Some("shop-prod"), "shop".to_owned());
    all.assets.push(reached_at(ingress, "shop.example, www.shop.example".to_owned()));
    let rule = evidence("HTTP 80", "Ingress rule", "shop-prod/shop");
    all.edges.push(edge(gate.clone(), service("shop-prod/storefront"), EdgeKind::Calls, rule));
    // The load balancer in front of the software that serves the Ingress. Both say the same address.
    let (namespace, name) = DOOR;
    let front = format!("core/LoadBalancer/{namespace}/{name}");
    let balancer = asset(front.clone(), KnownType::LoadBalancer, Some(namespace), name.to_owned());
    all.assets.push(reached_at(balancer, DOOR_ADDRESS.to_owned()));
    let place = format!("{namespace}/{name}");
    let settings = evidence("TCP 443, TCP 80", "Load balancer settings", &place);
    all.edges.push(edge(front.clone(), service(&place), EdgeKind::Calls, settings));
    let same = Evidence { over: None, ..evidence("", "Same address", DOOR_ADDRESS) };
    all.edges.push(edge(gate, front, EdgeKind::Uses, same));

    let workload = |place: &str| {
        let is_stateful = STATEFUL_SETS.iter().any(|(namespace, name, ..)| place == format!("{namespace}/{name}"));
        format!("apps/{}/{place}", if is_stateful { "StatefulSet" } else { "Deployment" })
    };
    all.clues = POLICIES
        .iter()
        .map(|(from, to, over, policy)| {
            edge(workload(from), workload(to), EdgeKind::Calls, evidence(over, "Network policy", policy))
        })
        .collect();
    all
}

/// Loads the cluster in place of whatever invented data is there.
pub async fn load(store: &Store) -> anyhow::Result<()> {
    empty(store).await?;
    let nobody = Actor(None);
    let start = now() - Duration::minutes(2);
    let mut rules = Vec::new();
    for (name, pattern) in TEAMS {
        let room = name.to_lowercase();
        let (channel, link) = (format!("#{room}"), format!("https://chat.example/{room}"));
        let reach = Reach { channel: Some(&channel), link: Some(&link) };
        let team = store.create_team(name, reach, nobody, start).await?;
        let patterns = vec![pattern.to_owned()];
        rules.push(NewRule { id: None, enabled: true, field: Field::Namespace, patterns, team });
    }
    store.save_rules(&[], move |_| Ok(rules), nobody, start).await?;
    let source = store.create_source(SourceKind::Kubernetes, SHOP, None, nobody, start).await?;
    let done = store.sync(source, snapshot(), start).await?;
    println!("The shop is ready: {} assets. Open the city, and tell petak who calls whom.", done.seen);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use petak_core::sync::{Known, plan};

    use super::*;

    #[test]
    fn the_shop_is_what_a_collector_could_send() {
        let all = snapshot();
        let names: BTreeSet<_> =
            all.assets.iter().map(|asset| (&asset.asset_type, &asset.namespace, &asset.name)).collect();
        assert_eq!(names.len(), all.assets.len(), "Kubernetes never has two of a kind with the same name");
        let (clues, addresses) =
            (all.clues.len(), all.assets.iter().filter(|asset| asset.details.contains_key(ADDRESSES)).count());
        let done = plan(all, &Known::default());
        assert!(done.complete, "{:?}", done.problems);
        assert_eq!((done.clues.len(), clues, addresses), (8, 8, NODES + 16 + 2));
        assert_eq!((done.groups.len(), done.members.len()), (NODES + 16 * 2 + 3, 58 + 15));
    }
}
