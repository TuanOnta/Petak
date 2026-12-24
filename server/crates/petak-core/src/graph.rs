//! The whole graph in compact arrays. It is built once and never changes.
//!
//! Groups are sorted by name, so comparing two indexes compares two names. That keeps every
//! answer in the same order between requests without comparing text.

use std::collections::HashMap;

use time::OffsetDateTime;

use crate::{
    ids::{AssetId, EdgeId, FlowId, TeamId},
    types::{AssetType, EdgeKind, KnownType, Technology},
};

/// The place of a group in [`Graph::groups`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ix(pub(crate) u32);

/// The place of a team in [`Graph::teams`]. Teams are sorted by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TeamIx(pub(crate) u32);

/// The place of a flow in [`Graph::flows`]. Flows are sorted by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FlowIx(pub(crate) u32);

impl Ix {
    pub(crate) const fn at(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Debug)]
pub struct TeamInput {
    pub id: TeamId,
    pub name: String,
    pub channel: Option<String>,
    pub city_slot: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct FlowInput {
    pub id: FlowId,
    pub name: String,
    pub color: u8,
}

#[derive(Clone, Debug)]
pub struct GroupInput {
    pub id: AssetId,
    pub name: String,
    pub asset_type: AssetType,
    pub technology: Option<Technology>,
    pub namespace: Option<String>,
    pub team: Option<TeamId>,
    /// Members that are not missing.
    pub members: u32,
    pub missing_members: u32,
    pub missing_since: Option<OffsetDateTime>,
    /// The values of the `app` and `app.kubernetes.io/name` labels.
    pub apps: Vec<String>,
    /// The value of the `app.kubernetes.io/part-of` label.
    pub part_of: Option<String>,
}

/// An edge between two groups that is not missing.
#[derive(Clone, Debug)]
pub struct EdgeInput {
    pub id: EdgeId,
    pub from: AssetId,
    pub to: AssetId,
    pub kind: EdgeKind,
    pub flows: Vec<FlowId>,
}

/// So many members of a group run on exactly these hosts. Nearly always it is one host.
#[derive(Clone, Debug)]
pub struct HostingInput {
    pub group: AssetId,
    pub hosts: Vec<AssetId>,
    pub members: u32,
}

#[derive(Clone, Debug, Default)]
pub struct GraphInput {
    pub teams: Vec<TeamInput>,
    pub flows: Vec<FlowInput>,
    pub groups: Vec<GroupInput>,
    pub edges: Vec<EdgeInput>,
    pub hostings: Vec<HostingInput>,
}

#[derive(Clone, Debug)]
pub struct Team {
    pub id: TeamId,
    pub name: Box<str>,
    pub channel: Option<Box<str>>,
    pub city_slot: Option<u32>,
}

impl From<TeamInput> for Team {
    fn from(team: TeamInput) -> Self {
        Self { id: team.id, name: team.name.into(), channel: team.channel.map(Into::into), city_slot: team.city_slot }
    }
}

#[derive(Clone, Debug)]
pub struct Flow {
    pub id: FlowId,
    pub name: Box<str>,
    pub color: u8,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub id: AssetId,
    pub name: Box<str>,
    pub asset_type: AssetType,
    pub technology: Option<Technology>,
    pub namespace: Option<Box<str>>,
    pub team: Option<TeamIx>,
    pub members: u32,
    pub missing_members: u32,
    pub missing_since: Option<OffsetDateTime>,
    pub apps: Box<[Box<str>]>,
    pub part_of: Option<Box<str>>,
}

impl Group {
    pub const fn is_missing(&self) -> bool {
        self.missing_since.is_some()
    }

    /// How many assets this group stands for. A group without members is one asset itself.
    pub const fn assets(&self) -> u64 {
        if self.is_missing() {
            0
        } else if self.members == 0 {
            1
        } else {
            self.members as u64
        }
    }
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub id: EdgeId,
    pub kind: EdgeKind,
    pub flows: Box<[FlowIx]>,
}

/// Every edge from one group to another, taken together.
#[derive(Clone, Debug)]
pub struct Link {
    pub from: Ix,
    pub to: Ix,
    pub edges: Box<[Edge]>,
}

impl Link {
    /// Impact and routes follow this link: it has a `calls` or `uses` edge.
    pub fn carries(&self) -> bool {
        self.edges.iter().any(|edge| match edge.kind {
            EdgeKind::Calls | EdgeKind::Uses => true,
            EdgeKind::RunsOn => false,
        })
    }

    pub fn hosts(&self) -> bool {
        self.edges.iter().any(|edge| edge.kind == EdgeKind::RunsOn)
    }

    /// The flows on this link, sorted, each one once.
    pub fn flows(&self) -> Vec<FlowIx> {
        let mut flows: Vec<FlowIx> = self.edges.iter().flat_map(|edge| edge.flows.iter().copied()).collect();
        flows.sort_unstable();
        flows.dedup();
        flows
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Hosting {
    pub group: Ix,
    pub members: u32,
    hosts: Box<[Ix]>,
}

/// Lists of numbers, one list per group, in one array.
#[derive(Clone, Debug, Default)]
struct Lists {
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl Lists {
    /// `pairs` holds (list, item) and must be sorted by list.
    fn new(lists: usize, pairs: &[(u32, u32)]) -> Self {
        let mut starts = Vec::with_capacity(lists + 1);
        let mut pairs_left = pairs.iter().peekable();
        let mut items = Vec::with_capacity(pairs.len());
        for list in 0..lists {
            starts.push(items.len() as u32);
            while let Some((_, item)) = pairs_left.next_if(|(owner, _)| *owner as usize == list) {
                items.push(*item);
            }
        }
        starts.push(items.len() as u32);
        Self { starts, items }
    }

    fn get(&self, list: usize) -> &[u32] {
        match (self.starts.get(list), self.starts.get(list + 1)) {
            (Some(from), Some(to)) => self.items.get(*from as usize..*to as usize).unwrap_or_default(),
            (None, _) | (_, None) => &[],
        }
    }
}

/// The groups of every team, and last the ones without an owner.
fn owned(teams: usize, owners: impl Iterator<Item = Option<TeamIx>>) -> Lists {
    let mut pairs: Vec<(u32, u32)> =
        (0..).zip(owners).map(|(ix, team)| (team.map_or(teams as u32, |team| team.0), ix)).collect();
    pairs.sort_unstable();
    Lists::new(teams + 1, &pairs)
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    teams: Vec<Team>,
    flows: Vec<Flow>,
    groups: Vec<Group>,
    by_id: HashMap<AssetId, Ix>,
    team_by_id: HashMap<TeamId, TeamIx>,
    /// Sorted by `from`, then `to`.
    links: Vec<Link>,
    /// Whether impact and routes follow the link at the same place.
    carries: Vec<bool>,
    out: Lists,
    inc: Lists,
    hostings: Vec<Hosting>,
    /// For every host: the places in `hostings` that it carries.
    on_host: Lists,
    /// For every team, and last for no owner: its groups.
    owned: Lists,
}

impl Graph {
    pub fn build(input: GraphInput) -> Self {
        let GraphInput { mut teams, mut flows, mut groups, edges, hostings } = input;

        teams.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
        let team_by_id: HashMap<TeamId, TeamIx> =
            (0..).map(TeamIx).zip(&teams).map(|(ix, team)| (team.id, ix)).collect();
        flows.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
        let flow_by_id: HashMap<FlowId, FlowIx> =
            (0..).map(FlowIx).zip(&flows).map(|(ix, flow)| (flow.id, ix)).collect();
        groups.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
        let by_id: HashMap<AssetId, Ix> = (0..).map(Ix).zip(&groups).map(|(ix, group)| (group.id, ix)).collect();

        let links = Self::link(&by_id, &flow_by_id, edges);
        let mut out: Vec<(u32, u32)> = (0..).zip(&links).map(|(at, link)| (link.from.0, at)).collect();
        out.sort_unstable();
        // Sorted by caller, because links are sorted by caller too.
        let mut inc: Vec<(u32, u32)> = (0..).zip(&links).map(|(at, link)| (link.to.0, at)).collect();
        inc.sort_unstable();

        let hostings: Vec<Hosting> = hostings
            .into_iter()
            .filter_map(|hosting| {
                let hosts: Box<[Ix]> = hosting.hosts.iter().filter_map(|host| by_id.get(host).copied()).collect();
                let group = *by_id.get(&hosting.group)?;
                (!hosts.is_empty()).then_some(Hosting { group, members: hosting.members, hosts })
            })
            .collect();
        let mut on_host: Vec<(u32, u32)> =
            (0..).zip(&hostings).flat_map(|(at, hosting)| hosting.hosts.iter().map(move |host| (host.0, at))).collect();
        on_host.sort_unstable();
        on_host.dedup();

        let owner_of = |group: &GroupInput| group.team.and_then(|team| team_by_id.get(&team).copied());
        let owned = owned(teams.len(), groups.iter().map(owner_of));

        let size = groups.len();
        Self {
            carries: links.iter().map(Link::carries).collect(),
            out: Lists::new(size, &out),
            inc: Lists::new(size, &inc),
            on_host: Lists::new(size, &on_host),
            owned,
            groups: groups
                .into_iter()
                .map(|group| Group {
                    id: group.id,
                    name: group.name.into(),
                    asset_type: group.asset_type,
                    technology: group.technology,
                    namespace: group.namespace.map(Into::into),
                    team: group.team.and_then(|team| team_by_id.get(&team).copied()),
                    members: group.members,
                    missing_members: group.missing_members,
                    missing_since: group.missing_since,
                    apps: group.apps.into_iter().map(Into::into).collect(),
                    part_of: group.part_of.map(Into::into),
                })
                .collect(),
            teams: teams.into_iter().map(Team::from).collect(),
            flows: flows
                .into_iter()
                .map(|flow| Flow { id: flow.id, name: flow.name.into(), color: flow.color })
                .collect(),
            by_id,
            team_by_id,
            links,
            hostings,
        }
    }

    /// The same graph with other teams and other owners, to try something before it is saved.
    pub fn with_owners(&self, mut teams: Vec<TeamInput>, owner_of: impl Fn(AssetId) -> Option<TeamId>) -> Self {
        teams.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
        let team_by_id: HashMap<TeamId, TeamIx> =
            (0..).map(TeamIx).zip(&teams).map(|(ix, team)| (team.id, ix)).collect();
        let mut graph = self.clone();
        for group in &mut graph.groups {
            group.team = owner_of(group.id).and_then(|team| team_by_id.get(&team).copied());
        }
        graph.owned = owned(teams.len(), graph.groups.iter().map(|group| group.team));
        graph.team_by_id = team_by_id;
        graph.teams = teams.into_iter().map(Team::from).collect();
        graph
    }

    fn link(by_id: &HashMap<AssetId, Ix>, flow_by_id: &HashMap<FlowId, FlowIx>, edges: Vec<EdgeInput>) -> Vec<Link> {
        let mut edges: Vec<(Ix, Ix, Edge)> = edges
            .into_iter()
            .filter_map(|edge| {
                let (from, to) = (*by_id.get(&edge.from)?, *by_id.get(&edge.to)?);
                let flows = edge.flows.iter().filter_map(|flow| flow_by_id.get(flow).copied()).collect();
                (from != to).then_some((from, to, Edge { id: edge.id, kind: edge.kind, flows }))
            })
            .collect();
        edges.sort_unstable_by_key(|(from, to, edge)| (*from, *to, edge.kind, edge.id));
        let mut links: Vec<Link> = Vec::new();
        let mut edges = edges.into_iter().peekable();
        while let Some((from, to, first)) = edges.next() {
            let mut together = vec![first];
            while let Some((_, _, next)) = edges.next_if(|(a, b, _)| (*a, *b) == (from, to)) {
                together.push(next);
            }
            links.push(Link { from, to, edges: together.into() });
        }
        links
    }

    pub fn groups(&self) -> impl ExactSizeIterator<Item = (Ix, &Group)> {
        (0..self.groups.len() as u32).map(Ix).zip(&self.groups)
    }

    pub fn group(&self, ix: Ix) -> Option<&Group> {
        self.groups.get(ix.at())
    }

    /// The place of a group in the order of [`Graph::groups`].
    pub const fn place(&self, ix: Ix) -> usize {
        ix.at()
    }

    pub fn find(&self, id: AssetId) -> Option<Ix> {
        self.by_id.get(&id).copied()
    }

    pub fn teams(&self) -> impl ExactSizeIterator<Item = (TeamIx, &Team)> {
        (0..self.teams.len() as u32).map(TeamIx).zip(&self.teams)
    }

    pub fn team(&self, ix: TeamIx) -> Option<&Team> {
        self.teams.get(ix.0 as usize)
    }

    pub fn find_team(&self, id: TeamId) -> Option<TeamIx> {
        self.team_by_id.get(&id).copied()
    }

    pub fn flows(&self) -> impl ExactSizeIterator<Item = (FlowIx, &Flow)> {
        (0..self.flows.len() as u32).map(FlowIx).zip(&self.flows)
    }

    pub fn flow(&self, ix: FlowIx) -> Option<&Flow> {
        self.flows.get(ix.0 as usize)
    }

    pub fn links(&self) -> &[Link] {
        &self.links
    }

    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// The groups of a team, or with `None` the groups that have no owner. Sorted by name.
    pub fn owned_by(&self, team: Option<TeamIx>) -> impl ExactSizeIterator<Item = Ix> + Clone {
        let list = team.map_or(self.teams.len(), |team| team.0 as usize);
        self.owned.get(list).iter().copied().map(Ix)
    }

    /// What this group needs, sorted by name.
    pub fn needs(&self, ix: Ix) -> impl Iterator<Item = &Link> {
        self.out.get(ix.at()).iter().filter_map(|at| self.links.get(*at as usize))
    }

    /// What needs this group, sorted by name.
    pub fn needed_by(&self, ix: Ix) -> impl Iterator<Item = &Link> {
        self.inc.get(ix.at()).iter().filter_map(|at| self.links.get(*at as usize))
    }

    /// The groups at the other end of every link of this group. One can appear twice.
    pub fn neighbours(&self, ix: Ix) -> impl Iterator<Item = Ix> {
        self.needs(ix).map(|link| link.to).chain(self.needed_by(ix).map(|link| link.from))
    }

    /// The groups that this one calls or uses and that are not missing.
    pub(crate) fn forward(&self, ix: Ix) -> impl Iterator<Item = Ix> {
        self.follow(&self.out, ix).map(|link| link.to).filter(|to| self.is_live(*to))
    }

    /// The groups that call or use this one and that are not missing.
    pub(crate) fn backward(&self, ix: Ix) -> impl Iterator<Item = Ix> {
        self.follow(&self.inc, ix).map(|link| link.from).filter(|from| self.is_live(*from))
    }

    fn follow<'g>(&'g self, lists: &'g Lists, ix: Ix) -> impl Iterator<Item = &'g Link> {
        lists
            .get(ix.at())
            .iter()
            .filter(|at| self.carries.get(**at as usize).copied().unwrap_or_default())
            .filter_map(|at| self.links.get(*at as usize))
    }

    pub(crate) fn is_live(&self, ix: Ix) -> bool {
        self.group(ix).is_some_and(|group| !group.is_missing())
    }

    pub(crate) fn hosted_on(&self, host: Ix) -> impl Iterator<Item = (usize, &Hosting)> {
        self.on_host.get(host.at()).iter().filter_map(|at| Some((*at as usize, self.hostings.get(*at as usize)?)))
    }

    pub(crate) fn hosting_count(&self) -> usize {
        self.hostings.len()
    }

    /// How many assets there are, not counting missing ones.
    pub fn assets(&self) -> u64 {
        self.groups.iter().map(Group::assets).sum()
    }

    /// Whether other assets run on this group.
    pub fn is_host(&self, ix: Ix) -> bool {
        self.hosted_on(ix).next().is_some()
            || self.group(ix).is_some_and(|group| group.asset_type == AssetType::Known(KnownType::KubernetesNode))
    }
}
