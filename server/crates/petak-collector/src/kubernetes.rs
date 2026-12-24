//! Turns Kubernetes objects into assets and edges.
//!
//! Only names, labels, images, and connections are used. Environment variables, arguments,
//! annotations, and the contents of ConfigMaps never leave the cluster, and Secrets are never read.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use k8s_openapi::{
    api::{
        apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet},
        batch::v1::{CronJob, Job},
        core::v1::{Namespace, Node, PersistentVolumeClaim, Pod, PodSpec, PodTemplateSpec, Service},
        discovery::v1::EndpointSlice,
        networking::v1::{Ingress, IngressBackend, NetworkPolicy},
    },
    apimachinery::pkg::{
        apis::meta::v1::{ObjectMeta, OwnerReference},
        util::intstr::IntOrString,
    },
};
use kube::core::{DynamicObject, PartialObjectMeta};
use petak_core::{
    snapshot::{
        ADDRESSES, ANY, End, Evidence, LABEL_LIMIT, NAMESPACE_LABEL, Snapshot, SnapshotAsset, SnapshotEdge, WANTED,
        addresses,
    },
    types::{EdgeKind, KnownType},
};
use serde_json::Value;

use crate::{
    image,
    policies::{self, Place, Workload},
};

const SERVICE_NAME: &str = "kubernetes.io/service-name";
const GATEWAY_API: &str = "gateway.networking.k8s.io";
/// So many labels of a namespace are kept.
const PLACE_LABELS: usize = 12;
/// More addresses outside of a cluster than anybody writes down by hand.
const MOST_OUTSIDE: usize = 2_000;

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
    /// Only for clues about who calls whom. They are not stored.
    pub policies: Vec<Arc<NetworkPolicy>>,
    /// Only for their labels, which often say whose everything in them is. They are not stored.
    pub namespaces: Vec<Arc<PartialObjectMeta<Namespace>>>,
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

#[derive(Default)]
struct Builder {
    /// For every namespace, the labels that everything in it gets.
    places: BTreeMap<String, BTreeMap<String, String>>,
    assets: BTreeMap<String, SnapshotAsset>,
    edges: BTreeMap<(String, String, EdgeKind), Evidence>,
    /// Calls to something outside of the cluster, by its address.
    outside: BTreeMap<(String, String), Evidence>,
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
            labels: self
                .places
                .get(&key.namespace)
                .into_iter()
                .chain(&meta.labels)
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

    /// Where an asset is reached. Alerts and logs often say nothing else.
    fn reached_at<'a>(&mut self, id: &str, all: impl IntoIterator<Item = &'a str>) {
        if let (Some(asset), Some(addresses)) = (self.assets.get_mut(id), addresses(all)) {
            asset.details.insert(ADDRESSES.to_owned(), addresses);
        }
    }

    /// Calls something outside of the cluster. Whether petak knows it, only the server can tell.
    fn leads_to(&mut self, from: &str, address: &str, over: Option<String>) {
        if self.assets.contains_key(from) && self.outside.len() < MOST_OUTSIDE {
            let object = Some(address.to_owned());
            let evidence = Evidence { over, found_in: Some("Address of the Service".to_owned()), object };
            self.outside.entry((from.to_owned(), plain(address))).or_insert(evidence);
        }
    }

    /// How many pods there should be. `None` when they come and go, or when only something that petak does not read knows.
    fn wants(&mut self, id: &str, pods: Option<i32>) {
        if let Some(asset) = self.assets.get_mut(id) {
            let wanted = pods.map_or_else(|| ANY.to_owned(), |pods| pods.max(0).to_string());
            asset.details.insert(WANTED.to_owned(), wanted);
        }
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

/// Teams often put their name on a namespace and not on everything in it. So its labels go to all groups in there, as
/// `namespace/team`, and nobody takes them for labels of the groups themselves. What Kubernetes puts there says nothing.
fn labels_of_place(meta: &ObjectMeta) -> BTreeMap<String, String> {
    let is_technical = |key: &str| {
        let prefix = key.split_once('/').map_or("", |(prefix, _)| prefix);
        ["kubernetes.io", "k8s.io"]
            .iter()
            .any(|domain| prefix.strip_suffix(domain).is_some_and(|before| before.is_empty() || before.ends_with('.')))
    };
    let labels = meta.labels.iter().flatten().filter(|(key, _)| !is_technical(key)).take(PLACE_LABELS);
    labels.map(|(key, value)| (format!("{NAMESPACE_LABEL}{key}"), value.clone())).collect()
}

/// The snapshot of a cluster. It is complete when nothing was refused.
pub fn snapshot(objects: &Objects) -> Snapshot {
    let places = objects.namespaces.iter().filter_map(|place| {
        let meta = &place.metadata;
        Some((meta.name.clone()?, labels_of_place(meta)))
    });
    let mut build = Builder { places: places.collect(), ..Builder::default() };

    for node in &objects.nodes {
        let id = build.group(&Key::new("", "Node", &node.metadata), &node.metadata, None);
        let addresses = node.status.iter().flat_map(|status| status.addresses.iter().flatten());
        build.reached_at(&id, addresses.map(|address| address.address.as_str()));
    }
    claims_of_cluster(objects, &mut build);
    workloads(objects, &mut build);
    let home = pods(objects, &mut build);
    let entrances = services(objects, &home, &mut build);
    ingresses(objects, &entrances, &mut build);
    gateways(objects, &entrances, &mut build);
    let clue = |((from, to), evidence)| SnapshotEdge {
        from: End::Here(from),
        to: End::Here(to),
        kind: EdgeKind::Calls,
        evidence,
    };

    Snapshot {
        clues: policies::allowed(&objects.policies, &labelled(objects), &named(objects))
            .into_iter()
            .map(clue)
            .collect(),
        complete: objects.refused.is_empty(),
        assets: build.assets.into_values().collect(),
        edges: build
            .edges
            .into_iter()
            .map(|((from, to, kind), evidence)| (from, End::Here(to), kind, evidence))
            .chain(
                build.outside.into_iter().map(|((from, to), evidence)| (from, End::At(to), EdgeKind::Calls, evidence)),
            )
            .map(|(from, to, kind, evidence)| SnapshotEdge { from: End::Here(from), to, kind, evidence })
            .collect(),
        problems: objects.refused.iter().map(|kind| format!("Cannot read {kind} in this cluster")).collect(),
    }
}

/// A StatefulSet makes one claim for every pod, such as `data-kafka-0`. Together they are one thing, like its pods.
fn claims_of_cluster(objects: &Objects, build: &mut Builder) {
    let mut sets: HashSet<(&str, String)> = HashSet::new();
    for set in &objects.stateful_sets {
        let namespace = set.metadata.namespace.as_deref().unwrap_or_default();
        let name = set.metadata.name.as_deref().unwrap_or_default();
        let templates = set.spec.volume_claim_templates.iter().flatten();
        let names = templates.filter_map(|claim| claim.metadata.name.as_deref());
        sets.extend(names.map(|template| (namespace, format!("{template}-{name}"))));
    }
    for claim in &objects.claims {
        let key = Key::new("", "PersistentVolumeClaim", &claim.metadata);
        let set = key.name.rsplit_once('-').filter(|(_, number)| number.parse::<u32>().is_ok()).map(|(set, _)| set);
        let set = set.filter(|set| sets.contains(&(key.namespace.as_str(), (*set).to_owned())));
        let id = build.group(&key, &claim.metadata, None);
        let Some(set) = set else { continue };
        // Nothing else in the cluster has this ID, even when somebody made a claim with just this name.
        let all = Key { kind: "PersistentVolumeClaims".to_owned(), name: set.to_owned(), ..key.clone() };
        let parent = all.external_id();
        if !build.assets.contains_key(&parent) {
            build.group(&all, &claim.metadata, None);
            if let Some(group) = build.assets.get_mut(&parent) {
                KnownType::PersistentVolumeClaim.id().clone_into(&mut group.asset_type);
            }
        }
        if let Some(member) = build.assets.get_mut(&id) {
            member.parent = Some(parent);
            member.labels.clear();
        }
    }
}

fn workloads(objects: &Objects, build: &mut Builder) {
    let mut add = |group: &str, kind: &str, meta: &ObjectMeta, spec: Option<&PodSpec>, wanted: Option<i32>| {
        let key = Key::new(group, kind, meta);
        let id = build.group(&key, meta, technology(spec));
        build.wants(&id, wanted);
        for claim in claims(spec) {
            build.edge(&id, &claim_id(&key.namespace, claim), EdgeKind::Uses, None, "Volume", key.shown());
        }
    };
    for one in &objects.deployments {
        let spec = one.spec.template.spec.as_ref();
        add("apps", "Deployment", &one.metadata, spec, Some(one.spec.replicas.unwrap_or(1)));
    }
    for one in &objects.stateful_sets {
        let spec = one.spec.template.spec.as_ref();
        add("apps", "StatefulSet", &one.metadata, spec, Some(one.spec.replicas.unwrap_or(1)));
    }
    for one in &objects.daemon_sets {
        let spec = one.spec.template.spec.as_ref();
        let wanted = one.status.as_ref().map(|status| status.desired_number_scheduled);
        add("apps", "DaemonSet", &one.metadata, spec, wanted);
    }
    for one in &objects.cron_jobs {
        let job = one.spec.job_template.spec.as_ref();
        add("batch", "CronJob", &one.metadata, job.and_then(|job| job.template.spec.as_ref()), None);
    }
    for one in &objects.jobs {
        // A Job made by a CronJob is one run of it, not something of its own. One that is over does not run any more.
        if controller(&one.metadata).is_none_or(|owner| owner.kind != "CronJob") && !is_over(one) {
            let spec = one.spec.as_ref().and_then(|spec| spec.template.spec.as_ref());
            add("batch", "Job", &one.metadata, spec, None);
        }
    }
}

/// Whether a Job has done its work, or has given up.
fn is_over(job: &Job) -> bool {
    let conditions = job.status.iter().flat_map(|status| status.conditions.iter().flatten());
    conditions.into_iter().any(|one| one.status == "True" && matches!(one.type_.as_str(), "Complete" | "Failed"))
}

/// Every workload with the labels of its pods. Network policies choose pods by them.
fn labelled(objects: &Objects) -> Vec<Workload<'_>> {
    fn one<'a>(
        group: &str,
        kind: &str,
        meta: &'a ObjectMeta,
        template: Option<&'a PodTemplateSpec>,
    ) -> Option<Workload<'a>> {
        Some(Workload {
            id: Key::new(group, kind, meta).external_id(),
            namespace: meta.namespace.as_deref()?,
            labels: template?.metadata.as_ref()?.labels.as_ref()?,
        })
    }
    let deployments = objects.deployments.iter();
    let stateful_sets = objects.stateful_sets.iter();
    let daemon_sets = objects.daemon_sets.iter();
    let cron_jobs = objects.cron_jobs.iter();
    deployments
        .filter_map(|this| one("apps", "Deployment", &this.metadata, Some(&this.spec.template)))
        .chain(stateful_sets.filter_map(|this| one("apps", "StatefulSet", &this.metadata, Some(&this.spec.template))))
        .chain(daemon_sets.filter_map(|this| one("apps", "DaemonSet", &this.metadata, Some(&this.spec.template))))
        .chain(cron_jobs.filter_map(|this| {
            let job = this.spec.job_template.spec.as_ref();
            one("batch", "CronJob", &this.metadata, job.map(|job| &job.template))
        }))
        .collect()
}

/// Every namespace with its labels.
fn named(objects: &Objects) -> Vec<Place<'_>> {
    let places = objects.namespaces.iter().filter_map(|one| {
        let meta = &one.metadata;
        Some(Place { name: meta.name.as_deref()?, labels: meta.labels.as_ref()? })
    });
    places.collect()
}

/// Something in the middle of an owner chain. It says who is above it, and is only stored when nobody is.
fn is_between(key: &Key) -> bool {
    matches!((key.group.as_str(), key.kind.as_str()), ("apps", "ReplicaSet") | ("batch", "Job"))
}

/// Adds every pod to the top of its owner chain. Returns the group of every pod, by `namespace/name`.
fn pods(objects: &Objects, build: &mut Builder) -> HashMap<String, String> {
    let mut parents: HashMap<Key, Key> = HashMap::new();
    let mut read: HashSet<Key> = HashSet::new();
    let owned = objects
        .replica_sets
        .iter()
        .map(|one| ("apps", "ReplicaSet", &one.metadata))
        .chain(objects.jobs.iter().map(|one| ("batch", "Job", &one.metadata)));
    for (group, kind, meta) in owned {
        let key = Key::new(group, kind, meta);
        if let Some(owner) = controller(meta) {
            parents.insert(key.clone(), Key::owner(owner, meta.namespace.as_deref().unwrap_or_default()));
        }
        read.insert(key);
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
        if top.as_ref().is_some_and(|top| is_between(top) && !read.contains(top)) {
            // Every kind is read on its own, so a pod can arrive before the ReplicaSet that made it. Until then nobody
            // knows where it belongs. Taking the ReplicaSet for a workload would leave a building that never existed.
            continue;
        }
        let spec = pod.spec.as_ref();
        // A node starts some pods by itself. They do not belong to the node.
        let group = match top.filter(|top| top.kind != "Node") {
            Some(top) => {
                let id = top.external_id();
                if !build.assets.contains_key(&id) {
                    // Something we do not read, or were not allowed to read, still owns this pod.
                    build.group(&top, &ObjectMeta::default(), technology(spec));
                    build.wants(&id, None);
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

/// The same address is written with a dot at the end in one place, and without it in another.
fn plain(address: &str) -> String {
    address.trim_end_matches('.').to_lowercase()
}

/// Which load balancer has an outside address.
#[derive(Default)]
struct Entrances(HashMap<String, BTreeSet<String>>);

impl Entrances {
    /// An Ingress or a Gateway is reached at the address of the load balancer in front of the software that serves it.
    /// When that software fails, nobody gets in any more. Kubernetes does not say which software that is, but the same
    /// address in both places does. Small clusters give one address to several load balancers, and then nobody knows.
    fn connect<'a>(&self, id: &str, addresses: impl IntoIterator<Item = &'a str>, build: &mut Builder) {
        for address in addresses {
            if let Some(fronts) = self.0.get(&plain(address))
                && let (Some(front), 1) = (fronts.first(), fronts.len())
            {
                build.edge(id, front, EdgeKind::Uses, None, "Same address", address.to_owned());
            }
        }
    }
}

fn services(objects: &Objects, home: &HashMap<String, String>, build: &mut Builder) -> Entrances {
    let mut entrances = Entrances::default();
    for service in &objects.services {
        let key = Key::new("", "Service", &service.metadata);
        let spec = service.spec.as_ref();
        let kind = spec.and_then(|spec| spec.type_.as_deref());
        let id = build.group(&key, &service.metadata, None);
        let inside = spec.into_iter().flat_map(|spec| spec.cluster_ips.iter().flatten().chain(&spec.external_name));
        build.reached_at(&id, inside.map(String::as_str));
        if kind == Some("ExternalName")
            && let Some(asset) = build.assets.get_mut(&id)
        {
            KnownType::ExternalApi.id().clone_into(&mut asset.asset_type);
        }
        if let Some(name) = spec.and_then(|spec| spec.external_name.as_deref()) {
            build.leads_to(&id, name, None);
        }
        if kind == Some("LoadBalancer") {
            let front = Key { kind: "LoadBalancer".to_owned(), ..key.clone() };
            let front_id = build.group(&front, &service.metadata, None);
            if let Some(asset) = build.assets.get_mut(&front_id) {
                KnownType::LoadBalancer.id().clone_into(&mut asset.asset_type);
            }
            let balancer = service.status.as_ref().and_then(|status| status.load_balancer.as_ref());
            let points = balancer.into_iter().flat_map(|balancer| balancer.ingress.iter().flatten());
            let outside: Vec<&str> =
                points.flat_map(|point| point.hostname.iter().chain(&point.ip)).map(String::as_str).collect();
            for address in &outside {
                entrances.0.entry(plain(address)).or_default().insert(front_id.clone());
            }
            build.reached_at(&front_id, outside);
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
        // Without a pod behind it, somebody has written down an address by hand. Often it is an old server.
        for endpoint in slice.endpoints.iter().flatten().filter(|endpoint| endpoint.target_ref.is_none()) {
            for address in &endpoint.addresses {
                build.leads_to(&service_id(namespace, name), address, over.clone());
            }
        }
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
    asleep(objects, build);
    entrances
}

/// A workload without pods has no endpoints. The Service in front of it still belongs to it, and says so with its
/// selector. Many clusters switch things off at night, and in the morning the map must not be a different one.
fn asleep(objects: &Objects, build: &mut Builder) {
    let mut workloads: HashMap<&str, Vec<Workload<'_>>> = HashMap::new();
    for one in labelled(objects).into_iter().filter(|one| !one.id.starts_with("batch/")) {
        workloads.entry(one.namespace).or_default().push(one);
    }
    for service in &objects.services {
        let Some(spec) = &service.spec else { continue };
        let Some(selector) = spec.selector.as_ref().filter(|selector| !selector.is_empty()) else { continue };
        let key = Key::new("", "Service", &service.metadata);
        let ports = spec.ports.iter().flatten().take(3).map(|port| {
            let number = match &port.target_port {
                Some(IntOrString::Int(number)) => *number,
                Some(IntOrString::String(_)) | None => port.port,
            };
            format!("{} {number}", port.protocol.as_deref().unwrap_or("TCP"))
        });
        let ports: Vec<String> = ports.collect();
        for workload in workloads.get(key.namespace.as_str()).into_iter().flatten() {
            let is_chosen = selector.iter().all(|(label, value)| workload.labels.get(label) == Some(value));
            let known = (key.external_id(), workload.id.clone(), EdgeKind::Calls);
            if is_chosen && !build.edges.contains_key(&known) {
                let over = (!ports.is_empty()).then(|| ports.join(", "));
                build.edge(&known.0, &known.1, EdgeKind::Calls, over, "Service selector", key.shown());
            }
        }
    }
}

fn ingresses(objects: &Objects, entrances: &Entrances, build: &mut Builder) {
    for ingress in &objects.ingresses {
        let key = Key::new("networking.k8s.io", "Ingress", &ingress.metadata);
        let id = build.group(&key, &ingress.metadata, None);
        let balancer = ingress.status.as_ref().and_then(|status| status.load_balancer.as_ref());
        let points = balancer.into_iter().flat_map(|balancer| balancer.ingress.iter().flatten());
        let outside = points.flat_map(|point| point.hostname.iter().chain(&point.ip)).map(String::as_str);
        entrances.connect(&id, outside, build);
        let Some(spec) = &ingress.spec else { continue };
        build.reached_at(&id, spec.rules.iter().flatten().filter_map(|rule| rule.host.as_deref()));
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

fn gateways(objects: &Objects, entrances: &Entrances, build: &mut Builder) {
    let gateway_id = |namespace: &str, name: &str| format!("{GATEWAY_API}/Gateway/{namespace}/{name}");
    for gateway in &objects.gateways {
        let id = build.group(&Key::new(GATEWAY_API, "Gateway", &gateway.metadata), &gateway.metadata, None);
        let points = gateway.data.get("status").map(|status| list(status, "addresses")).unwrap_or_default();
        let points: Vec<&str> = points.iter().filter_map(|point| text(point, "value")).collect();
        entrances.connect(&id, points.iter().copied(), build);
        build.reached_at(&id, points);
    }
    for route in &objects.http_routes {
        let key = Key::new(GATEWAY_API, "HTTPRoute", &route.metadata);
        let id = build.group(&key, &route.metadata, None);
        let Some(spec) = route.data.get("spec") else { continue };
        build.reached_at(&id, list(spec, "hostnames").iter().filter_map(Value::as_str));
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
        api::core::v1::{Container, PodSpec, PodStatus, PodTemplateSpec, Volume},
        apimachinery::pkg::apis::meta::v1::ObjectMeta,
    };

    pub fn meta(meta: &mut ObjectMeta) {
        meta.annotations = None;
        meta.managed_fields = None;
    }

    /// Keeps the labels of the pods too.
    pub fn template(template: Option<&mut PodTemplateSpec>) {
        let Some(template) = template else { return };
        if let Some(meta) = &mut template.metadata {
            self::meta(meta);
        }
        pod(template.spec.as_mut());
    }

    /// Keeps the images, the claims, and the node. A large cluster has many thousand pods, so this also saves memory.
    pub fn pod(spec: Option<&mut PodSpec>) {
        let Some(spec) = spec else { return };
        let old = std::mem::take(spec);
        let container = |old: Container| Container { name: old.name, image: old.image, ..Container::default() };
        let claims = old.volumes.into_iter().flatten().filter(|volume| volume.persistent_volume_claim.is_some());
        let claims = claims.map(|old| Volume {
            name: old.name,
            persistent_volume_claim: old.persistent_volume_claim,
            ..Volume::default()
        });
        *spec = PodSpec {
            containers: old.containers.into_iter().map(container).collect(),
            volumes: Some(claims.collect()),
            node_name: old.node_name,
            ..PodSpec::default()
        };
    }

    /// Keeps whether it has finished.
    pub fn status(status: Option<&mut PodStatus>) {
        let Some(status) = status else { return };
        *status = PodStatus { phase: status.phase.take(), ..PodStatus::default() };
    }
}
