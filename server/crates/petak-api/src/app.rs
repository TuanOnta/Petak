//! What every request can use: the store, and the copy of the graph in memory.

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use arc_swap::ArcSwap;
use petak_core::{
    graph::{Graph, Group, Ix},
    ids::AssetId,
    impact::Holds,
    text,
};
use petak_store::{Pulse, Store, StoreError};
use time::OffsetDateTime;
use tokio::sync::Mutex;

use crate::dto::NO_OWNER;

/// How often the server looks for a newer graph.
const CHECK: Duration = Duration::from_secs(2);

/// One moment of the graph. A request uses the same one from start to end.
#[derive(Debug)]
pub struct Copy {
    pub graph: Graph,
    pub pulse: Pulse,
    holds: OnceLock<Vec<Holds>>,
    texts: OnceLock<Vec<SearchText>>,
}

/// A group in the form that people search in.
#[derive(Debug)]
struct SearchText {
    name: String,
    /// The name, the type, and the team.
    all: String,
}

impl Copy {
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
            let text = |(_, group): (Ix, &Group)| {
                let team = group.team.and_then(|team| self.graph.team(team)).map_or(NO_OWNER, |team| &team.name);
                let name = text::search_form(&group.name);
                SearchText {
                    all: format!("{name} {} {}", text::search_form(group.asset_type.name()), text::search_form(team)),
                    name,
                }
            };
            self.graph.groups().map(text).collect()
        });
        texts.get(self.graph.place(ix))
    }

    /// The name of a group in the form that people search in.
    pub fn search_name(&self, ix: Ix) -> &str {
        self.text(ix).map(|text| text.name.as_str()).unwrap_or_default()
    }

    /// Whether a group fits what someone typed: every word is in its name, its type, or its team.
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
}

#[derive(Clone, Debug)]
pub struct App(Arc<Inner>);

impl App {
    pub async fn start(store: Store, settings: Settings) -> Result<Self, StoreError> {
        let copy = load(&store).await?;
        Ok(Self(Arc::new(Inner { store, settings, copy: ArcSwap::from_pointee(copy), reload: Mutex::new(()) })))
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
    let loaded = store.load_graph().await?;
    let pulse = loaded.pulse;
    // Sorting a large graph takes a while, so it must not hold up other requests.
    let graph = tokio::task::spawn_blocking(move || Graph::build(loaded.input))
        .await
        .map_err(|_| StoreError::Unreadable("a graph that could not be built".to_owned()))?;
    tracing::info!(version = pulse.version, groups = graph.len(), "the graph is loaded");
    Ok(Copy { graph, pulse, holds: OnceLock::new(), texts: OnceLock::new() })
}

pub fn now() -> OffsetDateTime {
    // PostgreSQL keeps microseconds, so a time that comes back is the same.
    let now = OffsetDateTime::now_utc();
    now.replace_microsecond(now.microsecond()).unwrap_or(now)
}
