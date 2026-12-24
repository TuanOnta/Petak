//! Turns Kubernetes objects into assets and edges.
//!
//! Only names, labels, images, and connections are used. Environment variables, arguments,
//! annotations, and the contents of ConfigMaps never leave the cluster, and Secrets are never read.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

use k8s_openapi::{
    api::{
        apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet},
        batch::v1::{CronJob, Job},
        core::v1::{Node, PersistentVolumeClaim, Pod, PodSpec, Service},
        discovery::v1::EndpointSlice,
        networking::v1::{Ingress, IngressBackend},
    },
    apimachinery::pkg::apis::meta::v1::{ObjectMeta, OwnerReference},
};
use kube::core::{DynamicObject, PartialObjectMeta};
use petak_core::{
    snapshot::{End, Evidence, LABEL_LIMIT, Snapshot, SnapshotAsset, SnapshotEdge},
    types::{EdgeKind, KnownType},
};
use serde_json::Value;

use crate::image;

const SERVICE_NAME: &str = "kubernetes.io/service-name";
const GATEWAY_API: &str = "gateway.networking.k8s.io";

/// Everything that was read from a cluster.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    pub deployments: Vec<Arc<Deployment>>,
    pub stateful_sets: Vec<Arc<StatefulSet>>,
    pub daemon_sets: Vec<Arc<DaemonSet>>,
    /// Only to find the Deployment behind a pod. They are not stored.
    pub replica_sets: Vec<Arc<PartialObjectMeta<ReplicaSet>>>,
    pub cron_jobs: Vec<Arc<CronJob>>,
    pub jobs: Vec<Arc<Job>>,
    pub pods: Vec<Arc<Pod>>,
    pub services: Vec<Arc<Service>>,
    /// Only to find the pods behind a Service. They are not stored.
    pub endpoint_slices: Vec<Arc<EndpointSlice>>,
    pub ingresses: Vec<Arc<Ingress>>,
    pub gateways: Vec<Arc<DynamicObject>>,
    pub http_routes: Vec<Arc<DynamicObject>>,
    pub claims: Vec<Arc<PersistentVolumeClaim>>,
    pub nodes: Vec<Arc<Node>>,
    /// The kinds that the cluster did not let us read, in the plural.
    pub refused: BTreeSet<String>,
}

/// One object, by what never changes about it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    group: String,
    kind: String,
    namespace: String,
    name: String,
}

impl Key {
    fn new(group: &str, kind: &str, meta: &ObjectMeta) -> Self {
        Self {
            group: group.to_owned(),
            kind: kind.to_owned(),
            namespace: meta.namespace.clone().unwrap_or_default(),
            name: meta.name.clone().unwrap_or_default(),
        }
    }

    fn owner(owner: &OwnerReference, namespace: &str) -> Self {
        let group = owner.api_version.split_once('/').map_or("", |(group, _)| group);
        Self {
            group: group.to_owned(),
            kind: owner.kind.clone(),
            namespace: namespace.to_owned(),
            name: owner.name.clone(),
        }
    }

    /// `apps/Deployment/payments/payment`
    fn external_id(&self) -> String {
        let or = |text: &str, empty: &str| if text.is_empty() { empty.to_owned() } else { text.to_owned() };
        format!("{}/{}/{}/{}", or(&self.group, "core"), self.kind, or(&self.namespace, "-"), self.name)
    }

    /// `payments/payment`
    fn shown(&self) -> String {
        if self.namespace.is_empty() { self.name.clone() } else { format!("{}/{}", self.namespace, self.name) }
    }
}

fn controller(meta: &ObjectMeta) -> Option<&OwnerReference> {
    let owners = meta.owner_references.as_deref()?;
    owners.iter().find(|owner| owner.controller == Some(true)).or_else(|| owners.first())
}

struct Builder {
    assets: BTreeMap<String, SnapshotAsset>,
    edges: BTreeMap<(String, String, EdgeKind), Evidence>,
}

impl Builder {
    fn group(&mut self, key: &Key, meta: &ObjectMeta, technology: Option<String>) -> String {
        let id = key.external_id();
        let type_id = KnownType::ALL.iter().find(|known| known.kubernetes_kind() == Some(key.kind.as_str()));
        let asset = SnapshotAsset {
            external_id: id.clone(),
            parent: None,
            asset_type: type_id.map_or(key.kind.as_str(), |known| known.id()).to_owned(),
            technology,
            name: key.name.clone(),
            namespace: (!key.namespace.is_empty()).then(|| key.namespace.clone()),
            labels: meta
                .labels
                .iter()
                .flatten()
                .take(LABEL_LIMIT)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            details: BTreeMap::new(),
            team: None,
        };
        self.assets.insert(id.clone(), asset);
        id
    }

    fn edge(&mut self, from: &str, to: &str, kind: EdgeKind, over: Option<String>, found_in: &str, object: String) {
        if !self.assets.contains_key(from) || !self.assets.contains_key(to) {
            // It points to something that does not exist, or that we were not allowed to read.
            return;
        }
        self.edges
            .entry((from.to_owned(), to.to_owned(), kind))
            .and_modify(|known| {
                if let (Some(known), Some(new)) = (known.over.as_mut(), over.as_ref())
                    && known != new
                    && !known.split(", ").any(|one| one == new)
                    && known.len() < 60
                {
                    known.push_str(", ");
                    known.push_str(new);
                }
            })
            .or_insert_with(|| Evidence { over, found_in: Some(found_in.to_owned()), object: Some(object) });
    }
}

fn technology(spec: Option<&PodSpec>) -> Option<String> {
    spec?
        .containers
        .iter()
        .filter_map(|container| container.image.as_deref())
        .find_map(image::technology)
        .map(|known| known.id().to_owned())
}

fn claims(spec: Option<&PodSpec>) -> impl Iterator<Item = &str> {
    spec.into_iter()
        .flat_map(|spec| spec.volumes.iter().flatten())
        .filter_map(|volume| volume.persistent_volume_claim.as_ref())
        .map(|claim| claim.claim_name.as_str())
}

fn claim_id(namespace: &str, name: &str) -> String {
    format!("core/PersistentVolumeClaim/{namespace}/{name}")
}

fn service_id(namespace: &str, name: &str) -> String {
    format!("core/Service/{namespace}/{name}")
}

/// The snapshot of a cluster. It is complete when nothing was refused.
pub fn snapshot(objects: &Objects) -> Snapshot {
    let mut build = Builder { assets: BTreeMap::new(), edges: BTreeMap::new() };

    for node in &objects.nodes {
        build.group(&Key::new("", "Node", &node.metadata), &node.metadata, None);
    }
    for claim in &objects.claims {
        build.group(&Key::new("", "PersistentVolumeClaim", &claim.metadata), &claim.metadata, None);
    }
    workloads(objects, &mut build);
    let home = pods(objects, &mut build);
    services(objects, &home, &mut build);
    ingresses(objects, &mut build);
    gateways(objects, &mut build);

    Snapshot {
        complete: objects.refused.is_empty(),
        assets: build.assets.into_values().collect(),
        edges: build
            .edges
            .into_iter()
            .map(|((from, to, kind), evidence)| SnapshotEdge {
                from: End::Here(from),
                to: End::Here(to),
                kind,
                evidence,
            })
            .collect(),
        problems: objects.refused.iter().map(|kind| format!("Cannot read {kind} in this cluster")).collect(),
    }
}

fn workloads(objects: &Objects, build: &mut Builder) {
    let mut add = |group: &str, kind: &str, meta: &ObjectMeta, spec: Option<&PodSpec>| {
        let key = Key::new(group, kind, meta);
        let id = build.group(&key, meta, technology(spec));
        for claim in claims(spec) {
            build.edge(&id, &claim_id(&key.namespace, claim), EdgeKind::Uses, None, "Volume", key.shown());
        }
    };
    for one in &objects.deployments {
        let spec = one.spec.template.spec.as_ref();
        add("apps", "Deployment", &one.metadata, spec);
    }
    for one in &objects.stateful_sets {
        let spec = one.spec.template.spec.as_ref();
        add("apps", "StatefulSet", &one.metadata, spec);
    }
    for one in &objects.daemon_sets {
        let spec = one.spec.template.spec.as_ref();
        add("apps", "DaemonSet", &one.metadata, spec);
    }
    for one in &objects.cron_jobs {
        let job = one.spec.job_template.spec.as_ref();
        add("batch", "CronJob", &one.metadata, job.and_then(|job| job.template.spec.as_ref()));
    }
    for one in &objects.jobs {
        // A Job made by a CronJob is one run of it, not something of its own.
        if controller(&one.metadata).is_none_or(|owner| owner.kind != "CronJob") {
            let spec = one.spec.as_ref().and_then(|spec| spec.template.spec.as_ref());
            add("batch", "Job", &one.metadata, spec);
        }
    }
}

/// Adds every pod to the top of its owner chain. Returns the group of every pod, by `namespace/name`.
fn pods(objects: &Objects, build: &mut Builder) -> HashMap<String, String> {
    let mut parents: HashMap<Key, Key> = HashMap::new();
    let owned = objects
        .replica_sets
        .iter()
        .map(|one| ("apps", "ReplicaSet", &one.metadata))
        .chain(objects.jobs.iter().map(|one| ("batch", "Job", &one.metadata)));
    for (group, kind, meta) in owned {
        if let Some(owner) = controller(meta) {
            parents
                .insert(Key::new(group, kind, meta), Key::owner(owner, meta.namespace.as_deref().unwrap_or_default()));
        }
    }

    let mut home = HashMap::new();
    for pod in &objects.pods {
        let phase = pod.status.as_ref().and_then(|status| status.phase.as_deref());
        if matches!(phase, Some("Succeeded" | "Failed")) {
            // It has finished, so it runs nowhere any more.
            continue;
        }
        let key = Key::new("", "Pod", &pod.metadata);
        let mut top = controller(&pod.metadata).map(|owner| Key::owner(owner, &key.namespace));
        for _ in 0..8 {
            match top.as_ref().and_then(|top| parents.get(top)) {
                Some(next) => top = Some(next.clone()),
                None => break,
            }
        }
        let spec = pod.spec.as_ref();
        // A node starts some pods by itself. They do not belong to the node.
        let group = match top.filter(|top| top.kind != "Node") {
            Some(top) => {
                let id = top.external_id();
                if !build.assets.contains_key(&id) {
                    // Something we do not read, or were not allowed to read, still owns this pod.
                    build.group(&top, &ObjectMeta::default(), technology(spec));
                }
                let member = SnapshotAsset {
                    external_id: key.external_id(),
                    parent: Some(id.clone()),
                    asset_type: KnownType::Pod.id().to_owned(),
                    name: key.name.clone(),
                    namespace: Some(key.namespace.clone()),
                    ..SnapshotAsset::default()
                };
                build.assets.insert(member.external_id.clone(), member);
                id
            }
            None => build.group(&key, &pod.metadata, technology(spec)),
        };
        // The claims of a StatefulSet are only named in its pods.
        for claim in claims(spec) {
            build.edge(&group, &claim_id(&key.namespace, claim), EdgeKind::Uses, None, "Volume", key.shown());
        }
        if let Some(node) = spec.and_then(|spec| spec.node_name.as_deref()) {
            let node = format!("core/Node/-/{node}");
            build.edge(&key.external_id(), &node, EdgeKind::RunsOn, None, "Pod", key.shown());
        }
        home.insert(key.shown(), group);
    }
    home
}

fn services(objects: &Objects, home: &HashMap<String, String>, build: &mut Builder) {
    for service in &objects.services {
        let key = Key::new("", "Service", &service.metadata);
        let spec = service.spec.as_ref();
        let kind = spec.and_then(|spec| spec.type_.as_deref());
        let id = build.group(&key, &service.metadata, None);
        if kind == Some("ExternalName")
            && let Some(asset) = build.assets.get_mut(&id)
        {
            KnownType::ExternalApi.id().clone_into(&mut asset.asset_type);
        }
        if kind == Some("LoadBalancer") {
            let front = Key { kind: "LoadBalancer".to_owned(), ..key.clone() };
            let front_id = build.group(&front, &service.metadata, None);
            if let Some(asset) = build.assets.get_mut(&front_id) {
                KnownType::LoadBalancer.id().clone_into(&mut asset.asset_type);
            }
            let ports = spec.into_iter().flat_map(|spec| spec.ports.iter().flatten());
            let ports: Vec<String> = ports
                .take(3)
                .map(|port| format!("{} {}", port.protocol.as_deref().unwrap_or("TCP"), port.port))
                .collect();
            let over = (!ports.is_empty()).then(|| ports.join(", "));
            build.edge(&front_id, &id, EdgeKind::Calls, over, "Load balancer settings", key.shown());
        }
    }
    for slice in &objects.endpoint_slices {
        let namespace = slice.metadata.namespace.as_deref().unwrap_or_default();
        let Some(name) = slice.metadata.labels.as_ref().and_then(|labels| labels.get(SERVICE_NAME)) else { continue };
        let ports: Vec<String> = slice
            .ports
            .iter()
            .flatten()
            .filter_map(|port| Some(format!("{} {}", port.protocol.as_deref().unwrap_or("TCP"), port.port?)))
            .take(3)
            .collect();
        let over = (!ports.is_empty()).then(|| ports.join(", "));
        for target in slice.endpoints.iter().flatten().filter_map(|endpoint| endpoint.target_ref.as_ref()) {
            if target.kind.as_deref() != Some("Pod") {
                continue;
            }
            let pod = format!(
                "{}/{}",
                target.namespace.as_deref().unwrap_or(namespace),
                target.name.as_deref().unwrap_or_default()
            );
            if let Some(group) = home.get(&pod) {
                let service = service_id(namespace, name);
                let shown = format!("{namespace}/{name}");
                build.edge(&service, group, EdgeKind::Calls, over.clone(), "Service selector", shown);
            }
        }
    }
}

fn ingresses(objects: &Objects, build: &mut Builder) {
    for ingress in &objects.ingresses {
        let key = Key::new("networking.k8s.io", "Ingress", &ingress.metadata);
        let id = build.group(&key, &ingress.metadata, None);
        let Some(spec) = &ingress.spec else { continue };
        let paths = spec
            .rules
            .iter()
            .flatten()
            .filter_map(|rule| rule.http.as_ref())
            .flat_map(|http| &http.paths)
            .map(|path| &path.backend);
        for backend in paths.chain(&spec.default_backend) {
            let IngressBackend { service: Some(service), .. } = backend else { continue };
            let over = service.port.as_ref().and_then(|port| match (port.number, &port.name) {
                (Some(number), _) => Some(format!("HTTP {number}")),
                (None, Some(name)) if name.eq_ignore_ascii_case("http") => Some("HTTP".to_owned()),
                (None, Some(name)) => Some(format!("HTTP {name}")),
                (None, None) => None,
            });
            build.edge(
                &id,
                &service_id(&key.namespace, &service.name),
                EdgeKind::Calls,
                over,
                "Ingress rule",
                key.shown(),
            );
        }
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

fn gateways(objects: &Objects, build: &mut Builder) {
    let gateway_id = |namespace: &str, name: &str| format!("{GATEWAY_API}/Gateway/{namespace}/{name}");
    for gateway in &objects.gateways {
        build.group(&Key::new(GATEWAY_API, "Gateway", &gateway.metadata), &gateway.metadata, None);
    }
    for route in &objects.http_routes {
        let key = Key::new(GATEWAY_API, "HTTPRoute", &route.metadata);
        let id = build.group(&key, &route.metadata, None);
        let Some(spec) = route.data.get("spec") else { continue };
        for parent in
            list(spec, "parentRefs").iter().filter(|parent| text(parent, "kind").is_none_or(|kind| kind == "Gateway"))
        {
            let namespace = text(parent, "namespace").unwrap_or(&key.namespace);
            let gateway = gateway_id(namespace, text(parent, "name").unwrap_or_default());
            build.edge(&gateway, &id, EdgeKind::Calls, None, "HTTPRoute", key.shown());
        }
        for backend in list(spec, "rules").iter().flat_map(|rule| list(rule, "backendRefs")) {
            if text(backend, "kind").is_some_and(|kind| kind != "Service") {
                continue;
            }
            let namespace = text(backend, "namespace").unwrap_or(&key.namespace);
            let service = service_id(namespace, text(backend, "name").unwrap_or_default());
            let over = backend.get("port").and_then(Value::as_u64).map(|port| format!("HTTP {port}"));
            build.edge(&id, &service, EdgeKind::Calls, over, "HTTPRoute", key.shown());
        }
    }
}

/// Forgets what we never use, as soon as it arrives.
pub mod forget {
    use k8s_openapi::{
        api::core::v1::{Container, PodSpec},
        apimachinery::pkg::apis::meta::v1::ObjectMeta,
    };

    pub fn meta(meta: &mut ObjectMeta) {
        meta.annotations = None;
        meta.managed_fields = None;
    }

    pub fn pod(spec: Option<&mut PodSpec>) {
        let Some(spec) = spec else { return };
        spec.ephemeral_containers = None;
        spec.init_containers = None;
        for container in &mut spec.containers {
            *container = Container {
                name: std::mem::take(&mut container.name),
                image: container.image.take(),
                ..Container::default()
            };
        }
    }
}
