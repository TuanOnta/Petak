//! Saved Kubernetes objects in, a snapshot out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use petak_collector::kubernetes::{Objects, snapshot};
use petak_core::{
    snapshot::{End, Snapshot, SnapshotAsset},
    types::EdgeKind,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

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
    // An edge never points to something that is not in the snapshot.
    let ids: Vec<&String> = snapshot.assets.iter().map(|asset| &asset.external_id).collect();
    for end in snapshot.edges.iter().flat_map(|edge| [&edge.from, &edge.to]) {
        assert!(matches!(end, End::Here(id) if ids.contains(&id)), "{end:?}");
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
