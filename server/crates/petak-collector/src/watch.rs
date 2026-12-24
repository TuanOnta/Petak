//! Follows a cluster. It lists everything once, and then watches for changes. It never writes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Debug,
    hash::Hash,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

use futures_util::{StreamExt, pin_mut};
use k8s_openapi::{
    api::{
        apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet},
        batch::v1::{CronJob, Job},
        core::v1::{Namespace, Node, NodeStatus, PersistentVolumeClaim, Pod, Service},
        discovery::v1::EndpointSlice,
        networking::v1::{Ingress, NetworkPolicy},
    },
    serde::de::DeserializeOwned,
};
use kube::{
    Api, Client, Config, Resource, ResourceExt,
    config::{KubeConfigOptions, Kubeconfig},
    core::{ApiResource, DynamicObject, GroupVersionKind, PartialObjectMeta},
    runtime::{
        WatchStreamExt,
        reflector::{Lookup, Store, store::Writer},
        watcher::{self, watcher},
    },
};
use petak_core::snapshot::Snapshot;
use tokio::{sync::watch, task::JoinSet};

use crate::kubernetes::{self, Objects, forget};

#[derive(Debug, thiserror::Error)]
pub enum ClusterError {
    #[error("the kubeconfig could not be read")]
    Kubeconfig(#[from] kube::config::KubeconfigError),
    #[error("this does not run inside a cluster. Use --kubeconfig and --context")]
    NotInside(#[from] kube::config::InClusterError),
    #[error("the cluster could not be reached")]
    Client(#[from] kube::Error),
}

/// A client for one context of a kubeconfig file. The context must be named, so that petak can never
/// read whichever cluster happens to be selected.
pub async fn outside(kubeconfig: &Path, context: &str) -> Result<Client, ClusterError> {
    let options = KubeConfigOptions { context: Some(context.to_owned()), ..KubeConfigOptions::default() };
    let config = Config::from_custom_kubeconfig(Kubeconfig::read_from(kubeconfig)?, &options).await?;
    Ok(Client::try_from(config)?)
}

/// A client for the cluster that this runs in.
pub fn inside() -> Result<Client, ClusterError> {
    Ok(Client::try_from(Config::incluster()?)?)
}

const NAMESPACES: &str = "Namespaces";
const POLICIES: &str = "NetworkPolicies";
/// These only bring clues. The map is as complete without them, so a collector whose permissions are from before petak
/// read them goes on as before.
const OPTIONAL: [&str; 2] = [NAMESPACES, POLICIES];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Listing,
    Listed,
    Refused,
}

/// How far every kind is. The number goes up with every change.
#[derive(Debug)]
struct Progress {
    states: Mutex<BTreeMap<&'static str, State>>,
    changes: watch::Sender<u64>,
}

impl Progress {
    fn set(&self, kind: &'static str, state: State) {
        self.states.lock().unwrap_or_else(PoisonError::into_inner).insert(kind, state);
        self.touch();
    }

    fn touch(&self) {
        self.changes.send_modify(|number| *number += 1);
    }

    fn all(&self) -> BTreeMap<&'static str, State> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Everything petak follows in one cluster.
pub struct Cluster {
    client: Client,
    progress: Arc<Progress>,
    tasks: JoinSet<()>,
    deployments: Store<Deployment>,
    stateful_sets: Store<StatefulSet>,
    daemon_sets: Store<DaemonSet>,
    replica_sets: Store<PartialObjectMeta<ReplicaSet>>,
    cron_jobs: Store<CronJob>,
    jobs: Store<Job>,
    pods: Store<Pod>,
    services: Store<Service>,
    endpoint_slices: Store<EndpointSlice>,
    ingresses: Store<Ingress>,
    claims: Store<PersistentVolumeClaim>,
    nodes: Store<Node>,
    policies: Store<NetworkPolicy>,
    namespaces: Store<PartialObjectMeta<Namespace>>,
    /// Only when the Gateway API is installed.
    gateways: Option<Store<DynamicObject>>,
    http_routes: Option<Store<DynamicObject>>,
}

fn refused(error: &watcher::Error) -> bool {
    let status = match error {
        watcher::Error::InitialListFailed(kube::Error::Api(status))
        | watcher::Error::WatchStartFailed(kube::Error::Api(status))
        | watcher::Error::WatchFailed(kube::Error::Api(status))
        | watcher::Error::WatchError(status) => status,
        watcher::Error::InitialListFailed(_)
        | watcher::Error::WatchStartFailed(_)
        | watcher::Error::WatchFailed(_)
        | watcher::Error::NoResourceVersion => return false,
    };
    status.code == 403 || status.code == 401
}

/// Keeps a store up to date for as long as the program runs.
async fn follow<K, S>(kind: &'static str, events: S, mut writer: Writer<K>, progress: Arc<Progress>, strip: fn(&mut K))
where
    K: Lookup + Clone + 'static,
    K::DynamicType: Eq + Hash + Clone,
    S: futures_util::Stream<Item = watcher::Result<watcher::Event<K>>> + Send,
{
    let events = events.default_backoff();
    pin_mut!(events);
    while let Some(event) = events.next().await {
        match event {
            Ok(event) => {
                let listed = matches!(event, watcher::Event::InitDone);
                let news = matches!(event, watcher::Event::Apply(_) | watcher::Event::Delete(_));
                writer.apply_watcher_event(&event.modify(strip));
                if listed {
                    progress.set(kind, State::Listed);
                } else if news {
                    progress.touch();
                }
            }
            Err(error) if refused(&error) => {
                tracing::warn!(kind, "the cluster does not let petak read this");
                progress.set(kind, State::Refused);
            }
            Err(error) => {
                tracing::warn!(kind, error = &error as &dyn std::error::Error, "reading stopped, trying again")
            }
        }
    }
}

impl Cluster {
    /// Starts to list and watch every kind.
    pub async fn follow(client: Client) -> Result<Self, ClusterError> {
        let progress = Arc::new(Progress { states: Mutex::default(), changes: watch::Sender::new(0) });
        let mut tasks = JoinSet::new();
        let gateway_api = gateway_api(&client).await?;
        let gateway = |kind: &str| {
            let (version, kinds) = gateway_api.as_ref()?;
            // Only what is really installed. Waiting for the rest would hold up everything else forever.
            kinds
                .contains(kind)
                .then(|| ApiResource::from_gvk(&GroupVersionKind::gvk("gateway.networking.k8s.io", version, kind)))
        };
        let mut start = Start { client: &client, progress: &progress, tasks: &mut tasks };
        let cluster = Self {
            deployments: start.typed("Deployments", |one: &mut Deployment| {
                forget::meta(&mut one.metadata);
                forget::template(Some(&mut one.spec.template));
            }),
            stateful_sets: start.typed("StatefulSets", |one: &mut StatefulSet| {
                forget::meta(&mut one.metadata);
                forget::template(Some(&mut one.spec.template));
            }),
            daemon_sets: start.typed("DaemonSets", |one: &mut DaemonSet| {
                forget::meta(&mut one.metadata);
                forget::template(Some(&mut one.spec.template));
            }),
            replica_sets: start.names("ReplicaSets"),
            cron_jobs: start.typed("CronJobs", |one: &mut CronJob| {
                forget::meta(&mut one.metadata);
                forget::template(one.spec.job_template.spec.as_mut().map(|job| &mut job.template));
            }),
            jobs: start.typed("Jobs", |one: &mut Job| {
                forget::meta(&mut one.metadata);
                forget::template(one.spec.as_mut().map(|spec| &mut spec.template));
            }),
            pods: start.typed("Pods", |one: &mut Pod| {
                forget::meta(&mut one.metadata);
                forget::pod(one.spec.as_mut());
                forget::status(one.status.as_mut());
            }),
            services: start.typed("Services", |one: &mut Service| forget::meta(&mut one.metadata)),
            endpoint_slices: start.typed("EndpointSlices", |one: &mut EndpointSlice| forget::meta(&mut one.metadata)),
            ingresses: start.typed("Ingresses", |one: &mut Ingress| forget::meta(&mut one.metadata)),
            claims: start.typed("PersistentVolumeClaims", |one: &mut PersistentVolumeClaim| {
                forget::meta(&mut one.metadata);
            }),
            nodes: start.typed("Nodes", |one: &mut Node| {
                forget::meta(&mut one.metadata);
                let addresses = one.status.take().and_then(|status| status.addresses);
                one.status = Some(NodeStatus { addresses, ..NodeStatus::default() });
            }),
            policies: start.typed(POLICIES, |one: &mut NetworkPolicy| forget::meta(&mut one.metadata)),
            namespaces: start.names(NAMESPACES),
            gateways: gateway("Gateway").map(|kind| start.dynamic("Gateways", kind)),
            http_routes: gateway("HTTPRoute").map(|kind| start.dynamic("HTTPRoutes", kind)),
            client: client.clone(),
            progress,
            tasks,
        };
        Ok(cluster)
    }

    /// Whether the cluster still answers. While it does not, everything here is old, and only the cluster knows what
    /// has changed since then.
    pub async fn answers(&self) -> Result<(), ClusterError> {
        self.client.apiserver_version().await?;
        Ok(())
    }

    /// Waits until every kind was listed or refused once.
    pub async fn listed(&self) {
        let mut changes = self.progress.changes.subscribe();
        // The sender lives as long as `self`, so waiting cannot fail.
        let _ = changes.wait_for(|_| !self.progress.all().values().any(|state| *state == State::Listing)).await;
    }

    /// Tells when something has changed.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.progress.changes.subscribe()
    }

    pub fn is_running(&self) -> bool {
        !self.tasks.is_empty()
    }

    pub fn snapshot(&self) -> Snapshot {
        let refused: BTreeSet<&str> = self
            .progress
            .all()
            .into_iter()
            .filter(|(_, state)| *state == State::Refused)
            .map(|(kind, _)| kind)
            .collect();
        kubernetes::snapshot(&Objects {
            deployments: read(&self.deployments, "Deployments", &refused),
            stateful_sets: read(&self.stateful_sets, "StatefulSets", &refused),
            daemon_sets: read(&self.daemon_sets, "DaemonSets", &refused),
            replica_sets: read(&self.replica_sets, "ReplicaSets", &refused),
            cron_jobs: read(&self.cron_jobs, "CronJobs", &refused),
            jobs: read(&self.jobs, "Jobs", &refused),
            pods: read(&self.pods, "Pods", &refused),
            services: read(&self.services, "Services", &refused),
            endpoint_slices: read(&self.endpoint_slices, "EndpointSlices", &refused),
            ingresses: read(&self.ingresses, "Ingresses", &refused),
            claims: read(&self.claims, "PersistentVolumeClaims", &refused),
            nodes: read(&self.nodes, "Nodes", &refused),
            policies: read(&self.policies, POLICIES, &refused),
            namespaces: read(&self.namespaces, NAMESPACES, &refused),
            gateways: self.gateways.as_ref().map(|all| read(all, "Gateways", &refused)).unwrap_or_default(),
            http_routes: self.http_routes.as_ref().map(|all| read(all, "HTTPRoutes", &refused)).unwrap_or_default(),
            refused: refused.iter().filter(|kind| !OPTIONAL.contains(kind)).map(|kind| (*kind).to_owned()).collect(),
        })
    }
}

/// What was read before a permission was taken away is old, so it is not used.
fn read<K>(store: &Store<K>, kind: &str, refused: &BTreeSet<&str>) -> Vec<Arc<K>>
where
    K: Lookup + Clone + 'static,
    K::DynamicType: Eq + Hash + Clone,
{
    if refused.contains(kind) { Vec::new() } else { store.state() }
}

/// The version of the Gateway API and the kinds in it, when it is installed. A cluster can have only some of them.
async fn gateway_api(client: &Client) -> Result<Option<(String, BTreeSet<String>)>, ClusterError> {
    let groups = client.list_api_groups().await?.groups;
    let group = groups.into_iter().find(|group| group.name == "gateway.networking.k8s.io");
    let Some(version) = group.and_then(|group| group.preferred_version) else { return Ok(None) };
    let resources = client.list_api_group_resources(&version.group_version).await?.resources;
    Ok(Some((version.version, resources.into_iter().map(|resource| resource.kind).collect())))
}

struct Start<'a> {
    client: &'a Client,
    progress: &'a Arc<Progress>,
    tasks: &'a mut JoinSet<()>,
}

impl Start<'_> {
    fn spawn<K, S>(&mut self, kind: &'static str, events: S, writer: Writer<K>, strip: fn(&mut K)) -> Store<K>
    where
        K: Lookup + Clone + Send + Sync + 'static,
        K::DynamicType: Eq + Hash + Clone + Send + Sync,
        S: futures_util::Stream<Item = watcher::Result<watcher::Event<K>>> + Send + 'static,
    {
        let store = writer.as_reader();
        self.progress.set(kind, State::Listing);
        self.tasks.spawn(follow(kind, events, writer, Arc::clone(self.progress), strip));
        store
    }

    fn typed<K>(&mut self, kind: &'static str, strip: fn(&mut K)) -> Store<K>
    where
        K: Resource<DynamicType = ()> + Clone + DeserializeOwned + Debug + Send + Sync + 'static,
    {
        let events = watcher(Api::<K>::all(self.client.clone()), watcher::Config::default());
        self.spawn(kind, events, Writer::new(()), strip)
    }

    /// Reads only the names, labels, and owners, not what is inside.
    fn names<K>(&mut self, kind: &'static str) -> Store<PartialObjectMeta<K>>
    where
        K: Resource<DynamicType = ()> + Clone + DeserializeOwned + Debug + Send + Sync + 'static,
    {
        let events = watcher(Api::<PartialObjectMeta<K>>::all(self.client.clone()), watcher::Config::default());
        self.spawn(kind, events, Writer::new(()), |one| forget::meta(one.meta_mut()))
    }

    fn dynamic(&mut self, kind: &'static str, resource: ApiResource) -> Store<DynamicObject> {
        let api = Api::<DynamicObject>::all_with(self.client.clone(), &resource);
        let events = watcher(api, watcher::Config::default());
        self.spawn(kind, events, Writer::new(resource), |one| {
            one.annotations_mut().clear();
            one.managed_fields_mut().clear();
        })
    }
}
