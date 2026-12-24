//! Everything a collector can see at one moment.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ids::AssetId, types::EdgeKind};

pub const NAME_LIMIT: usize = 253;
pub const LABEL_LIMIT: usize = 64;
/// The detail that says how many members a group should have: a number, or [`ANY`].
pub const WANTED: &str = "wanted";
/// Members come and go here, and no number of them is wrong.
pub const ANY: &str = "any";

/// How many members a group should have, as far as its source says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wanted {
    /// The source does not say. Then whoever goes away is missed.
    #[default]
    Unknown,
    /// Such as the runs of a CronJob.
    Any,
    /// Someone, or a program that watches the load, has asked for so many.
    Exactly(u32),
}

impl Wanted {
    pub fn read(detail: Option<&str>) -> Self {
        match detail {
            None => Wanted::Unknown,
            Some(ANY) => Wanted::Any,
            Some(number) => number.parse().map_or(Wanted::Unknown, Wanted::Exactly),
        }
    }

    /// How many are missing when so many are there. `None` when that cannot be said.
    pub const fn short(self, members: u32) -> Option<u32> {
        match self {
            Wanted::Unknown => None,
            Wanted::Any => Some(0),
            Wanted::Exactly(wanted) => Some(wanted.saturating_sub(members)),
        }
    }
}

/// A label that everything gets from its namespace starts with this: `namespace/team`.
pub const NAMESPACE_LABEL: &str = "namespace/";
/// Kubernetes allows 253 characters, a slash, and 63 more in a label key.
pub const LABEL_KEY_LIMIT: usize = 317;
const ID_LIMIT: usize = 1024;
/// The detail that holds the host names and IP addresses of an asset.
pub const ADDRESSES: &str = "addresses";
/// Nobody reads more than this about one asset.
const MOST_ADDRESSES: usize = 20;
const DETAIL_LIMIT: usize = 16;
/// Enough for every address with its comma.
const DETAIL_VALUE_LIMIT: usize = MOST_ADDRESSES * (NAME_LIMIT + 2);
/// A sentence for people. Longer ones are cut.
const SENTENCE: usize = 300;

/// A text from outside that people read, without what cannot be stored or shown.
pub fn sentence(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_control()).take(SENTENCE).collect()
}

/// Host names and IP addresses as one detail: "10.0.3.17, shop.example". Anything else is left out.
pub fn addresses<'a>(all: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let is_address = |text: &str| {
        text.contains(['.', ':'])
            && text.chars().count() <= NAME_LIMIT
            && text.chars().any(char::is_alphanumeric)
            && text.chars().all(|letter| letter.is_alphanumeric() || ".:-_*".contains(letter))
    };
    let mut found: Vec<String> = Vec::new();
    for address in all {
        let address = address.trim().trim_end_matches('.').to_lowercase();
        if found.len() < MOST_ADDRESSES && is_address(&address) && !found.contains(&address) {
            found.push(address);
        }
    }
    (!found.is_empty()).then(|| found.join(", "))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    /// False when the collector could not read something. Then nothing is marked missing.
    pub complete: bool,
    pub assets: Vec<SnapshotAsset>,
    pub edges: Vec<SnapshotEdge>,
    /// Connections that the source allows, such as by a network policy. Nobody has seen them, so they are no edges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clues: Vec<SnapshotEdge>,
    /// What could not be read, in plain words.
    #[serde(default)]
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotAsset {
    /// Stays the same between syncs.
    pub external_id: String,
    /// The `external_id` of the group this is a member of. Groups have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// An ID from the icon list, or what the source calls it.
    #[serde(rename = "type")]
    pub asset_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// A few plain facts. Never a secret value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, String>,
    /// The team that the source itself names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

/// One end of an edge.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum End {
    /// An asset in this snapshot, by its `external_id`.
    Here(String),
    /// An asset from another source. Only a CSV import can name one.
    Other(AssetId),
    /// Whatever has this host name or IP address, in any source. It counts only when petak knows exactly one.
    At(String),
}

/// `from` needs `to`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotEdge {
    pub from: End,
    pub to: End,
    pub kind: EdgeKind,
    #[serde(default)]
    pub evidence: Evidence,
}

/// How we know about an edge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// Such as "HTTP 80".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
    /// Such as "Ingress rule".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_in: Option<String>,
    /// Such as "payments/ing-checkout".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
}

impl Evidence {
    /// The same in a length that fits next to a line.
    #[must_use]
    pub fn tidied(self) -> Self {
        let tidy = |text: Option<String>| text.map(|text| sentence(&text)).filter(|text| !text.trim().is_empty());
        Self { over: tidy(self.over), found_in: tidy(self.found_in), object: tidy(self.object) }
    }
}

impl SnapshotAsset {
    /// Why this asset cannot be stored, in plain words.
    pub fn refusal(&self) -> Option<String> {
        let long = |text: &str, limit: usize| text.chars().count() > limit;
        let shown: String = self.name.chars().take(60).collect();
        if self.name.trim().is_empty() {
            Some("An asset has no name".to_owned())
        } else if long(&self.name, NAME_LIMIT) {
            Some(format!("The name \"{shown}…\" is longer than {NAME_LIMIT} characters"))
        } else if self.external_id.is_empty() || long(&self.external_id, ID_LIMIT) {
            Some(format!("{shown} has no usable ID"))
        } else if self.namespace.as_deref().is_some_and(|namespace| long(namespace, NAME_LIMIT))
            || long(&self.asset_type, NAME_LIMIT)
        {
            Some(format!("{shown} has a type or namespace longer than {NAME_LIMIT} characters"))
        } else if self.labels.len() > LABEL_LIMIT {
            Some(format!("{shown} has more than {LABEL_LIMIT} labels"))
        } else if self.labels.iter().any(|(key, value)| long(key, LABEL_KEY_LIMIT) || long(value, NAME_LIMIT)) {
            Some(format!("{shown} has a label that is too long"))
        } else if self.details.len() > DETAIL_LIMIT
            || self.details.iter().any(|(key, value)| long(key, NAME_LIMIT) || long(value, DETAIL_VALUE_LIMIT))
        {
            Some(format!("{shown} has details that are too long"))
        } else if self.texts().any(|text| text.contains('\0')) {
            Some("An asset has a name or a label that cannot be stored".to_owned())
        } else {
            None
        }
    }

    fn texts(&self) -> impl Iterator<Item = &String> {
        [&self.name, &self.external_id, &self.asset_type]
            .into_iter()
            .chain(&self.namespace)
            .chain(self.labels.iter().flat_map(|(key, value)| [key, value]))
            .chain(self.details.iter().flat_map(|(key, value)| [key, value]))
    }
}
