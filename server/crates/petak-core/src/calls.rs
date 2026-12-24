//! No source can see what software calls. This says for which software nobody knows it, and what it may be. A person
//! decides, and until then nothing of this is a connection.

use std::collections::HashMap;

use crate::{
    graph::{Graph, Group, Ix},
    ids::SourceId,
    text,
    types::{AssetType, EdgeKind, Shape, Technology},
};

/// More than this for one asset is no help any more.
const CLUES: usize = 3;
/// In a larger namespace, being the only one of its kind says nothing about who uses it.
const SMALL: usize = 12;

/// Something that software may call, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallClue {
    pub to: Ix,
    /// The clue, as a person would say it.
    pub reason: String,
}

/// Whether others put their data or their messages here. A database is called, and calls nobody worth asking for.
fn is_store(group: &Group) -> bool {
    let is_broker = |technology| {
        matches!(
            technology,
            Technology::Kafka
                | Technology::Rabbitmq
                | Technology::Nats
                | Technology::Pulsar
                | Technology::Activemq
                | Technology::IbmMq
                | Technology::Mosquitto
        )
    };
    if group.technology.is_some_and(|technology| technology.group() == "data" || is_broker(technology)) {
        return true;
    }
    // A volume claim looks like a store on the map, but nobody calls it.
    let kind = match &group.asset_type {
        AssetType::Known(known) => known.kubernetes_kind(),
        AssetType::Unknown { .. } => None,
    };
    kind.is_none() && matches!(group.asset_type.shape(), Shape::Db | Shape::Cache | Shape::Queue)
}

/// Whether petak should know what this group calls.
fn is_software(group: &Group) -> bool {
    group.asset_type.is_workload() && !is_store(group)
}

impl Graph {
    /// Whether this is software, and neither a source nor a person has said what it calls.
    pub fn calls_unknown(&self, ix: Ix) -> bool {
        self.group(ix).is_some_and(|group| is_software(group) && !group.calls_known)
            && !self.needs(ix).flat_map(|link| &link.edges).any(|edge| edge.kind == EdgeKind::Calls)
    }

    /// The software of which nobody has said what it calls.
    pub fn undescribed(&self) -> impl Iterator<Item = Ix> {
        self.software().filter(|ix| self.calls_unknown(*ix))
    }

    /// What callers of this group talk to: the Service in front of it, or the group itself. A database often has a second
    /// Service that is only for its own members. The name of that one is longer.
    pub fn door(&self, ix: Ix) -> Ix {
        let is_service = |ix: &Ix| {
            self.group(*ix).is_some_and(|group| match &group.asset_type {
                AssetType::Known(known) => known.kubernetes_kind() == Some("Service"),
                AssetType::Unknown { .. } => false,
            })
        };
        let length = |ix: &Ix| self.group(*ix).map_or(usize::MAX, |group| group.name.len());
        self.backward(ix).filter(is_service).min_by_key(|ix| (length(ix), *ix)).unwrap_or(ix)
    }

    /// All software that is not missing.
    pub fn software(&self) -> impl Iterator<Item = Ix> {
        self.groups().filter(|(_, group)| !group.is_missing() && is_software(group)).map(|(ix, _)| ix)
    }
}

struct DataStore {
    group: Ix,
    door: Ix,
    words: Vec<String>,
    /// What people call it, such as "PostgreSQL" or "database".
    kind: String,
}

/// A namespace of one cluster. Another cluster can have the same one, and the software there has its own data stores.
type Place<'g> = (SourceId, &'g str);

/// Finds data stores that software may call, by where they are and what they are called.
pub struct CallSuggester<'g> {
    graph: &'g Graph,
    stores: HashMap<Place<'g>, Vec<DataStore>>,
    /// The names of all software, as words.
    software: HashMap<Place<'g>, Vec<Vec<String>>>,
}

/// Whether a name holds another one and says more: `checkout-postgresql` is named after `checkout`.
fn is_named_after(name: &[String], other: &[String]) -> bool {
    !other.is_empty() && name.len() > other.len() && name.windows(other.len()).any(|part| part == other)
}

impl<'g> CallSuggester<'g> {
    pub fn new(graph: &'g Graph) -> Self {
        let mut suggester = Self { graph, stores: HashMap::new(), software: HashMap::new() };
        for (ix, group) in graph.groups().filter(|(_, group)| !group.is_missing()) {
            let Some(place) = group.namespace.as_deref().map(|namespace| (group.source, namespace)) else { continue };
            if is_store(group) {
                let store = DataStore {
                    group: ix,
                    door: graph.door(ix),
                    words: text::search_words(&group.name),
                    kind: group.technology.map_or_else(
                        || text::inside_sentence(group.asset_type.name()),
                        |technology| technology.name().to_owned(),
                    ),
                };
                suggester.stores.entry(place).or_default().push(store);
            } else if is_software(group) {
                suggester.software.entry(place).or_default().push(text::search_words(&group.name));
            }
        }
        suggester
    }

    /// At most three, the best first.
    pub fn suggest(&self, ix: Ix) -> Vec<CallClue> {
        let Some(group) = self.graph.group(ix) else { return Vec::new() };
        let Some(namespace) = group.namespace.as_deref() else { return Vec::new() };
        let place = (group.source, namespace);
        let stores = self.stores.get(&place).map(Vec::as_slice).unwrap_or_default();
        let software = self.software.get(&place).map(Vec::as_slice).unwrap_or_default();
        let own = text::search_words(&group.name);
        let mut clues: Vec<CallClue> = Vec::new();
        let mut add = |store: &DataStore, reason: String| {
            if store.group != ix && !clues.iter().any(|clue| clue.to == store.door) && clues.len() < CLUES {
                clues.push(CallClue { to: store.door, reason });
            }
        };
        for store in stores {
            if is_named_after(&store.words, &own) {
                add(store, format!("Named after {}", group.name));
            }
        }
        if software.len() <= SMALL {
            for store in stores {
                let is_only = stores.iter().filter(|other| other.kind == store.kind).count() == 1;
                // One that is named after other software belongs to that.
                if is_only && !software.iter().any(|name| is_named_after(&store.words, name)) {
                    add(store, format!("The only {} in {namespace}", store.kind));
                }
            }
        }
        clues
    }
}
