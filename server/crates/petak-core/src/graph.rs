//! The whole graph in compact arrays. It is built once and never changes.
//!
//! Groups are sorted by name, so comparing two indexes compares two names. That keeps every
//! answer in the same order between requests without comparing text.

use std::collections::{HashMap, HashSet};

use time::OffsetDateTime;

use crate::{
    ids::{AssetId, EdgeId, FlowId, SourceId, TeamId},
    snapshot::Wanted,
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
    pub link: Option<String>,
    pub city_slot: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct SourceInput {
    pub id: SourceId,
    pub name: String,
    /// It is a Kubernetes cluster, and not a file.
    pub is_cluster: bool,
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
    pub source: SourceId,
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
    /// Somebody has said that petak knows everything it calls.
    pub calls_known: bool,
    /// Host names and IP addresses, in lower case.
    pub addresses: Vec<String>,
    /// How many members there should be.
    pub wanted: Wanted,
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
    pub sources: Vec<SourceInput>,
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
    /// Where a click on the channel leads.
    pub link: Option<Box<str>>,
    pub city_slot: Option<u32>,
}

impl From<TeamInput> for Team {
    fn from(team: TeamInput) -> Self {
        Self {
            id: team.id,
            name: team.name.into(),
            channel: team.channel.map(Into::into),
            link: team.link.map(Into::into),
            city_slot: team.city_slot,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Source {
    pub id: SourceId,
    pub name: Box<str>,
    pub is_cluster: bool,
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
    pub source: SourceId,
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
    pub calls_known: bool,
    pub addresses: Box<[Box<str>]>,
    pub wanted: Wanted,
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

impl Hosting {
    /// Nearly always it is one.
    pub fn hosts(&self) -> &[Ix] {
        &self.hosts
    }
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

/// For every group, the hostings that it carries.
fn on_host(groups: usize, hostings: &[Hosting]) -> Lists {
    let mut pairs: Vec<(u32, u32)> =
        (0..).zip(hostings).flat_map(|(at, hosting)| hosting.hosts.iter().map(move |host| (host.0, at))).collect();
    pairs.sort_unstable();
    pairs.dedup();
    Lists::new(groups, &pairs)
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    /// Sorted by name. There are only a few.
    sources: Vec<Source>,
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
        let GraphInput { mut sources, mut teams, mut flows, mut groups, edges, hostings } = input;

        sources.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
        teams.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
        let team_by_id: HashMap<TeamId, TeamIx> =
            (0..).map(TeamIx).zip(&teams).map(|(ix, team)| (team.id, ix)).collect();
        flows.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id));
        let flow_by_id: HashMap<FlowId, FlowIx> =
            (0..).map(FlowIx).zip(&flows).map(|(ix, flow)| (flow.id, ix)).collect();
        // Equal names are normal. IDs are different in every database, so they decide last.
        let source_of = |group: &GroupInput| sources.iter().position(|source| source.id == group.source);
        groups.sort_by(|a, b| {
            (&a.name, &a.namespace)
                .cmp(&(&b.name, &b.namespace))
                .then_with(|| source_of(a).cmp(&source_of(b)))
                .then_with(|| (a.asset_type.id(), a.id).cmp(&(b.asset_type.id(), b.id)))
        });
        let by_id: HashMap<AssetId, Ix> = (0..).map(Ix).zip(&groups).map(|(ix, group)| (group.id, ix)).collect();

        let links = Self::link(&by_id, &flow_by_id, edges);
        let hostings: Vec<Hosting> = hostings
            .into_iter()
            .filter_map(|hosting| {
                let hosts: Box<[Ix]> = hosting.hosts.iter().filter_map(|host| by_id.get(host).copied()).collect();
                let group = *by_id.get(&hosting.group)?;
                (!hosts.is_empty()).then_some(Hosting { group, members: hosting.members, hosts })
            })
            .collect();

        let owner_of = |group: &GroupInput| group.team.and_then(|team| team_by_id.get(&team).copied());
        let owned = owned(teams.len(), groups.iter().map(owner_of));

        let size = groups.len();
        let mut graph = Self {
            carries: Vec::new(),
            out: Lists::default(),
            inc: Lists::default(),
            on_host: on_host(size, &hostings),
            owned,
            groups: groups
                .into_iter()
                .map(|group| Group {
                    id: group.id,
                    source: group.source,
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
                    calls_known: group.calls_known,
                    addresses: group.addresses.into_iter().map(Into::into).collect(),
                    wanted: group.wanted,
                })
                .collect(),
            sources: sources
                .into_iter()
                .map(|source| Source { id: source.id, name: source.name.into(), is_cluster: source.is_cluster })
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
        };
        graph.wire();
        graph
    }

    /// Works out what follows from the links.
    fn wire(&mut self) {
        let mut out: Vec<(u32, u32)> = (0..).zip(&self.links).map(|(at, link)| (link.from.0, at)).collect();
        out.sort_unstable();
        // Sorted by caller, because links are sorted by caller too.
        let mut inc: Vec<(u32, u32)> = (0..).zip(&self.links).map(|(at, link)| (link.to.0, at)).collect();
        inc.sort_unstable();
        self.carries = self.links.iter().map(Link::carries).collect();
        self.out = Lists::new(self.groups.len(), &out);
        self.inc = Lists::new(self.groups.len(), &inc);
    }

    /// The same graph with only one cluster in it, for whoever does not want to see the others. What came from files
    /// stays, because a server outside of the clusters can belong to any of them.
    pub fn only(&self, cluster: SourceId) -> Self {
        let elsewhere: HashSet<SourceId> = self
            .sources
            .iter()
            .filter(|source| source.is_cluster && source.id != cluster)
            .map(|source| source.id)
            .collect();
        // The order stays the same, so everything that is sorted by it is still sorted.
        let mut groups: Vec<Group> = Vec::new();
        let places: Vec<Option<Ix>> = self
            .groups
            .iter()
            .map(|group| {
                (!elsewhere.contains(&group.source)).then(|| {
                    groups.push(group.clone());
                    Ix(groups.len() as u32 - 1)
                })
            })
            .collect();
        let at = |ix: &Ix| places.get(ix.at()).copied().flatten();
        let links = self
            .links
            .iter()
            .filter_map(|link| Some(Link { from: at(&link.from)?, to: at(&link.to)?, edges: link.edges.clone() }))
            .collect();
        let hostings: Vec<Hosting> = self
            .hostings
            .iter()
            .filter_map(|hosting| {
                let hosts: Box<[Ix]> = hosting.hosts.iter().filter_map(at).collect();
                let group = at(&hosting.group)?;
                (!hosts.is_empty()).then_some(Hosting { group, members: hosting.members, hosts })
            })
            .collect();
        let mut graph = Self {
            sources: self.sources.clone(),
            teams: self.teams.clone(),
            flows: self.flows.clone(),
            team_by_id: self.team_by_id.clone(),
            by_id: (0..).map(Ix).zip(&groups).map(|(ix, group)| (group.id, ix)).collect(),
            owned: owned(self.teams.len(), groups.iter().map(|group| group.team)),
            on_host: on_host(groups.len(), &hostings),
            groups,
            links,
            hostings,
            carries: Vec::new(),
            out: Lists::default(),
            inc: Lists::default(),
        };
        graph.wire();
        graph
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

    /// The same graph after a few groups got another owner.
    pub fn with_some_owners(&self, changed: &[(AssetId, Option<TeamId>)]) -> Self {
        let mut graph = self.clone();
        for (asset, team) in changed {
            let team = team.and_then(|team| graph.find_team(team));
            if let Some(group) = graph.find(*asset).and_then(|ix| graph.groups.get_mut(ix.at())) {
                group.team = team;
            }
        }
        graph.owned = owned(graph.teams.len(), graph.groups.iter().map(|group| group.team));
        graph
    }

    /// The same graph after somebody has added and removed a few connections.
    pub fn with_edges(&self, added: &[EdgeInput], removed: &[EdgeId]) -> Self {
        let mut graph = self.clone();
        for link in &mut graph.links {
            if link.edges.iter().any(|edge| removed.contains(&edge.id)) {
                link.edges = link.edges.iter().filter(|edge| !removed.contains(&edge.id)).cloned().collect();
            }
        }
        graph.links.retain(|link| !link.edges.is_empty());
        for edge in added {
            let (Some(from), Some(to)) = (graph.find(edge.from), graph.find(edge.to)) else { continue };
            if from == to {
                continue;
            }
            let known =
                |id: &FlowId| (0..).map(FlowIx).zip(&graph.flows).find(|(_, flow)| flow.id == *id).map(|(ix, _)| ix);
            let one = Edge { id: edge.id, kind: edge.kind, flows: edge.flows.iter().filter_map(known).collect() };
            match graph.links.binary_search_by_key(&(from, to), |link| (link.from, link.to)) {
                Ok(at) => {
                    if let Some(link) = graph.links.get_mut(at) {
                        let mut edges: Vec<Edge> = link.edges.iter().cloned().chain([one]).collect();
                        edges.sort_unstable_by_key(|edge| (edge.kind, edge.id));
                        link.edges = edges.into();
                    }
                }
                Err(at) => graph.links.insert(at, Link { from, to, edges: [one].into() }),
            }
        }
        graph.wire();
        graph
    }

    /// The same graph after somebody has said whether petak knows everything that a group calls.
    pub fn with_calls_known(&self, asset: AssetId, known: bool) -> Self {
        let mut graph = self.clone();
        if let Some(group) = graph.find(asset).and_then(|ix| graph.groups.get_mut(ix.at())) {
            group.calls_known = known;
        }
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

    /// The groups from the first one that is not in front of the wanted place.
    pub(crate) fn groups_from(&self, is_before: impl Fn(&Group) -> bool) -> impl Iterator<Item = (Ix, &Group)> {
        let start = self.groups.partition_point(is_before);
        (start as u32..).map(Ix).zip(self.groups.get(start..).unwrap_or_default())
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

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn source(&self, id: SourceId) -> Option<&Source> {
        self.sources.iter().find(|source| source.id == id)
    }

    /// The other groups with the same name. In the order of the groups they are next to each other.
    fn namesakes(&self, ix: Ix) -> impl Iterator<Item = &Group> {
        let name = self.group(ix).map(|group| &group.name);
        let is_same = move |other: &&Group| Some(&other.name) == name;
        let before = self.groups.get(..ix.at()).unwrap_or_default().iter().rev().take_while(is_same);
        before.chain(self.groups.get(ix.at() + 1..).unwrap_or_default().iter().take_while(is_same))
    }

    /// Where a group is, when its name alone does not say which one it is: its namespace, its source, or both.
    pub fn within(&self, ix: Ix) -> Option<String> {
        self.apart(self.group(ix)?, || self.namesakes(ix))
    }

    /// The same, when only these groups can be meant. That is often shorter.
    pub fn within_these(&self, ix: Ix, these: &[Ix]) -> Option<String> {
        let group = self.group(ix)?;
        let others = || these.iter().filter_map(|ix| self.group(*ix)).filter(|other| other.name == group.name);
        self.apart(group, others)
    }

    fn apart<'g, I: Iterator<Item = &'g Group>>(&self, group: &Group, others: impl Fn() -> I) -> Option<String> {
        let differs = others().any(|other| other.namespace != group.namespace);
        let namespace = group.namespace.as_deref().filter(|_| differs);
        // The source has to tell apart whatever the namespace does not.
        let mut left = others().filter(|other| namespace.is_none() || other.namespace == group.namespace);
        let source = left.any(|other| other.source != group.source).then(|| self.source(group.source)).flatten();
        let said: Vec<&str> = namespace.into_iter().chain(source.map(|source| &*source.name)).collect();
        (!said.is_empty()).then(|| said.join(", "))
    }

    /// The name of a group, and where it is when others have the same name: "payment (Staging)".
    pub fn full_name(&self, ix: Ix) -> String {
        self.named(ix, self.within(ix))
    }

    fn named(&self, ix: Ix, place: Option<String>) -> String {
        let name = self.group(ix).map(|group| &*group.name).unwrap_or_default();
        place.map_or_else(|| name.to_owned(), |place| format!("{name} ({place})"))
    }

    /// The names of several groups. Where one is matters only when the same name is in the list twice.
    pub fn names(&self, groups: &[Ix]) -> Vec<String> {
        let mut same: HashMap<&str, Vec<Ix>> = HashMap::with_capacity(groups.len());
        for (ix, group) in groups.iter().filter_map(|ix| Some((*ix, self.group(*ix)?))) {
            same.entry(&group.name).or_default().push(ix);
        }
        let name = |ix: &Ix| {
            let these = same.get(&*self.group(*ix)?.name).map(Vec::as_slice).unwrap_or_default();
            Some(self.named(*ix, self.within_these(*ix, these)))
        };
        groups.iter().filter_map(name).collect()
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

    /// `from` fails when its host at the other end does. A group with members depends on where those run, and not on a
    /// host of its own.
    pub(crate) fn falls_with_host(&self, link: &Link) -> bool {
        link.hosts() && self.group(link.from).is_some_and(|guest| guest.members == 0 && !guest.is_missing())
    }

    /// When `to` fails, the failure goes along this link to `from`.
    pub fn spreads_along(&self, link: &Link) -> bool {
        link.carries() || self.falls_with_host(link)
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

    /// An application in a cluster is often a workload, a Service, and an Ingress, all with the same name next to each
    /// other. When these groups are connected like that, this is the one that holds up all the others.
    pub fn base_of(&self, groups: &[Ix]) -> Option<Ix> {
        let place = |ix: &Ix| self.group(*ix).map(|group| (group.source, group.namespace.as_deref()));
        let first = groups.first().and_then(place);
        let is_one_place = groups.iter().all(|ix| place(ix) == first);
        groups.iter().copied().filter(|_| is_one_place).find(|base| {
            let mut reached = vec![*base];
            let mut next = 0;
            while let Some(ix) = reached.get(next).copied() {
                next += 1;
                for caller in self.backward(ix) {
                    if groups.contains(&caller) && !reached.contains(&caller) {
                        reached.push(caller);
                    }
                }
            }
            reached.len() == groups.len()
        })
    }

    /// The same groups, but every name of a namespace only once. For whoever is called, a workload and the Service in
    /// front of it are one thing.
    pub fn by_name_once(&self, groups: &[Ix]) -> Vec<Ix> {
        let mut known: HashSet<(SourceId, Option<&str>, &str)> = HashSet::with_capacity(groups.len());
        let is_new = |ix: &Ix| {
            self.group(*ix).is_some_and(|group| known.insert((group.source, group.namespace.as_deref(), &group.name)))
        };
        groups.iter().copied().filter(is_new).collect()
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

    pub(crate) fn hostings(&self) -> &[Hosting] {
        &self.hostings
    }

    /// How many assets there are, not counting missing ones.
    pub fn assets(&self) -> u64 {
        self.groups.iter().map(Group::assets).sum()
    }

    /// How many assets every source brought.
    pub fn assets_by_source(&self) -> HashMap<SourceId, u64> {
        let mut sizes = HashMap::new();
        for group in &self.groups {
            *sizes.entry(group.source).or_default() += group.assets();
        }
        sizes
    }

    /// Whether other assets run on this group.
    pub fn is_host(&self, ix: Ix) -> bool {
        self.hosted_on(ix).next().is_some()
            || self.group(ix).is_some_and(|group| group.asset_type == AssetType::Known(KnownType::KubernetesNode))
    }
}
