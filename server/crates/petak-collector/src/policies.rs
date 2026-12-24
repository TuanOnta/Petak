//! What network policies allow. People write them for a connection that they know about, so they are a good clue for who
//! calls whom. They are no proof: what is allowed may never happen.

use std::{collections::BTreeMap, sync::Arc};

use k8s_openapi::{
    api::networking::v1::{NetworkPolicy, NetworkPolicyPeer, NetworkPolicyPort},
    apimachinery::pkg::{apis::meta::v1::LabelSelector, util::intstr::IntOrString},
};
use petak_core::snapshot::Evidence;

/// A rule about more workloads than this is about a whole part of the cluster, and says nothing about who calls whom.
const MOST: usize = 8;
/// Kubernetes puts this label on every namespace. It is enough when petak may not read the others.
const NAMESPACE_NAME: &str = "kubernetes.io/metadata.name";

/// A workload, and the labels of its pods.
#[derive(Clone, Debug)]
pub struct Workload<'a> {
    pub id: String,
    pub namespace: &'a str,
    pub labels: &'a BTreeMap<String, String>,
}

/// A namespace and its labels.
#[derive(Clone, Debug)]
pub struct Place<'a> {
    pub name: &'a str,
    pub labels: &'a BTreeMap<String, String>,
}

fn selects_everything(selector: &LabelSelector) -> bool {
    selector.match_labels.as_ref().is_none_or(BTreeMap::is_empty)
        && selector.match_expressions.as_ref().is_none_or(Vec::is_empty)
}

fn selects(selector: &LabelSelector, labels: &BTreeMap<String, String>) -> bool {
    let same = selector.match_labels.iter().flatten().all(|(key, value)| labels.get(key) == Some(value));
    same && selector.match_expressions.iter().flatten().all(|rule| {
        let value = labels.get(&rule.key);
        let listed = value.is_some_and(|value| rule.values.iter().flatten().any(|one| one == value));
        match rule.operator.as_str() {
            "In" => listed,
            "NotIn" => !listed,
            "Exists" => value.is_some(),
            "DoesNotExist" => value.is_none(),
            _ => false,
        }
    })
}

/// The namespaces that a rule means. `None` when only the labels of the namespaces could tell, and nobody may read them.
fn namespaces<'a>(peer: &'a NetworkPolicyPeer, own: &'a str, places: &[Place<'a>]) -> Option<Vec<&'a str>> {
    let Some(selector) = &peer.namespace_selector else { return Some(vec![own]) };
    if !places.is_empty() {
        return Some(places.iter().filter(|place| selects(selector, place.labels)).map(|place| place.name).collect());
    }
    let labels: Vec<_> = selector.match_labels.iter().flatten().collect();
    let rules = selector.match_expressions.as_deref().unwrap_or_default();
    match (labels.as_slice(), rules) {
        ([(key, name)], []) if *key == NAMESPACE_NAME => Some(vec![name]),
        ([], [rule]) if rule.key == NAMESPACE_NAME && rule.operator == "In" => {
            Some(rule.values.iter().flatten().map(String::as_str).collect())
        }
        _ => None,
    }
}

/// The workloads that a selector means. None when it means too many of them to say anything.
fn chosen<'w>(all: &'w [Workload<'w>], namespaces: &[&str], pods: &LabelSelector) -> Vec<&'w Workload<'w>> {
    if selects_everything(pods) {
        return Vec::new();
    }
    let found: Vec<_> = all
        .iter()
        .filter(|workload| namespaces.contains(&workload.namespace) && selects(pods, workload.labels))
        .collect();
    if found.len() > MOST { Vec::new() } else { found }
}

/// "TCP 5432"
fn over(ports: Option<&Vec<NetworkPolicyPort>>) -> Option<String> {
    let shown: Vec<String> = ports?
        .iter()
        .filter_map(|port| {
            let number = match port.port.as_ref()? {
                IntOrString::Int(number) => number.to_string(),
                IntOrString::String(name) => name.clone(),
            };
            let last = port.end_port.map(|last| format!(" to {last}")).unwrap_or_default();
            Some(format!("{} {number}{last}", port.protocol.as_deref().unwrap_or("TCP")))
        })
        .take(3)
        .collect();
    (!shown.is_empty()).then(|| shown.join(", "))
}

/// Every pair of workloads of which the first is allowed to call the second.
pub fn allowed(
    policies: &[Arc<NetworkPolicy>],
    workloads: &[Workload<'_>],
    places: &[Place<'_>],
) -> BTreeMap<(String, String), Evidence> {
    let mut found = BTreeMap::new();
    for policy in policies {
        let own = policy.metadata.namespace.as_deref().unwrap_or_default();
        let Some(spec) = &policy.spec else { continue };
        let Some(subject) = spec.pod_selector.as_ref() else { continue };
        let subjects = chosen(workloads, &[own], subject);
        let object = format!("{own}/{}", policy.metadata.name.as_deref().unwrap_or_default());
        let mut add = |from: &Workload<'_>, to: &Workload<'_>, over: Option<String>| {
            if from.id != to.id {
                found.entry((from.id.clone(), to.id.clone())).or_insert_with(|| Evidence {
                    over,
                    found_in: Some("Network policy".to_owned()),
                    object: Some(object.clone()),
                });
            }
        };
        let peers = |peers: Option<&Vec<NetworkPolicyPeer>>| -> Vec<&Workload<'_>> {
            let others = peers.into_iter().flatten().filter_map(|peer| {
                let pods = peer.pod_selector.as_ref()?;
                Some(chosen(workloads, &namespaces(peer, own, places)?, pods))
            });
            others.flatten().collect()
        };
        for rule in spec.ingress.iter().flatten() {
            for caller in peers(rule.from.as_ref()) {
                subjects.iter().for_each(|subject| add(caller, subject, over(rule.ports.as_ref())));
            }
        }
        for rule in spec.egress.iter().flatten() {
            for called in peers(rule.to.as_ref()) {
                subjects.iter().for_each(|subject| add(subject, called, over(rule.ports.as_ref())));
            }
        }
    }
    found
}
