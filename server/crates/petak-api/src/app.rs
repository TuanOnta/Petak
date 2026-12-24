//! What every request can use: the store, and the copy of the graph in memory.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use arc_swap::ArcSwap;
use axum::{
    extract::{FromRef, FromRequestParts},
    http::request::Parts,
};
use petak_core::{
    graph::{Graph, Group, Ix},
    ids::{AssetId, SourceId},
    impact::Holds,
    snapshot::Snapshot,
    text,
};
use petak_store::{Outcome, Pulse, Store, StoreError};
use time::OffsetDateTime;
use tokio::sync::Mutex;

use crate::{
    auth::{Turnstile, cookie},
    dto::NO_OWNER,
    error::ApiError,
};

/// How often the server looks for a newer graph.
const CHECK: Duration = Duration::from_secs(2);

/// One moment of the graph. A request uses the same one from start to end.
#[derive(Debug)]
pub struct Copy {
    pub graph: Graph,
    pub pulse: Pulse,
    holds: OnceLock<Vec<Holds>>,
    texts: OnceLock<Vec<SearchText>>,
    /// The same moment with only one cluster in it, for those that somebody looks at.
    clusters: std::sync::Mutex<HashMap<SourceId, Arc<Copy>>>,
}

/// A group in the form that people search in.
#[derive(Debug)]
struct SearchText {
    name: String,
    /// The name, the type, the team, the namespace, and the cluster when there are several.
    all: String,
}

impl Copy {
    fn new(graph: Graph, pulse: Pulse, holds: OnceLock<Vec<Holds>>) -> Self {
        Self { graph, pulse, holds, texts: OnceLock::new(), clusters: std::sync::Mutex::default() }
    }

    /// The same without the other clusters. Everything when there is no such cluster.
    fn only(self: &Arc<Self>, cluster: SourceId) -> Arc<Self> {
        if !self.graph.sources().iter().any(|source| source.is_cluster && source.id == cluster) {
            return self.clone();
        }
        let mut known = self.clusters.lock().unwrap_or_else(PoisonError::into_inner);
        let one = known
            .entry(cluster)
            .or_insert_with(|| Arc::new(Self::new(self.graph.only(cluster), self.pulse, OnceLock::new())));
        one.clone()
    }

    /// What every group holds up, in the order of the groups. Worked out once.
    pub fn holds(&self) -> &[Holds] {
        self.holds.get_or_init(|| self.graph.all_holds())
    }

    pub fn holds_of(&self, ix: Ix) -> Holds {
        self.holds().get(self.graph.place(ix)).copied().unwrap_or_default()
    }

    pub fn find(&self, id: AssetId) -> Option<Ix> {
        self.graph.find(id)
    }

    fn text(&self, ix: Ix) -> Option<&SearchText> {
        let texts = self.texts.get_or_init(|| {
            // The name of a file, such as "Servers", would only make every database in it look like a server.
            let clusters: Vec<_> = self.graph.sources().iter().filter(|source| source.is_cluster).collect();
            let text = |(_, group): (Ix, &Group)| {
                let team = group.team.and_then(|team| self.graph.team(team)).map_or(NO_OWNER, |team| &team.name);
                let name = text::search_form(&group.name);
                let place = group.namespace.as_deref().unwrap_or_default();
                let cluster = clusters.iter().find(|source| clusters.len() > 1 && source.id == group.source);
                let cluster = cluster.map(|source| &*source.name).unwrap_or_default();
                let others = [group.asset_type.name(), team, place, cluster].map(text::search_form).join(" ");
                SearchText { all: format!("{name} {others}"), name }
            };
            self.graph.groups().map(text).collect()
        });
        texts.get(self.graph.place(ix))
    }

    /// The name of a group in the form that people search in.
    pub fn search_name(&self, ix: Ix) -> &str {
        self.text(ix).map(|text| text.name.as_str()).unwrap_or_default()
    }

    /// The names of all groups in that form.
    pub fn search_names(&self) -> impl Iterator<Item = (Ix, &str)> {
        self.graph.groups().map(|(ix, _)| (ix, self.search_name(ix)))
    }

    /// Whether a group fits what someone typed: every word is in its name, its type, its team, its namespace, or its
    /// cluster.
    pub fn fits(&self, ix: Ix, words: &[String]) -> bool {
        words.is_empty() || self.text(ix).is_some_and(|text| words.iter().all(|word| text.all.contains(word.as_str())))
    }
}

/// What the server was started with.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// How people and collectors reach this server.
    pub public_url: Option<String>,
    /// The container image that the collector file uses.
    pub collector_image: String,
}

#[derive(Debug)]
struct Inner {
    store: Store,
    settings: Settings,
    copy: ArcSwap<Copy>,
    /// Only one reload at a time.
    reload: Mutex<()>,
    turnstile: Turnstile,
}

#[derive(Clone, Debug)]
pub struct App(Arc<Inner>);

impl App {
    pub async fn start(store: Store, settings: Settings) -> Result<Self, StoreError> {
        let copy = load(&store).await?;
        Ok(Self(Arc::new(Inner {
            store,
            settings,
            copy: ArcSwap::from_pointee(copy),
            reload: Mutex::new(()),
            turnstile: Turnstile::default(),
        })))
    }

    pub fn store(&self) -> &Store {
        &self.0.store
    }

    pub fn settings(&self) -> &Settings {
        &self.0.settings
    }

    pub fn copy(&self) -> Arc<Copy> {
        self.0.copy.load_full()
    }

    /// Where passwords are checked, one after the other.
    pub fn turnstile(&self) -> &Turnstile {
        &self.0.turnstile
    }

    /// Saves a snapshot and shows it. Once it has started it goes on to the end, even when whoever sent it hangs up.
    /// A sync that stops in the middle would look as if it were still running.
    pub async fn sync(&self, source: SourceId, snapshot: Snapshot) -> Result<Outcome, StoreError> {
        let app = self.clone();
        let work = tokio::spawn(async move {
            let done = app.store().sync(source, snapshot, now()).await?;
            app.refresh().await?;
            Ok(done)
        });
        work.await.map_err(|_| StoreError::Unreadable("a snapshot that stopped the sync".to_owned()))?
    }

    /// Loads the graph again when it has changed. A request that changes the graph calls this before it
    /// answers, so that the next request already sees the change.
    pub async fn refresh(&self) -> Result<(), StoreError> {
        let _one = self.0.reload.lock().await;
        let pulse = self.0.store.pulse().await?;
        if pulse == self.0.copy.load().pulse {
            return Ok(());
        }
        let copy = load(&self.0.store).await?;
        self.0.copy.store(Arc::new(copy));
        Ok(())
    }

    /// Shows one small change that has nothing to do with connections, such as another owner. Loading a large graph
    /// again for that would take a second. When anything else has changed since then, that is done anyway.
    pub async fn patch(&self, change: impl FnOnce(&Graph) -> Graph) -> Result<(), StoreError> {
        // What a group holds up depends on connections only, so it stays.
        self.show(change, |old| old.holds.get().cloned().map(OnceLock::from).unwrap_or_default()).await
    }

    /// The same for a few connections that a person adds or removes.
    pub async fn patch_connections(&self, change: impl FnOnce(&Graph) -> Graph) -> Result<(), StoreError> {
        self.show(change, |_| OnceLock::new()).await
    }

    async fn show(
        &self,
        change: impl FnOnce(&Graph) -> Graph,
        holds: impl FnOnce(&Copy) -> OnceLock<Vec<Holds>>,
    ) -> Result<(), StoreError> {
        let one = self.0.reload.lock().await;
        let pulse = self.0.store.pulse().await?;
        let old = self.copy();
        // Every change raises the version by one, so this one was the only one.
        if pulse.version == old.pulse.version + 1 && pulse.synced_at == old.pulse.synced_at {
            let (graph, holds) = (change(&old.graph), holds(&old));
            self.0.copy.store(Arc::new(Copy::new(graph, pulse, holds)));
            return Ok(());
        }
        drop(one);
        self.refresh().await
    }

    /// Follows changes that other processes make, such as an import from the command line.
    pub async fn keep_fresh(self) {
        let mut tick = tokio::time::interval(CHECK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(error) = self.refresh().await {
                tracing::warn!(error = &error as &dyn std::error::Error, "could not look for a newer graph");
            }
        }
    }
}

async fn load(store: &Store) -> Result<Copy, StoreError> {
    let start = Instant::now();
    let loaded = store.load_graph().await?;
    let pulse = loaded.pulse;
    // Sorting a large graph takes a while, so it must not hold up other requests.
    let graph = tokio::task::spawn_blocking(move || Graph::build(loaded.input))
        .await
        .map_err(|_| StoreError::Unreadable("a graph that could not be built".to_owned()))?;
    let milliseconds = start.elapsed().as_millis() as u64;
    tracing::info!(version = pulse.version, groups = graph.len(), milliseconds, "the graph is loaded");
    Ok(Copy::new(graph, pulse, OnceLock::new()))
}

/// The cookie that names the only cluster somebody wants to see. It is no secret, and it changes only what is shown.
const ONLY: &str = "petak_only";

/// The graph that somebody looks at: all of it, or only one cluster.
#[derive(Clone, Debug)]
pub struct Seen {
    pub copy: Arc<Copy>,
    /// With every cluster in it.
    pub all: Arc<Copy>,
}

impl Seen {
    /// The graph for a page about these assets. A link can lead to another cluster than the chosen one. Numbers about one
    /// asset must never leave out the cluster it is in, so then the web app goes back to all of them.
    pub fn with(&self, assets: &[AssetId]) -> Result<Arc<Copy>, ApiError> {
        let is_elsewhere = |asset: &AssetId| self.copy.find(*asset).is_none() && self.all.find(*asset).is_some();
        if assets.iter().any(is_elsewhere) {
            return Err(ApiError::conflict("other_cluster", "This is in another cluster than the one you look at."));
        }
        Ok(self.copy.clone())
    }
}

impl<S> FromRequestParts<S> for Seen
where
    App: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let all = App::from_ref(state).copy();
        let copy = match cookie(&parts.headers, ONLY).and_then(|id| id.parse::<SourceId>().ok()) {
            None => all.clone(),
            // Working this out for a large company takes a moment, and only the first time.
            Some(cluster) => {
                let all = all.clone();
                tokio::task::spawn_blocking(move || all.only(cluster)).await.map_err(|_| ApiError::broken())?
            }
        };
        Ok(Self { copy, all })
    }
}

pub fn now() -> OffsetDateTime {
    // PostgreSQL keeps microseconds, so a time that comes back is the same.
    let now = OffsetDateTime::now_utc();
    now.replace_microsecond(now.microsecond()).unwrap_or(now)
}
