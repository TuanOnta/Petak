//! What an asset is, and how two assets are connected.

use std::fmt;

use serde::{Deserialize, Serialize};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// The eight building shapes of the city.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape {
    Net,
    Gate,
    Svc,
    Work,
    Db,
    Cache,
    Queue,
    Vm,
}

impl Shape {
    pub const fn id(self) -> &'static str {
        match self {
            Shape::Net => "net",
            Shape::Gate => "gate",
            Shape::Svc => "svc",
            Shape::Work => "work",
            Shape::Db => "db",
            Shape::Cache => "cache",
            Shape::Queue => "queue",
            Shape::Vm => "vm",
        }
    }

    /// What one member of such a group is called: "1 pod", "2 pods".
    const fn unit(self) -> (&'static str, &'static str) {
        match self {
            Shape::Net | Shape::Cache => ("node", "nodes"),
            Shape::Gate => ("replica", "replicas"),
            Shape::Svc => ("endpoint", "endpoints"),
            Shape::Work => ("pod", "pods"),
            Shape::Db => ("instance", "instances"),
            Shape::Queue => ("broker", "brokers"),
            Shape::Vm => ("server", "servers"),
        }
    }
}

/// A type we do not know is a normal value. It keeps what the source called it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AssetType {
    Known(KnownType),
    Unknown { raw: Box<str> },
}

impl AssetType {
    pub const UNKNOWN_ID: &'static str = "unknown";

    /// Reads the `type` and `raw_type` columns.
    pub fn from_columns(id: &str, raw: &str) -> Self {
        KnownType::from_id(id).map_or_else(|| AssetType::Unknown { raw: raw.into() }, AssetType::Known)
    }

    /// Reads what a person or a file wrote: an ID or a name from the icon list, in any case.
    pub fn from_text(text: &str) -> Self {
        let text = text.trim();
        let id = text.to_lowercase().replace([' ', '_'], "-");
        KnownType::from_id(&id)
            .or_else(|| KnownType::ALL.iter().copied().find(|known| known.name().eq_ignore_ascii_case(text)))
            .map_or_else(|| AssetType::Unknown { raw: text.into() }, AssetType::Known)
    }

    pub const fn id(&self) -> &'static str {
        match self {
            AssetType::Known(known) => known.id(),
            AssetType::Unknown { .. } => Self::UNKNOWN_ID,
        }
    }

    /// The label for people. An unknown type shows the name the source used.
    pub fn name(&self) -> &str {
        match self {
            AssetType::Known(known) => known.name(),
            AssetType::Unknown { raw } if raw.is_empty() => "Unknown type",
            AssetType::Unknown { raw } => raw,
        }
    }

    pub const fn shape(&self) -> Shape {
        match self {
            AssetType::Known(known) => known.shape(),
            AssetType::Unknown { .. } => Shape::Svc,
        }
    }

    /// What Kubernetes calls it, when it is something in a cluster.
    pub fn kubernetes_kind(&self) -> Option<&'static str> {
        match self {
            AssetType::Known(known) => known.kubernetes_kind(),
            AssetType::Unknown { .. } => None,
        }
    }

    /// A pod that nothing starts again, or a Job. Most of them do one thing and go away for good.
    pub const fn is_task(&self) -> bool {
        matches!(self, AssetType::Known(KnownType::Pod | KnownType::Job))
    }

    /// Its members are pods. Kubernetes cannot tell what such a group calls.
    pub fn is_workload(&self) -> bool {
        self.unit().0 == "pod"
    }

    /// What one member and several members of such a group are called.
    pub const fn unit(&self) -> (&'static str, &'static str) {
        match self {
            // The members of anything that Kubernetes runs are pods.
            AssetType::Known(
                KnownType::Deployment
                | KnownType::Statefulset
                | KnownType::Daemonset
                | KnownType::Job
                | KnownType::Cronjob,
            ) => ("pod", "pods"),
            AssetType::Known(KnownType::PersistentVolumeClaim) => ("claim", "claims"),
            AssetType::Known(known) => known.shape().unit(),
            AssetType::Unknown { .. } => ("asset", "assets"),
        }
    }
}

impl fmt::Display for AssetType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `from` needs `to`. The kind says how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    /// Sends requests to it.
    Calls,
    /// Needs it to run, such as a volume.
    Uses,
    /// Is hosted on it.
    RunsOn,
}

impl EdgeKind {
    pub const fn id(self) -> &'static str {
        match self {
            EdgeKind::Calls => "calls",
            EdgeKind::Uses => "uses",
            EdgeKind::RunsOn => "runs_on",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "calls" => Some(EdgeKind::Calls),
            "uses" => Some(EdgeKind::Uses),
            "runs_on" => Some(EdgeKind::RunsOn),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_types_by_id_and_by_name() {
        assert_eq!(AssetType::from_text("load-balancer"), AssetType::Known(KnownType::LoadBalancer));
        assert_eq!(AssetType::from_text(" Load Balancer "), AssetType::Known(KnownType::LoadBalancer));
        assert_eq!(AssetType::from_text("load_balancer").id(), "load-balancer");
    }

    #[test]
    fn keeps_the_name_of_an_unknown_type() {
        let strange = AssetType::from_text("Quantum Toaster");
        assert_eq!(strange.id(), "unknown");
        assert_eq!(strange.name(), "Quantum Toaster");
        assert_eq!(AssetType::from_columns("unknown", "Quantum Toaster"), strange);
    }

    #[test]
    fn every_icon_reads_back() {
        for known in KnownType::ALL {
            assert_eq!(KnownType::from_id(known.id()), Some(*known));
        }
        for technology in Technology::ALL {
            assert_eq!(Technology::from_id(technology.id()), Some(*technology));
        }
    }

    #[test]
    fn edge_kinds_read_back() {
        for kind in [EdgeKind::Calls, EdgeKind::Uses, EdgeKind::RunsOn] {
            assert_eq!(EdgeKind::from_id(kind.id()), Some(kind));
        }
    }
}
