//! Saved Kubernetes objects in, a snapshot out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use petak_collector::kubernetes::{Objects, snapshot};
use petak_core::{
    snapshot::{End, Snapshot, SnapshotAsset},
    types::EdgeKind,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const OBJECTS: &str = include_str!("objects.json");

fn of<K: DeserializeOwned>(items: &[Value], kind: &str) -> Vec<Arc<K>> {
    items
        .iter()
        .filter(|item| item["kind"] == kind)
        .map(|item| Arc::new(serde_json::from_value(item.clone()).unwrap()))
        .collect()
}

fn objects() -> Objects {
    let all: Value = serde_json::from_str(OBJECTS).unwrap();
    let items = all["items"].as_array().unwrap();
    Objects {
        deployments: of(items, "Deployment"),
        stateful_sets: of(items, "StatefulSet"),
        daemon_sets: of(items, "DaemonSet"),
        replica_sets: of(items, "ReplicaSet"),
        cron_jobs: of(items, "CronJob"),
        jobs: of(items, "Job"),
        pods: of(items, "Pod"),
        services: of(items, "Service"),
        endpoint_slices: of(items, "EndpointSlice"),
        ingresses: of(items, "Ingress"),
        gateways: of(items, "Gateway"),
        http_routes: of(items, "HTTPRoute"),
        claims: of(items, "PersistentVolumeClaim"),
        nodes: of(items, "Node"),
        policies: of(items, "NetworkPolicy"),
        namespaces: of(items, "Namespace"),
        refused: Default::default(),
    }
}

fn asset<'a>(snapshot: &'a Snapshot, id: &str) -> &'a SnapshotAsset {
    snapshot.assets.iter().find(|asset| asset.external_id == id).unwrap_or_else(|| panic!("no {id}"))
}

fn has_edge(snapshot: &Snapshot, from: &str, to: &str, kind: EdgeKind) -> bool {
    let (from, to) = (End::Here(from.to_owned()), End::Here(to.to_owned()));
    snapshot.edges.iter().any(|edge| (&edge.from, &edge.to, edge.kind) == (&from, &to, kind))
}

#[test]
fn the_whole_cluster() {
    let snapshot = snapshot(&objects());
    assert!(snapshot.complete);
    insta::assert_json_snapshot!(snapshot);
}

#[test]
fn pods_belong_to_the_top_of_their_owner_chain() {
    let snapshot = snapshot(&objects());
    let parent = |pod: &str| asset(&snapshot, &format!("core/Pod/payments/{pod}")).parent.clone().unwrap();
    assert_eq!(parent("payment-7d9f-3gv71"), "apps/Deployment/payments/payment");
    assert_eq!(parent("nightly-report-2911-x7k2p"), "batch/CronJob/payments/nightly-report");
    // We do not read Rollouts, but one still owns this pod.
    assert_eq!(parent("canary-55c-qq1"), "argoproj.io/Rollout/payments/canary");
    assert_eq!(asset(&snapshot, "argoproj.io/Rollout/payments/canary").asset_type, "Rollout");
    // These two belong to nobody, so they are groups themselves.
    assert_eq!(asset(&snapshot, "core/Pod/payments/debug-shell").parent, None);
    assert_eq!(asset(&snapshot, "core/Pod/kube-system/kube-apiserver-node-01").parent, None);
    let ids: Vec<&str> = snapshot.assets.iter().map(|asset| asset.external_id.as_str()).collect();
    for hidden in ["ReplicaSet", "payment-old", "EndpointSlice"] {
        assert!(!ids.iter().any(|id| id.contains(hidden)), "{hidden} is stored");
    }
    assert!(!ids.contains(&"batch/Job/payments/nightly-report-2911"));
    // One Job still has work to do, and the other one is over.
    assert!(ids.contains(&"batch/Job/payments/migrate-ledger"));
    assert!(!ids.contains(&"batch/Job/payments/migrate-cards"));
}

#[test]
fn the_claims_of_a_stateful_set_are_one_thing() {
    let snapshot = snapshot(&objects());
    let claim = |name: &str| asset(&snapshot, &format!("core/PersistentVolumeClaim/payments/{name}"));
    let all = "core/PersistentVolumeClaims/payments/data-pg-transactions";
    for one in ["data-pg-transactions-0", "data-pg-transactions-1"] {
        assert_eq!(claim(one).parent.as_deref(), Some(all));
    }
    assert_eq!(
        (asset(&snapshot, all).name.as_str(), claim("not-mounted").parent.as_deref()),
        ("data-pg-transactions", None)
    );
}

#[test]
fn connections() {
    let snapshot = snapshot(&objects());
    for (from, to, kind) in [
        ("networking.k8s.io/Ingress/payments/ing-checkout", "core/Service/payments/payment-api", EdgeKind::Calls),
        ("core/Service/payments/payment-api", "apps/Deployment/payments/payment", EdgeKind::Calls),
        ("core/Service/payments/everything", "apps/Deployment/payments/payment", EdgeKind::Calls),
        ("core/Service/payments/everything", "argoproj.io/Rollout/payments/canary", EdgeKind::Calls),
        ("core/LoadBalancer/payments/web-public", "core/Service/payments/web-public", EdgeKind::Calls),
        (
            "gateway.networking.k8s.io/Gateway/gateways/edge",
            "gateway.networking.k8s.io/HTTPRoute/payments/pay-route",
            EdgeKind::Calls,
        ),
        (
            "gateway.networking.k8s.io/HTTPRoute/payments/pay-route",
            "core/Service/payments/payment-api",
            EdgeKind::Calls,
        ),
        (
            "apps/StatefulSet/payments/pg-transactions",
            "core/PersistentVolumeClaim/payments/data-pg-transactions-0",
            EdgeKind::Uses,
        ),
        ("batch/CronJob/payments/nightly-report", "core/PersistentVolumeClaim/payments/not-mounted", EdgeKind::Uses),
        ("core/Pod/payments/payment-7d9f-3gv71", "core/Node/-/node-01", EdgeKind::RunsOn),
        ("core/Pod/payments/debug-shell", "core/Node/-/node-02", EdgeKind::RunsOn),
    ] {
        assert!(has_edge(&snapshot, from, to, kind), "{from} to {to}");
    }
    // Kubernetes cannot tell which application calls which, so nothing is guessed.
    let calls = |edge: &petak_core::snapshot::SnapshotEdge| {
        edge.from == End::Here("apps/Deployment/payments/payment".to_owned()) && edge.kind == EdgeKind::Calls
    };
    assert!(!snapshot.edges.iter().any(calls));
    // An edge never points to something that is not in the snapshot, unless it is an address outside of the cluster.
    let ids: Vec<&String> = snapshot.assets.iter().map(|asset| &asset.external_id).collect();
    for end in snapshot.edges.iter().flat_map(|edge| [&edge.from, &edge.to]) {
        assert!(matches!(end, End::Here(id) if ids.contains(&id)) || matches!(end, End::At(_)), "{end:?}");
    }
}

#[test]
fn nothing_private_is_kept() {
    let mut objects = objects();
    let text = serde_json::to_string(&snapshot(&objects)).unwrap();
    assert!(!text.contains("do-not-store-me"));
    // Private values are forgotten as soon as they arrive, not only when the snapshot is made.
    let mut deployment = Arc::unwrap_or_clone(objects.deployments.remove(0));
    assert!(serde_json::to_string(&deployment).unwrap().contains("do-not-store-me"));
    petak_collector::kubernetes::forget::meta(&mut deployment.metadata);
    petak_collector::kubernetes::forget::pod(deployment.spec.template.spec.as_mut());
    assert!(!serde_json::to_string(&deployment).unwrap().contains("do-not-store-me"));
}

#[test]
fn a_refused_kind_makes_the_snapshot_partial() {
    let refused = ["Ingresses".to_owned()].into();
    let snapshot = snapshot(&Objects { ingresses: Vec::new(), refused, ..objects() });
    assert!(!snapshot.complete);
    assert_eq!(snapshot.problems, ["Cannot read Ingresses in this cluster"]);
}

#[test]
fn an_unreadable_node_leaves_the_pods_alone() {
    let snapshot = snapshot(&Objects { nodes: Vec::new(), refused: ["Nodes".to_owned()].into(), ..objects() });
    assert!(!snapshot.edges.iter().any(|edge| edge.kind == EdgeKind::RunsOn));
    assert_eq!(
        asset(&snapshot, "core/Pod/payments/payment-7d9f-3gv71").parent.as_deref(),
        Some("apps/Deployment/payments/payment")
    );
}

/// A rollout makes a ReplicaSet and its pods at the same moment, and petak reads the two separately.
#[test]
fn a_pod_that_arrives_before_its_owner_is_left_out_until_then() {
    let early = snapshot(&Objects { replica_sets: Vec::new(), jobs: Vec::new(), ..objects() });
    let ids: Vec<&str> = early.assets.iter().map(|asset| asset.external_id.as_str()).collect();
    for guess in
        ["apps/ReplicaSet/", "batch/Job/", "core/Pod/payments/payment-7d9f", "core/Pod/payments/nightly-report"]
    {
        assert!(!ids.iter().any(|id| id.starts_with(guess)), "{guess} is only a guess");
    }
    // The workloads themselves are known, and so is every pod that names one directly.
    assert!(ids.contains(&"apps/Deployment/payments/payment"));
    assert!(ids.contains(&"core/Pod/payments/pg-transactions-0"));
}

#[test]
fn without_deployments_their_pods_still_find_them() {
    let refused = ["Deployments".to_owned()].into();
    let snapshot = snapshot(&Objects { deployments: Vec::new(), refused, ..objects() });
    assert!(!snapshot.complete);
    // The ReplicaSet says who owns it, so this is known and not guessed.
    let parent = asset(&snapshot, "core/Pod/payments/payment-7d9f-3gv71").parent.as_deref();
    assert_eq!(parent, Some("apps/Deployment/payments/payment"));
    assert_eq!(asset(&snapshot, "apps/Deployment/payments/payment").asset_type, "deployment");
}

#[test]
fn whoever_shares_an_address_with_a_load_balancer_relies_on_it() {
    let balancer = "core/LoadBalancer/payments/web-public";
    let relies = |objects: &Objects, id: &str| has_edge(&snapshot(objects), id, balancer, EdgeKind::Uses);
    let (ingress, gateway) =
        ("networking.k8s.io/Ingress/payments/ing-checkout", "gateway.networking.k8s.io/Gateway/gateways/edge");
    let all = objects();
    assert!(relies(&all, ingress) && relies(&all, gateway));
    // Small clusters give the addresses of their nodes to every load balancer. Then it can be any of them.
    let mut shared = objects();
    let mut other =
        shared.services.iter().find(|one| one.metadata.name.as_deref() == Some("web-public")).unwrap().as_ref().clone();
    other.metadata.name = Some("other-public".to_owned());
    shared.services.push(Arc::new(other));
    assert!(!relies(&shared, ingress) && !relies(&shared, gateway));
}

#[test]
fn services_can_lead_out_of_the_cluster() {
    let snapshot = snapshot(&objects());
    let mut out: Vec<(String, String, Option<String>)> = Vec::new();
    for edge in &snapshot.edges {
        if let (End::Here(from), End::At(address)) = (&edge.from, &edge.to) {
            out.push((from.clone(), address.clone(), edge.evidence.over.clone()));
        }
    }
    let service = |name: &str| format!("core/Service/payments/{name}");
    assert_eq!(
        out,
        [
            (service("card-network"), "api.cards.example".to_owned(), None),
            (service("selects-nothing"), "10.9.8.7".to_owned(), Some("TCP 5432".to_owned())),
        ]
    );
}

/// Many clusters switch things off at night. In the morning, the map must not be a different one.
#[test]
fn a_service_keeps_its_workload_while_that_has_no_pods() {
    let workload = |name: &str, namespace: &str, labels: Value| {
        let template = json!({ "metadata": { "labels": labels }, "spec": { "containers": [] } });
        let spec = json!({ "replicas": 0, "selector": { "matchLabels": labels }, "template": template });
        Arc::new(
            serde_json::from_value(json!({ "metadata": { "name": name, "namespace": namespace }, "spec": spec }))
                .unwrap(),
        )
    };
    let service = |name: &str, selector: Value| {
        let ports = json!([{ "port": 80, "targetPort": 8080 }, { "port": 443, "targetPort": "https" }]);
        let spec = json!({ "selector": selector, "ports": ports });
        Arc::new(
            serde_json::from_value(json!({ "metadata": { "name": name, "namespace": "shop" }, "spec": spec })).unwrap(),
        )
    };
    let snapshot = snapshot(&Objects {
        deployments: vec![
            workload("payment", "shop", json!({ "app": "payment", "tier": "back" })),
            workload("payment-worker", "shop", json!({ "app": "worker", "tier": "back" })),
            workload("payment", "staging", json!({ "app": "payment", "tier": "back" })),
        ],
        services: vec![
            service("payment", json!({ "app": "payment" })),
            service("back", json!({ "tier": "back" })),
            service("nobody", json!({ "app": "payment", "tier": "front" })),
            service("by-hand", json!({})),
        ],
        ..Objects::default()
    });
    let found: Vec<(String, Option<&str>)> = snapshot
        .edges
        .iter()
        .map(|edge| match (&edge.from, &edge.to) {
            (End::Here(from), End::Here(to)) => (format!("{from} > {to}"), edge.evidence.over.as_deref()),
            other => panic!("{other:?}"),
        })
        .collect();
    let leads = |service: &str, workload: &str| {
        (format!("core/Service/shop/{service} > apps/Deployment/shop/{workload}"), Some("TCP 8080, TCP 443"))
    };
    assert_eq!(found, [leads("back", "payment"), leads("back", "payment-worker"), leads("payment", "payment")]);
}
