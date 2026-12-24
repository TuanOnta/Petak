//! Network policies in, clues about who calls whom out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use petak_collector::kubernetes::{Objects, snapshot};
use petak_core::snapshot::{End, SnapshotEdge};
use serde_json::{Value, json};

fn deployment(namespace: &str, name: &str) -> Value {
    json!({
        "metadata": { "namespace": namespace, "name": name },
        "spec": {
            "selector": { "matchLabels": { "app": name } },
            "template": { "metadata": { "labels": { "app": name } }, "spec": { "containers": [] } },
        },
    })
}

fn policy(namespace: &str, name: &str, spec: Value) -> Value {
    json!({ "metadata": { "namespace": namespace, "name": name }, "spec": spec })
}

fn app(name: &str) -> Value {
    json!({ "podSelector": { "matchLabels": { "app": name } } })
}

fn objects(policies: Vec<Value>) -> Objects {
    let crowd: Vec<String> = (0..10).map(|number| format!("crowd-{number}")).collect();
    let deployments = [("shop", "checkout"), ("shop", "worker"), ("shop", "payment"), ("data", "pg")];
    let deployments = deployments.into_iter().chain(crowd.iter().map(|name| ("crowd", name.as_str())));
    Objects {
        deployments: deployments
            .map(|(namespace, name)| Arc::new(serde_json::from_value(deployment(namespace, name)).unwrap()))
            .collect(),
        policies: policies.into_iter().map(|one| Arc::new(serde_json::from_value(one).unwrap())).collect(),
        ..Objects::default()
    }
}

/// "shop/payment > data/pg TCP 5432 (data/allow-shop)"
fn clues(policies: Vec<Value>) -> Vec<String> {
    clues_of(&objects(policies))
}

fn clues_of(objects: &Objects) -> Vec<String> {
    let snapshot = snapshot(objects);
    // Nobody has seen any of this, so none of it is a connection.
    assert!(snapshot.edges.is_empty() && snapshot.complete);
    let show = |clue: &SnapshotEdge| {
        let end = |end: &End| match end {
            End::Here(id) => id.trim_start_matches("apps/Deployment/").to_owned(),
            End::Other(_) | End::At(_) => panic!("these are all in the cluster"),
        };
        assert_eq!(clue.evidence.found_in.as_deref(), Some("Network policy"));
        let over = clue.evidence.over.as_deref().unwrap_or("anything");
        format!("{} > {} {over} ({})", end(&clue.from), end(&clue.to), clue.evidence.object.as_deref().unwrap())
    };
    snapshot.clues.iter().map(show).collect()
}

#[test]
fn a_policy_names_both_ends() {
    let from_shop = json!({
        "namespaceSelector": { "matchLabels": { "kubernetes.io/metadata.name": "shop" } },
        "podSelector": { "matchExpressions": [{ "key": "app", "operator": "In", "values": ["payment", "checkout"] }] },
    });
    let database = policy(
        "data",
        "allow-shop",
        json!({
            "podSelector": { "matchLabels": { "app": "pg" } },
            "ingress": [{ "from": [from_shop], "ports": [{ "protocol": "TCP", "port": 5432 }] }],
        }),
    );
    let worker = policy(
        "shop",
        "worker-out",
        json!({
            "podSelector": { "matchLabels": { "app": "worker" } },
            "policyTypes": ["Egress"],
            "egress": [{ "to": [app("payment")], "ports": [{ "port": "http" }, { "port": 9000, "endPort": 9010 }] }],
        }),
    );
    assert_eq!(
        clues(vec![database, worker]),
        [
            "shop/checkout > data/pg TCP 5432 (data/allow-shop)",
            "shop/payment > data/pg TCP 5432 (data/allow-shop)",
            "shop/worker > shop/payment TCP http, TCP 9000 to 9010 (shop/worker-out)",
        ]
    );
}

#[test]
fn the_labels_of_namespaces_help_when_petak_may_read_them() {
    let checkout = json!({ "matchLabels": { "app": "checkout" } });
    let from = |places: Value| json!({ "namespaceSelector": places, "podSelector": checkout });
    let database = |places: Value| {
        let to = json!({ "podSelector": { "matchLabels": { "app": "pg" } }, "ingress": [{ "from": [from(places)] }] });
        let mut all = objects(vec![policy("data", "allow", to)]);
        let place = |name: &str, team: &str| {
            let labels = json!({ "kubernetes.io/metadata.name": name, "team": team });
            Arc::new(serde_json::from_value(json!({ "metadata": { "name": name, "labels": labels } })).unwrap())
        };
        all.namespaces = vec![place("shop", "shop"), place("data", "storage")];
        clues_of(&all)
    };
    let found = ["shop/checkout > data/pg anything (data/allow)"];
    assert_eq!(database(json!({ "matchLabels": { "team": "shop" } })), found);
    assert_eq!(database(json!({ "matchLabels": { "kubernetes.io/metadata.name": "shop" } })), found);
    assert_eq!(database(json!({})), found, "every namespace");
    assert!(database(json!({ "matchLabels": { "team": "storage" } })).is_empty());
}

#[test]
fn a_broad_policy_says_nothing_about_who_calls_whom() {
    let payment = json!({ "matchLabels": { "app": "payment" } });
    let ingress = |from: Value| json!({ "podSelector": payment, "ingress": [{ "from": [from] }] });
    for (name, spec) in [
        ("nothing gets in", json!({ "podSelector": {}, "policyTypes": ["Ingress"] })),
        ("everybody in the namespace", ingress(json!({ "podSelector": {} }))),
        (
            "a whole namespace",
            ingress(json!({ "namespaceSelector": { "matchLabels": { "kubernetes.io/metadata.name": "crowd" } } })),
        ),
        ("addresses", ingress(json!({ "ipBlock": { "cidr": "10.0.0.0/8" } }))),
        ("everybody", json!({ "podSelector": payment, "ingress": [{}] })),
        ("itself", ingress(app("payment"))),
        // Only the labels of the namespaces could tell, and here petak may not read those.
        (
            "namespaces with a label",
            ingress(json!({
                "namespaceSelector": { "matchLabels": { "team": "shop" } },
                "podSelector": { "matchLabels": { "app": "checkout" } },
            })),
        ),
        (
            "ten callers at once",
            ingress(json!({
                "namespaceSelector": { "matchLabels": { "kubernetes.io/metadata.name": "crowd" } },
                "podSelector": { "matchExpressions": [{ "key": "app", "operator": "Exists" }] },
            })),
        ),
        ("for all pods", json!({ "podSelector": {}, "egress": [{ "to": [app("payment")] }] })),
    ] {
        assert!(clues(vec![policy("shop", "one", spec)]).is_empty(), "{name}");
    }
}
