//! What a team view shows, and which team view explains an asset best.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    str::FromStr,
};

use crate::{
    graph::{Graph, Group, Ix, Link, TeamIx},
    ids::TeamId,
    impact::{Holds, Start, Walker},
    text,
};

/// The most buildings in one view.
pub const LIMIT: usize = 40;

/// The most lines on one map. Combined buildings are connected to nearly everything, and nobody can follow
/// hundreds of lines.
pub const LINES: usize = 80;

/// The owner of a view. `None` is the view of everything without an owner.
pub type Owner = Option<TeamIx>;

/// A combined building, or the smaller view that opens when someone clicks it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// Neighbours of one type in one team.
    Neighbours { team: Option<TeamId>, type_id: Box<str> },
    /// The view's own groups with this `part-of` label.
    Application(Box<str>),
    /// The view's own groups in this namespace that have no `part-of` label.
    Namespace(Box<str>),
    /// The view's own groups with neither.
    Loose,
    /// Everything that did not fit. It opens a list, not a view.
    Rest,
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Part::Neighbours { team: Some(team), type_id } => write!(f, "near:{team}:{type_id}"),
            Part::Neighbours { team: None, type_id } => write!(f, "near:none:{type_id}"),
            Part::Application(name) => write!(f, "app:{name}"),
            Part::Namespace(name) => write!(f, "ns:{name}"),
            Part::Loose => f.write_str("loose"),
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
        match text.split_once(':') {
            Some(("near", rest)) => {
                let (team, type_id) = rest.split_once(':').ok_or(NotAPart)?;
                let team = if team == "none" { None } else { Some(team.parse().map_err(|_| NotAPart)?) };
                Ok(Part::Neighbours { team, type_id: type_id.into() })
            }
            Some(("app", name)) => Ok(Part::Application(name.into())),
            Some(("ns", name)) => Ok(Part::Namespace(name.into())),
            None if text == "loose" => Ok(Part::Loose),
            None if text == "rest" => Ok(Part::Rest),
            Some(_) | None => Err(NotAPart),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Building {
    /// `None` for a normal building that stands for one group.
    pub part: Option<Part>,
    /// The district it stands in.
    pub team: Owner,
    /// Sorted by name.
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

fn application(group: &Group) -> Part {
    match (&group.part_of, &group.namespace) {
        (Some(name), _) => Part::Application(name.clone()),
        (None, Some(namespace)) => Part::Namespace(namespace.clone()),
        (None, None) => Part::Loose,
    }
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
            Some(part @ (Part::Application(_) | Part::Namespace(_) | Part::Loose)) => self.contents_of(
                all.own.into_iter().filter(|ix| self.group(*ix).map(application).as_ref() == Some(part)).collect(),
            ),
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
        let single = |ix: &Ix| Building { part: None, team: self.owner(*ix), groups: vec![*ix] };
        let mut count = contents.own.len() + contents.near.len();
        if count <= LIMIT {
            return self.in_order(contents.own.iter().chain(&contents.near).map(single).collect());
        }

        // The selected asset and everything directly connected to it always stays on its own.
        let kept: BTreeSet<Ix> = selected.map(|ix| self.neighbours(ix).chain([ix]).collect()).unwrap_or_default();
        let mut buildings: Vec<Building> = Vec::new();
        let mut combine = |groups: &[Ix], part_of: &dyn Fn(Ix) -> Option<Part>| {
            let mut together: BTreeMap<Part, Vec<Ix>> = BTreeMap::new();
            for ix in groups.iter().filter(|ix| !kept.contains(ix)) {
                if let Some(part) = part_of(*ix) {
                    together.entry(part).or_default().push(*ix);
                }
            }
            let mut together: Vec<(Part, Vec<Ix>)> = together.into_iter().filter(|(_, some)| some.len() > 1).collect();
            together.sort_by(|a, b| (Reverse(a.1.len()), &a.0).cmp(&(Reverse(b.1.len()), &b.0)));
            let mut combined: BTreeSet<Ix> = BTreeSet::new();
            for (part, some) in together {
                if count <= LIMIT {
                    break;
                }
                count = count + 1 - some.len();
                combined.extend(&some);
                let team = some.first().and_then(|ix| self.owner(*ix));
                buildings.push(Building { part: Some(part), team, groups: some });
            }
            buildings.extend(groups.iter().filter(|ix| !combined.contains(ix)).map(single));
        };
        combine(&contents.near, &|ix| self.neighbour_part(ix));
        combine(&contents.own, &|ix| self.group(ix).map(application));

        if buildings.len() > LIMIT {
            let weight = |building: &Building| {
                building.groups.iter().filter_map(|ix| holds.get(ix.at()).copied()).max().unwrap_or_default()
            };
            buildings.sort_by_cached_key(|building| {
                let first = building.groups.first().copied();
                let chosen = building.part.is_none() && first == selected && selected.is_some();
                let close = building.part.is_none() && first.is_some_and(|ix| kept.contains(&ix));
                (!chosen, !close, Reverse(weight(building)), first)
            });
            let mut groups: Vec<Ix> =
                buildings.split_off(LIMIT - 1).into_iter().flat_map(|building| building.groups).collect();
            groups.sort_unstable();
            buildings.push(Building { part: Some(Part::Rest), team: owner, groups });
        }
        self.in_order(buildings)
    }

    /// By name, so that the same view always comes out the same.
    fn in_order(&self, mut buildings: Vec<Building>) -> Vec<Building> {
        buildings.sort_by_cached_key(|building| (building.part.clone(), building.groups.first().copied()));
        buildings
    }

    /// What all of these are, such as "deployment", when they are of one type.
    fn one_kind(&self, groups: &[Ix]) -> Option<String> {
        let mut types = groups.iter().filter_map(|ix| self.group(*ix)).map(|group| &group.asset_type);
        let first = types.next()?;
        types.all(|other| other == first).then(|| text::inside_sentence(first.name()))
    }

    /// What a building is called, such as "12 services in Merchant".
    pub fn part_name(&self, building: &Building) -> String {
        let groups = building.groups.len() as u64;
        let kind = self.one_kind(&building.groups);
        let counted = text::count(groups, kind.as_deref().unwrap_or("group"));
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
            Some(Part::Application(name) | Part::Namespace(name)) => format!("{counted} in {name}"),
            // Nodes and servers never belong to an application, so there is nothing to explain about them.
            Some(Part::Loose) if kind.is_some() => counted,
            Some(Part::Loose) => format!("{counted} without an app"),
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
            Some(Part::Application(name) | Part::Namespace(name)) => format!("{groups} in {name}"),
            None | Some(Part::Loose | Part::Rest) => self.part_name(building),
        }
    }
}
