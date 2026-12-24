//! What a team view shows, and which team view explains an asset best.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    str::FromStr,
};

use crate::{
    graph::{Graph, Group, Ix, Link, TeamIx},
    ids::{SourceId, TeamId},
    impact::{Holds, Start, Walker},
    text,
};

/// The most buildings in one view.
pub const LIMIT: usize = 40;

/// A map with fewer buildings than this says too little. Then the most important ones stay open instead.
const FEW: usize = 10;

/// The most lines on one map. Combined buildings are connected to nearly everything, and nobody can follow
/// hundreds of lines.
pub const LINES: usize = 80;

/// The owner of a view. `None` is the view of everything without an owner.
pub type Owner = Option<TeamIx>;

/// A combined building, or the smaller view that opens when someone clicks it.
///
/// Two clusters often have the same namespaces. Then the source says which one is meant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// Neighbours of one type in one team.
    Neighbours { team: Option<TeamId>, type_id: Box<str> },
    /// The view's own groups with this `part-of` label.
    Application { name: Box<str>, source: Option<SourceId> },
    /// The view's own groups in this namespace that have no `part-of` label.
    Namespace { name: Box<str>, source: Option<SourceId> },
    /// The view's own groups with neither.
    Loose { source: Option<SourceId> },
    /// Everything that did not fit. It opens a list, not a view.
    Rest,
}

impl Part {
    /// What a group of the view itself belongs to, whatever its source is.
    fn of(group: &Group) -> Self {
        let source = None;
        match (&group.part_of, &group.namespace) {
            (Some(name), _) => Part::Application { name: name.clone(), source },
            (None, Some(name)) => Part::Namespace { name: name.clone(), source },
            (None, None) => Part::Loose { source },
        }
    }

    const fn source(&self) -> Option<SourceId> {
        match self {
            Part::Application { source, .. } | Part::Namespace { source, .. } | Part::Loose { source } => *source,
            Part::Neighbours { .. } | Part::Rest => None,
        }
    }

    /// The same part of only this source, or of all of them.
    fn only_in(self, source: Option<SourceId>) -> Self {
        match self {
            Part::Application { name, .. } => Part::Application { name, source },
            Part::Namespace { name, .. } => Part::Namespace { name, source },
            Part::Loose { .. } => Part::Loose { source },
            other @ (Part::Neighbours { .. } | Part::Rest) => other,
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Part::Neighbours { team: Some(team), type_id } => write!(f, "near:{team}:{type_id}"),
            Part::Neighbours { team: None, type_id } => write!(f, "near:none:{type_id}"),
            Part::Application { name, source: None } => write!(f, "app:{name}"),
            Part::Application { name, source: Some(source) } => write!(f, "app@{source}:{name}"),
            Part::Namespace { name, source: None } => write!(f, "ns:{name}"),
            Part::Namespace { name, source: Some(source) } => write!(f, "ns@{source}:{name}"),
            Part::Loose { source: None } => f.write_str("loose"),
            Part::Loose { source: Some(source) } => write!(f, "loose@{source}"),
            Part::Rest => f.write_str("rest"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("this is not a part of a view")]
pub struct NotAPart;

impl FromStr for Part {
    type Err = NotAPart;

    fn from_str(text: &str) -> Result<Self, NotAPart> {
        let (start, name) = text.split_once(':').map_or((text, None), |(start, name)| (start, Some(name)));
        let (kind, source) = match start.split_once('@') {
            Some((kind, id)) => (kind, Some(id.parse().map_err(|_| NotAPart)?)),
            None => (start, None),
        };
        match (kind, name, source) {
            ("near", Some(rest), None) => {
                let (team, type_id) = rest.split_once(':').ok_or(NotAPart)?;
                let team = if team == "none" { None } else { Some(team.parse().map_err(|_| NotAPart)?) };
                Ok(Part::Neighbours { team, type_id: type_id.into() })
            }
            ("app", Some(name), source) => Ok(Part::Application { name: name.into(), source }),
            ("ns", Some(name), source) => Ok(Part::Namespace { name: name.into(), source }),
            ("loose", None, source) => Ok(Part::Loose { source }),
            ("rest", None, None) => Ok(Part::Rest),
            _ => Err(NotAPart),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Building {
    /// `None` for a normal building. It stands for one group, or for one application.
    pub part: Option<Part>,
    /// The district it stands in.
    pub team: Owner,
    /// Sorted by name. Of an application, the one that holds up the others comes first.
    pub groups: Vec<Ix>,
}

#[derive(Clone, Debug)]
pub struct Line<'g> {
    /// Places in [`View::buildings`].
    pub from: usize,
    pub to: usize,
    pub links: Vec<&'g Link>,
}

#[derive(Clone, Debug, Default)]
pub struct View<'g> {
    pub buildings: Vec<Building>,
    pub lines: Vec<Line<'g>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    /// Sorted by name.
    pub own: Vec<Ix>,
    /// Directly connected groups of other teams, sorted by name.
    pub near: Vec<Ix>,
}

/// Which view to open for an asset, and which view shows the most of what it holds up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub open: Owner,
    pub most: Owner,
    /// How many affected groups the view with the most shows.
    pub most_shown: u32,
}

/// How much a line matters. The first part that differs decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Weight {
    /// It starts or ends at the selected asset.
    pub selected: bool,
    /// The failure of the selected asset travels along it.
    pub affected: bool,
    pub flow: bool,
    /// How many edges it stands for.
    pub links: usize,
}

impl View<'_> {
    /// Which lines are drawn: all of them, or the [`LINES`] that matter most when some buildings are combined and
    /// there are more. Without combined buildings all lines stay, so that selecting something never moves the map.
    ///
    /// A building that is connected to something must not look as if it was not, so it keeps its strongest line.
    /// There are at most [`LIMIT`] of those, and fewer at the selected asset, so both always fit.
    pub fn drawn(&self, weight: impl Fn(&Line<'_>) -> Weight) -> Vec<bool> {
        if self.lines.len() <= LINES || self.buildings.iter().all(|building| building.part.is_none()) {
            return vec![true; self.lines.len()];
        }
        let mut order: Vec<(Reverse<Weight>, usize, &Line<'_>)> =
            self.lines.iter().enumerate().map(|(place, line)| (Reverse(weight(line)), place, line)).collect();
        order.sort_by_key(|(weight, place, _)| (*weight, *place));
        let mut connected: BTreeSet<usize> = BTreeSet::new();
        let (first, rest): (Vec<_>, Vec<_>) = order.into_iter().partition(|(Reverse(weight), _, line)| {
            let new = [connected.insert(line.from), connected.insert(line.to)];
            weight.selected || new.contains(&true)
        });
        let kept: BTreeSet<usize> = first.into_iter().chain(rest).take(LINES).map(|(_, place, _)| place).collect();
        (0..self.lines.len()).map(|place| kept.contains(&place)).collect()
    }
}

/// Sorts buildings by the part that they belong to. The ones without a part, or alone in it, go to `rest`.
fn bundled(
    buildings: Vec<Building>,
    part_of: impl Fn(&Building) -> Option<Part>,
    rest: &mut Vec<Building>,
) -> Vec<(Part, Vec<Building>)> {
    let mut bundles: BTreeMap<Part, Vec<Building>> = BTreeMap::new();
    for building in buildings {
        match part_of(&building) {
            Some(part) => bundles.entry(part).or_default().push(building),
            None => rest.push(building),
        }
    }
    let (bundles, alone): (Vec<_>, Vec<_>) = bundles.into_iter().partition(|(_, some)| some.len() > 1);
    rest.extend(alone.into_iter().flat_map(|(_, some)| some));
    bundles
}

/// One building for all of these.
fn together(part: Part, buildings: Vec<Building>) -> Option<Building> {
    let team = buildings.first()?.team;
    let mut groups: Vec<Ix> = buildings.into_iter().flat_map(|building| building.groups).collect();
    groups.sort_unstable();
    Some(Building { part: Some(part), team, groups })
}

impl Graph {
    fn owner(&self, ix: Ix) -> Owner {
        self.group(ix).and_then(|group| group.team)
    }

    fn neighbour_part(&self, ix: Ix) -> Option<Part> {
        let group = self.group(ix)?;
        Some(Part::Neighbours {
            team: group.team.and_then(|team| self.team(team)).map(|team| team.id),
            type_id: group.asset_type.id().into(),
        })
    }

    /// Everything a team view contains before it is made to fit.
    pub fn contents(&self, owner: Owner, part: Option<&Part>) -> Contents {
        let all = self.contents_of(self.owned_by(owner).collect());
        match part {
            None | Some(Part::Rest) => all,
            Some(part @ Part::Neighbours { .. }) => self.contents_of(
                all.near.into_iter().filter(|ix| self.neighbour_part(*ix).as_ref() == Some(part)).collect(),
            ),
            Some(part @ (Part::Application { .. } | Part::Namespace { .. } | Part::Loose { .. })) => {
                let (source, plain) = (part.source(), part.clone().only_in(None));
                let is_inside =
                    |group: &Group| source.is_none_or(|source| source == group.source) && Part::of(group) == plain;
                self.contents_of(all.own.into_iter().filter(|ix| self.group(*ix).is_some_and(is_inside)).collect())
            }
        }
    }

    fn contents_of(&self, own: Vec<Ix>) -> Contents {
        let inside: BTreeSet<Ix> = own.iter().copied().collect();
        let near: BTreeSet<Ix> =
            own.iter().flat_map(|ix| self.neighbours(*ix)).filter(|ix| !inside.contains(ix)).collect();
        Contents { own, near: near.into_iter().collect() }
    }

    /// Chooses the team view that explains an asset best.
    pub fn choose_view(&self, asset: Ix) -> Choice {
        self.choose_view_with(&mut Walker::new(self), asset)
    }

    pub fn choose_view_with(&self, walker: &mut Walker<'_>, asset: Ix) -> Choice {
        let own = self.owner(asset);
        // Only the views of its own team and of its neighbours contain the asset.
        let views: BTreeSet<Owner> = self.neighbours(asset).map(|ix| self.owner(ix)).chain([own]).collect();
        let mut shown: BTreeMap<Owner, u32> = views.iter().map(|view| (*view, 0)).collect();
        let mut seen_in: Vec<Owner> = Vec::new();
        for affected in walker.walk(Start::Group(asset)) {
            seen_in.clear();
            seen_in.push(self.owner(affected.group));
            seen_in.extend(self.neighbours(affected.group).map(|ix| self.owner(ix)));
            seen_in.sort_unstable();
            seen_in.dedup();
            for view in &seen_in {
                if let Some(count) = shown.get_mut(view) {
                    *count += 1;
                }
            }
        }
        let mine = shown.get(&own).copied().unwrap_or_default();
        // The most first. When two are equal: its own team, then by team name, and no owner last.
        let (most, most_shown) = shown
            .into_iter()
            .min_by_key(|(view, count)| (Reverse(*count), *view != own, view.is_none(), *view))
            .unwrap_or((own, 0));
        let far_more = most_shown >= 2 && most_shown >= mine * 3;
        Choice { open: if own.is_none() || far_more { most } else { own }, most, most_shown }
    }

    /// How many of the affected groups a view shows.
    pub fn shown_in(&self, contents: &Contents, asset: Ix) -> u32 {
        let inside: BTreeSet<Ix> = contents.own.iter().chain(&contents.near).copied().collect();
        Walker::new(self).walk(Start::Group(asset)).iter().filter(|affected| inside.contains(&affected.group)).count()
            as u32
    }

    /// The buildings and lines of a view, never more than [`LIMIT`] buildings.
    ///
    /// `holds` has one entry per group, in the order of the groups.
    pub fn view(&self, owner: Owner, part: Option<&Part>, selected: Option<Ix>, holds: &[Holds]) -> View<'_> {
        let contents = self.contents(owner, part);
        let buildings = self.fit(owner, &contents, selected, holds);
        let place: HashMap<Ix, usize> = buildings
            .iter()
            .enumerate()
            .flat_map(|(place, building)| building.groups.iter().map(move |ix| (*ix, place)))
            .collect();
        let mut lines: BTreeMap<(usize, usize), Vec<&Link>> = BTreeMap::new();
        for (ix, from) in &place {
            for link in self.needs(*ix) {
                if let Some(to) = place.get(&link.to).filter(|to| *to != from) {
                    lines.entry((*from, *to)).or_default().push(link);
                }
            }
        }
        for links in lines.values_mut() {
            links.sort_unstable_by_key(|link| (link.from, link.to));
        }
        let lines = lines.into_iter().map(|((from, to), links)| Line { from, to, links }).collect();
        View { buildings, lines }
    }

    fn fit(&self, owner: Owner, contents: &Contents, selected: Option<Ix>, holds: &[Holds]) -> Vec<Building> {
        let alone = |ix: &Ix| Building { part: None, team: self.owner(*ix), groups: vec![*ix] };
        if contents.own.len() + contents.near.len() <= LIMIT {
            return self.in_order(contents.own.iter().chain(&contents.near).map(alone).collect());
        }

        // The selected asset and everything directly connected to it always stays on its own.
        let kept: BTreeSet<Ix> = selected.map(|ix| self.neighbours(ix).chain([ix]).collect()).unwrap_or_default();
        let open = |building: &Building| building.groups.iter().any(|ix| kept.contains(ix));
        let weight = |building: &Building| {
            building.groups.iter().filter_map(|ix| holds.get(ix.at()).copied()).max().unwrap_or_default()
        };
        let own = self.applications(&contents.own, &kept);
        let near = self.applications(&contents.near, &kept);
        let mut count = own.len() + near.len();
        let mut buildings: Vec<Building> = Vec::new();

        // Neighbours of one type in one team, the most first.
        let of_type = |building: &Building| building.groups.first().and_then(|ix| self.neighbour_part(*ix));
        let mut bundles = bundled(near, |building| of_type(building).filter(|_| !open(building)), &mut buildings);
        bundles.sort_by_cached_key(|(part, some)| (Reverse(some.len()), part.clone()));
        for (part, some) in bundles {
            if count > LIMIT {
                count = count + 1 - some.len();
                buildings.extend(together(part, some));
            } else {
                buildings.extend(some);
            }
        }

        // Its own groups of one application or namespace, the least important first. The most important one stays open
        // when hardly anything would be left of the map.
        let part_of = self.own_parts(&contents.own);
        let of_part = |building: &Building| building.groups.first().and_then(|ix| self.group(*ix)).map(&part_of);
        let mut bundles = bundled(own, |building| of_part(building).filter(|_| !open(building)), &mut buildings);
        bundles.sort_by_cached_key(|(part, some)| {
            let first = some.first().and_then(|building| building.groups.first()).copied();
            (some.iter().map(weight).max(), Reverse(some.len()), part.clone().only_in(None), first)
        });
        let last = bundles.len().saturating_sub(1);
        for (place, (part, some)) in bundles.into_iter().enumerate() {
            let left = count + 1 - some.len();
            if count > LIMIT && (place < last || left >= FEW) {
                count = left;
                buildings.extend(together(part, some));
            } else {
                buildings.extend(some);
            }
        }

        if buildings.len() > LIMIT {
            buildings.sort_by_cached_key(|building| {
                let first = building.groups.first().copied();
                let chosen = building.part.is_none() && first == selected && selected.is_some();
                let close = building.part.is_none() && open(building);
                (!chosen, !close, Reverse(weight(building)), first)
            });
            let mut groups: Vec<Ix> =
                buildings.split_off(LIMIT - 1).into_iter().flat_map(|building| building.groups).collect();
            groups.sort_unstable();
            buildings.push(Building { part: Some(Part::Rest), team: owner, groups });
        }
        self.in_order(buildings)
    }

    /// These groups sorted into applications, each one with the group first that holds up the others. The groups must be in
    /// their usual order.
    pub fn by_application(&self, groups: &[Ix]) -> Vec<Vec<Ix>> {
        self.applications(groups, &BTreeSet::new()).into_iter().map(|building| building.groups).collect()
    }

    /// One building for every application: a workload, with the Service and the Ingress of the same name in front of it,
    /// and with what is only there for it. Everything else stays alone, and so do the ones in `kept`.
    fn applications(&self, groups: &[Ix], kept: &BTreeSet<Ix>) -> Vec<Building> {
        // Equal names are next to each other, and there the same place too.
        let same = |a: &Ix, b: &Ix| match (self.group(*a), self.group(*b)) {
            (Some(a), Some(b)) => {
                (&a.name, &a.namespace, a.source, a.team) == (&b.name, &b.namespace, b.source, b.team)
            }
            _ => false,
        };
        let mut buildings = Vec::with_capacity(groups.len());
        for some in groups.chunk_by(same) {
            let base = self.base_of(some).filter(|_| some.len() > 1 && !some.iter().any(|ix| kept.contains(ix)));
            let team = some.first().and_then(|ix| self.owner(*ix));
            let building = |groups| Building { part: None, team, groups };
            match base {
                Some(base) => {
                    let others = some.iter().copied().filter(|ix| *ix != base);
                    buildings.push(building([base].into_iter().chain(others).collect()));
                }
                None => buildings.extend(some.iter().map(|ix| building(vec![*ix]))),
            }
        }

        let is_free = |ix: &Ix| !kept.contains(ix);
        let (servants, mut buildings): (Vec<_>, Vec<_>) = buildings.into_iter().partition(|building| {
            matches!(building.groups.as_slice(), [ix] if is_free(ix) && self.master_of(*ix).is_some_and(|ix| is_free(&ix)))
        });
        let place: HashMap<Ix, usize> =
            buildings.iter().enumerate().flat_map(|(at, one)| one.groups.iter().map(move |ix| (*ix, at))).collect();
        for servant in servants {
            let master = servant.groups.first().and_then(|ix| self.master_of(*ix));
            match master.and_then(|ix| place.get(&ix)).and_then(|at| buildings.get_mut(*at)) {
                Some(building) if building.team == servant.team => building.groups.extend(servant.groups),
                // It belongs to something that is not on this map, or in another district.
                Some(_) | None => buildings.push(servant),
            }
        }
        buildings
    }

    /// The workload that this is only there for: the only one that uses a volume claim, or the only one behind a Service
    /// that nobody calls. Databases often have such a Service for their own members.
    fn master_of(&self, ix: Ix) -> Option<Ix> {
        let mut around = match self.group(ix)?.asset_type.kubernetes_kind()? {
            "PersistentVolumeClaim" => self.needed_by(ix).map(|link| link.from).collect::<Vec<_>>(),
            "Service" if self.needed_by(ix).next().is_none() => self.needs(ix).map(|link| link.to).collect(),
            _ => return None,
        };
        around.retain(|ix| self.group(*ix).is_some_and(|group| group.asset_type.is_workload()));
        if let [only] = around.as_slice() { Some(*only) } else { None }
    }

    /// What the own groups of a view belong to. The source is only part of it when several sources have the same.
    fn own_parts(&self, own: &[Ix]) -> impl Fn(&Group) -> Part {
        let mut sources: BTreeMap<Part, Option<SourceId>> = BTreeMap::new();
        for group in own.iter().filter_map(|ix| self.group(*ix)) {
            sources
                .entry(Part::of(group))
                .and_modify(|only| *only = only.filter(|only| *only == group.source))
                .or_insert(Some(group.source));
        }
        move |group| {
            let part = Part::of(group);
            let is_shared = sources.get(&part).is_some_and(Option::is_none);
            part.only_in(is_shared.then_some(group.source))
        }
    }

    /// By name, so that the same view always comes out the same.
    fn in_order(&self, mut buildings: Vec<Building>) -> Vec<Building> {
        buildings.sort_by_cached_key(|building| {
            (building.part.clone().map(|part| part.only_in(None)), building.groups.first().copied())
        });
        buildings
    }

    /// What all of these are, such as "deployment", when they are of one type.
    fn one_kind(&self, groups: &[Ix]) -> Option<String> {
        let mut types = groups.iter().filter_map(|ix| self.group(*ix)).map(|group| &group.asset_type);
        let first = types.next()?;
        types.all(|other| other == first).then(|| text::inside_sentence(first.name()))
    }

    /// The source of a part, when that is needed to tell it apart.
    fn source_words(&self, part: &Part, before: &str) -> String {
        let source = part.source().and_then(|source| self.source(source));
        source.map(|source| format!("{before}{}", source.name)).unwrap_or_default()
    }

    /// What a building is called, such as "12 services in Merchant".
    pub fn part_name(&self, building: &Building) -> String {
        let groups = building.groups.len() as u64;
        let kind = self.one_kind(&building.groups);
        let counted = text::count(groups, kind.as_deref().unwrap_or("group"));
        let from = |part: &Part, before: &str| self.source_words(part, before);
        match &building.part {
            None => building
                .groups
                .first()
                .and_then(|ix| self.group(*ix))
                .map(|group| group.name.to_string())
                .unwrap_or_default(),
            Some(Part::Neighbours { .. }) => match building.team.and_then(|team| self.team(team)) {
                Some(team) => format!("{counted} in {}", team.name),
                None => format!("{counted} with no owner"),
            },
            Some(part @ (Part::Application { name, .. } | Part::Namespace { name, .. })) => {
                format!("{counted} in {name}{}", from(part, ", "))
            }
            // Nodes and servers never belong to an application, so there is nothing to explain about them.
            Some(part @ Part::Loose { .. }) if kind.is_some() => format!("{counted}{}", from(part, " in ")),
            Some(part @ Part::Loose { .. }) => format!("{counted} without an app{}", from(part, " in ")),
            Some(Part::Rest) => "Everything else".to_owned(),
        }
    }

    /// The same in fewer letters, for the map: "12 in Merchant". The building already shows what they are.
    pub fn part_label(&self, building: &Building) -> String {
        let groups = text::thousands(building.groups.len() as u64);
        match &building.part {
            Some(Part::Neighbours { .. }) => match building.team.and_then(|team| self.team(team)) {
                Some(team) => format!("{groups} in {}", team.name),
                None => format!("{groups} with no owner"),
            },
            Some(part @ (Part::Application { name, .. } | Part::Namespace { name, .. })) => {
                format!("{groups} in {name}{}", self.source_words(part, ", "))
            }
            None | Some(Part::Loose { .. } | Part::Rest) => self.part_name(building),
        }
    }
}
