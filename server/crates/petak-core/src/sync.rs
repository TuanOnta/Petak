//! Compares a snapshot with what is stored, and says what to change.
//!
//! Only a complete snapshot can mark something as missing. That rule lives here and nowhere else.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::{
    ids::{AssetId, EdgeId},
    snapshot::{End, Evidence, Snapshot, SnapshotAsset, SnapshotEdge},
    types::EdgeKind,
};

pub const FAR_FEWER: &str = "Far fewer assets than last time";
/// More problems than this are only counted.
const PROBLEMS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownAsset {
    pub id: AssetId,
    pub external_id: String,
    pub parent: Option<AssetId>,
    pub missing: bool,
}

/// What is stored for one source.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// Nothing was ever saved for this source.
    pub first: bool,
    /// An admin said that the next snapshot may be much smaller.
    pub accept_small: bool,
    pub assets: Vec<KnownAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetChange {
    Added { external_id: String },
    Returned { external_id: String },
    Missing { id: AssetId },
    MembersMissing { external_id: String, lost: u32, of: u32 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub complete: bool,
    pub problems: Vec<String>,
    /// Store these first, because members point to them.
    pub groups: Vec<SnapshotAsset>,
    /// Every `parent` is the `external_id` of a group.
    pub members: Vec<SnapshotAsset>,
    pub edges: Vec<SnapshotEdge>,
    /// Not seen any more since this snapshot.
    pub missing: Vec<AssetId>,
    pub added: u32,
    pub changes: Vec<AssetChange>,
}

struct Problems {
    list: Vec<String>,
    more: usize,
}

impl Problems {
    fn add(&mut self, problem: String) {
        if self.list.contains(&problem) {
            return;
        }
        if self.list.len() < PROBLEMS {
            self.list.push(problem);
        } else {
            self.more += 1;
        }
    }

    fn finish(mut self) -> Vec<String> {
        if self.more > 0 {
            self.list.push(format!("And {} more problems", self.more));
        }
        self.list
    }
}

pub fn plan(snapshot: Snapshot, known: &Known) -> Plan {
    let mut problems = Problems { list: Vec::new(), more: 0 };
    let reported = snapshot.problems.len();
    snapshot.problems.into_iter().for_each(|problem| problems.add(problem));

    let (groups, members, home) = sort_out(snapshot.assets, &mut problems);
    let edges = tidy_edges(snapshot.edges, &home, &mut problems);

    let live = known.assets.iter().filter(|asset| asset.parent.is_none() && !asset.missing).count();
    let mut complete = snapshot.complete && problems.list.len() == reported.min(PROBLEMS) && problems.more == 0;
    if complete && !known.accept_small && (groups.is_empty() || groups.len() * 2 < live) {
        complete = false;
        problems.add(FAR_FEWER.to_owned());
    }

    let before: HashMap<&str, &KnownAsset> =
        known.assets.iter().map(|asset| (asset.external_id.as_str(), asset)).collect();
    let seen: HashSet<&str> = groups.iter().chain(&members).map(|asset| asset.external_id.as_str()).collect();
    let missing: Vec<AssetId> = if complete {
        known
            .assets
            .iter()
            .filter(|asset| !asset.missing && !seen.contains(asset.external_id.as_str()))
            .map(|asset| asset.id)
            .collect()
    } else {
        Vec::new()
    };
    let added = seen.iter().filter(|id| !before.contains_key(*id)).count() as u32;
    let changes = if known.first { Vec::new() } else { changes(known, &before, &groups, &members, &missing, complete) };
    Plan { complete, problems: problems.finish(), missing, added, changes, groups, members, edges }
}

/// Splits assets into groups and members, and finds the group that every member belongs to.
fn sort_out(
    assets: Vec<SnapshotAsset>,
    problems: &mut Problems,
) -> (Vec<SnapshotAsset>, Vec<SnapshotAsset>, HashMap<String, String>) {
    let mut parents: HashMap<String, Option<String>> = HashMap::with_capacity(assets.len());
    let mut good: Vec<SnapshotAsset> = Vec::with_capacity(assets.len());
    for asset in assets {
        if let Some(problem) = asset.refusal() {
            problems.add(problem);
        } else if parents.contains_key(&asset.external_id) {
            problems.add(format!("{} is listed twice", asset.name));
        } else {
            parents.insert(asset.external_id.clone(), asset.parent.clone());
            good.push(asset);
        }
    }
    let mut home: HashMap<String, String> = HashMap::with_capacity(good.len());
    let (mut groups, mut members) = (Vec::new(), Vec::new());
    for mut asset in good {
        // There is only one level, so a member of a member belongs to the group at the top.
        let mut top = asset.external_id.as_str();
        let mut steps = 0;
        let found = loop {
            match parents.get(top) {
                Some(Some(parent)) if steps < 16 => {
                    top = parent;
                    steps += 1;
                }
                Some(None) => break true,
                Some(Some(_)) | None => break false,
            }
        };
        if !found {
            problems.add(format!("{} belongs to something that is not in this list", asset.name));
            continue;
        }
        home.insert(asset.external_id.clone(), top.to_owned());
        if steps == 0 {
            groups.push(asset);
        } else {
            asset.parent = Some(top.to_owned());
            members.push(asset);
        }
    }
    (groups, members, home)
}

/// Moves edges from members to their groups, and drops the ones that lead nowhere.
fn tidy_edges(edges: Vec<SnapshotEdge>, home: &HashMap<String, String>, problems: &mut Problems) -> Vec<SnapshotEdge> {
    let mut taken: HashSet<(End, End, EdgeKind)> = HashSet::with_capacity(edges.len());
    let mut tidy = Vec::with_capacity(edges.len());
    for edge in edges {
        let mut group_of = |end: End| match end {
            End::Here(id) => {
                let group = home.get(&id).cloned();
                if group.is_none() {
                    problems.add(format!("A connection points to {id}, which is not in this list"));
                }
                group.map(End::Here)
            }
            End::Other(id) => Some(End::Other(id)),
        };
        let Some(to) = group_of(edge.to) else { continue };
        let Some(from_group) = group_of(edge.from.clone()) else { continue };
        let from = match edge.kind {
            EdgeKind::Calls | EdgeKind::Uses => from_group.clone(),
            EdgeKind::RunsOn => edge.from,
        };
        if from_group != to && taken.insert((from.clone(), to.clone(), edge.kind)) {
            tidy.push(SnapshotEdge { from, to, kind: edge.kind, evidence: edge.evidence });
        }
    }
    tidy
}

fn changes(
    known: &Known,
    before: &HashMap<&str, &KnownAsset>,
    groups: &[SnapshotAsset],
    members: &[SnapshotAsset],
    missing: &[AssetId],
    complete: bool,
) -> Vec<AssetChange> {
    let mut had: HashMap<AssetId, u32> = HashMap::new();
    for parent in known.assets.iter().filter(|asset| !asset.missing).filter_map(|asset| asset.parent) {
        *had.entry(parent).or_default() += 1;
    }
    let mut has: HashMap<&str, u32> = HashMap::new();
    for parent in members.iter().filter_map(|asset| asset.parent.as_deref()) {
        *has.entry(parent).or_default() += 1;
    }

    let mut changes = Vec::new();
    for group in groups {
        let external_id = group.external_id.clone();
        match before.get(group.external_id.as_str()) {
            None => changes.push(AssetChange::Added { external_id }),
            Some(known) if known.missing => changes.push(AssetChange::Returned { external_id }),
            Some(known) => {
                let of = had.get(&known.id).copied().unwrap_or_default();
                let now = has.get(group.external_id.as_str()).copied().unwrap_or_default();
                // Pods are replaced all day. Only a group that is smaller than before has lost something.
                if complete && now < of {
                    changes.push(AssetChange::MembersMissing { external_id, lost: of - now, of });
                }
            }
        }
    }
    let gone: HashSet<AssetId> = missing.iter().copied().collect();
    changes.extend(
        known
            .assets
            .iter()
            .filter(|asset| asset.parent.is_none() && gone.contains(&asset.id))
            .map(|asset| AssetChange::Missing { id: asset.id }),
    );
    changes
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownEdge {
    pub id: EdgeId,
    pub from: AssetId,
    pub to: AssetId,
    pub kind: EdgeKind,
    pub missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenEdge {
    pub from: AssetId,
    pub to: AssetId,
    pub kind: EdgeKind,
    pub evidence: Evidence,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeChange {
    pub from: AssetId,
    pub to: AssetId,
    pub kind: EdgeKind,
    /// True when it is new, false when it is gone.
    pub added: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EdgePlan {
    pub seen: Vec<SeenEdge>,
    pub missing: Vec<EdgeId>,
    pub changes: Vec<EdgeChange>,
}

/// The second half of a plan, once every asset has its ID.
pub fn plan_edges(
    edges: Vec<SnapshotEdge>,
    ids: &HashMap<String, AssetId>,
    known: &Known,
    known_edges: &[KnownEdge],
    complete: bool,
) -> EdgePlan {
    let id_of = |end: End| match end {
        End::Here(id) => ids.get(&id).copied(),
        End::Other(id) => Some(id),
    };
    let seen: Vec<SeenEdge> = edges
        .into_iter()
        .filter_map(|edge| {
            Some(SeenEdge { from: id_of(edge.from)?, to: id_of(edge.to)?, kind: edge.kind, evidence: edge.evidence })
        })
        .collect();
    let now: BTreeSet<(AssetId, AssetId, EdgeKind)> = seen.iter().map(|edge| (edge.from, edge.to, edge.kind)).collect();
    let before: HashMap<(AssetId, AssetId, EdgeKind), &KnownEdge> =
        known_edges.iter().map(|edge| ((edge.from, edge.to, edge.kind), edge)).collect();
    let gone: Vec<&KnownEdge> = if complete {
        known_edges.iter().filter(|edge| !edge.missing && !now.contains(&(edge.from, edge.to, edge.kind))).collect()
    } else {
        Vec::new()
    };

    let mut changes = Vec::new();
    if !known.first {
        // A new or missing asset is news by itself. Its connections are not worth a second line.
        let old: HashSet<AssetId> = known.assets.iter().filter(|asset| !asset.missing).map(|asset| asset.id).collect();
        let here: HashSet<AssetId> = ids.values().copied().collect();
        let steady = |id: &AssetId| old.contains(id) == here.contains(id);
        let news = |kind: EdgeKind| match kind {
            EdgeKind::Calls | EdgeKind::Uses => true,
            EdgeKind::RunsOn => false,
        };
        changes.extend(
            now.iter()
                .filter(|(from, to, kind)| news(*kind) && steady(from) && steady(to))
                .filter(|key| before.get(*key).is_none_or(|edge| edge.missing))
                .map(|(from, to, kind)| EdgeChange { from: *from, to: *to, kind: *kind, added: true }),
        );
        changes.extend(
            gone.iter()
                .filter(|edge| news(edge.kind) && steady(&edge.from) && steady(&edge.to))
                .map(|edge| EdgeChange { from: edge.from, to: edge.to, kind: edge.kind, added: false }),
        );
    }
    EdgePlan { missing: gone.into_iter().map(|edge| edge.id).collect(), seen, changes }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn id(number: u128) -> AssetId {
        AssetId(Uuid::from_u128(number))
    }

    fn asset(external_id: &str, parent: Option<&str>) -> SnapshotAsset {
        SnapshotAsset {
            external_id: external_id.to_owned(),
            parent: parent.map(str::to_owned),
            asset_type: "service".to_owned(),
            name: external_id.to_owned(),
            ..SnapshotAsset::default()
        }
    }

    fn edge(from: &str, to: &str, kind: EdgeKind) -> SnapshotEdge {
        SnapshotEdge {
            from: End::Here(from.to_owned()),
            to: End::Here(to.to_owned()),
            kind,
            evidence: Evidence::default(),
        }
    }

    fn known(number: u128, external_id: &str, parent: Option<u128>, missing: bool) -> KnownAsset {
        KnownAsset { id: id(number), external_id: external_id.to_owned(), parent: parent.map(id), missing }
    }

    fn all(assets: Vec<SnapshotAsset>, edges: Vec<SnapshotEdge>) -> Snapshot {
        Snapshot { complete: true, assets, edges, problems: Vec::new() }
    }

    #[test]
    fn only_a_complete_snapshot_marks_something_missing() {
        let stored = Known { assets: vec![known(1, "a", None, false), known(2, "b", None, false)], ..Known::default() };
        let snapshot = all(vec![asset("a", None)], Vec::new());
        let done = plan(snapshot.clone(), &stored);
        assert!(done.complete);
        assert_eq!(done.missing, [id(2)]);
        assert_eq!(done.changes, [AssetChange::Missing { id: id(2) }]);

        let done = plan(Snapshot { complete: false, ..snapshot }, &stored);
        assert!(!done.complete);
        assert_eq!((done.missing, done.changes), (Vec::new(), Vec::new()));
    }

    #[test]
    fn far_fewer_assets_is_a_partial_sync_until_an_admin_accepts_it() {
        let mut stored =
            Known { assets: (1..=5).map(|n| known(n, &format!("a{n}"), None, false)).collect(), ..Known::default() };
        let small = all(vec![asset("a1", None), asset("a2", None)], Vec::new());
        let done = plan(small.clone(), &stored);
        assert!(!done.complete);
        assert_eq!(done.problems, [FAR_FEWER]);
        assert_eq!(done.missing, []);

        stored.accept_small = true;
        let done = plan(small, &stored);
        assert!(done.complete);
        assert_eq!(done.missing, [id(3), id(4), id(5)]);

        let empty = plan(all(Vec::new(), Vec::new()), &Known { first: true, ..Known::default() });
        assert!(!empty.complete);
    }

    #[test]
    fn a_bad_asset_makes_the_snapshot_partial() {
        let stored = Known { assets: vec![known(2, "b", None, false)], ..Known::default() };
        let long = SnapshotAsset { name: "x".repeat(254), ..asset("a", None) };
        let done = plan(all(vec![long, asset("c", None)], Vec::new()), &stored);
        assert!(!done.complete);
        assert_eq!((done.groups.len(), done.problems.len(), done.missing.len()), (1, 1, 0));
    }

    #[test]
    fn a_member_of_a_member_belongs_to_the_group_at_the_top() {
        let assets =
            vec![asset("pod", Some("replicaset")), asset("replicaset", Some("deployment")), asset("deployment", None)];
        let done = plan(all(assets, Vec::new()), &Known::default());
        assert_eq!(done.groups.len(), 1);
        assert!(done.members.iter().all(|member| member.parent.as_deref() == Some("deployment")));
    }

    #[test]
    fn a_loop_of_parents_is_a_problem_and_not_a_hang() {
        let done = plan(all(vec![asset("a", Some("b")), asset("b", Some("a"))], Vec::new()), &Known::default());
        assert!(!done.complete);
        assert_eq!(done.groups.len() + done.members.len(), 0);
    }

    #[test]
    fn calls_move_from_a_member_to_its_group() {
        let assets = vec![asset("web", None), asset("pod", Some("web")), asset("db", None), asset("node", None)];
        let edges = vec![
            edge("pod", "db", EdgeKind::Calls),
            edge("web", "db", EdgeKind::Calls),
            edge("pod", "web", EdgeKind::Calls),
            edge("pod", "node", EdgeKind::RunsOn),
        ];
        let done = plan(all(assets, edges), &Known::default());
        assert_eq!(done.edges, [edge("web", "db", EdgeKind::Calls), edge("pod", "node", EdgeKind::RunsOn)]);
        assert!(done.complete);
    }

    #[test]
    fn replaced_pods_are_no_news_but_a_smaller_group_is() {
        let stored = Known {
            assets: vec![
                known(1, "web", None, false),
                known(2, "p1", Some(1), false),
                known(3, "p2", Some(1), false),
                known(4, "p3", Some(1), false),
            ],
            ..Known::default()
        };
        let replaced =
            vec![asset("web", None), asset("p4", Some("web")), asset("p5", Some("web")), asset("p6", Some("web"))];
        let done = plan(all(replaced, Vec::new()), &stored);
        assert_eq!((done.changes.len(), done.missing.len()), (0, 3));

        let smaller = vec![asset("web", None), asset("p1", Some("web")), asset("p2", Some("web"))];
        let done = plan(all(smaller, Vec::new()), &stored);
        assert_eq!(done.changes, [AssetChange::MembersMissing { external_id: "web".to_owned(), lost: 1, of: 3 }]);
    }

    #[test]
    fn the_first_sync_is_not_news() {
        let done = plan(all(vec![asset("a", None)], Vec::new()), &Known { first: true, ..Known::default() });
        assert_eq!((done.added, done.changes.len()), (1, 0));
    }

    #[test]
    fn edges_that_appear_and_disappear() {
        let stored = Known { assets: vec![known(1, "a", None, false), known(2, "b", None, false)], ..Known::default() };
        let ids: HashMap<String, AssetId> =
            [("a", 1), ("b", 2), ("c", 3)].map(|(name, number)| (name.to_owned(), id(number))).into();
        let edges = vec![edge("a", "b", EdgeKind::Calls), edge("a", "c", EdgeKind::Calls)];
        let done = plan_edges(edges, &ids, &stored, &[], true);
        assert_eq!(done.seen.len(), 2);
        assert_eq!(done.changes, [EdgeChange { from: id(1), to: id(2), kind: EdgeKind::Calls, added: true }]);

        let old = [KnownEdge {
            id: EdgeId(Uuid::from_u128(7)),
            from: id(1),
            to: id(2),
            kind: EdgeKind::Calls,
            missing: false,
        }];
        assert_eq!(plan_edges(Vec::new(), &ids, &stored, &old, true).missing, [EdgeId(Uuid::from_u128(7))]);
        assert_eq!(plan_edges(Vec::new(), &ids, &stored, &old, false).missing, []);
    }
}
