//! What someone means who writes down the name of an asset, in a file or on the command line.
//!
//! A name is often not enough: a workload, its Service, and its Ingress share one, and so does the same application in
//! another namespace or cluster. So people can write where it is, or what it is, in front of the name.

use crate::{
    graph::{Graph, Group, Ix},
    ids::SourceId,
    paste::Sort,
    text,
};

/// So many of them are listed when several can be meant.
const SHOWN: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    To(Ix),
    /// These all have the name. [`Graph::which`] says how to choose.
    Several(Vec<Ix>),
    Nothing,
}

impl Graph {
    /// Every group with exactly this name. The groups are sorted by name, so this is fast.
    pub fn called(&self, name: &str) -> impl Iterator<Item = (Ix, &Group)> {
        self.groups_from(|group| &*group.name < name).take_while(move |(_, group)| &*group.name == name)
    }

    /// Finds `payment`, `shop/payment`, `Staging/payment`, `deployment/payment`, or any of these together. `outside`
    /// leaves out one source, because a file already knows what is in it.
    pub fn refer(&self, written: &str, outside: Option<SourceId>) -> Lead {
        let can_be = |ix: &Ix| self.is_live(*ix) && self.group(*ix).is_some_and(|group| Some(group.source) != outside);
        let mut found: Vec<Ix> = self.called(written).map(|(ix, _)| ix).filter(can_be).collect();
        if let (true, Some((places, name))) = (found.is_empty(), written.rsplit_once('/')) {
            let places: Vec<&str> = places.split('/').collect();
            let is_there = |group: &Group| places.iter().all(|place| self.is_at(group, place));
            found = self.called(name).filter(|(_, group)| is_there(group)).map(|(ix, _)| ix).filter(can_be).collect();
        }
        match (found.as_slice(), self.base_of(&found)) {
            ([], _) => Lead::Nothing,
            // A workload with its Service in front of it is one thing. Whoever names it means the software.
            (_, Some(base)) => Lead::To(base),
            (_, None) => Lead::Several(found),
        }
    }

    /// Whether a word in front of a name fits: its namespace, its source, or what it is.
    fn is_at(&self, group: &Group, place: &str) -> bool {
        group.namespace.as_deref() == Some(place)
            || Sort::read(place).is_some_and(|sort| sort.fits(group))
            || self.source(group.source).is_some_and(|source| {
                // `production-eu` is "Production EU", because a path has no spaces.
                text::search_form(&source.name) == text::search_form(place)
            })
    }

    /// Which groups have the same name, and how to write the one that is meant.
    pub fn which(&self, several: &[Ix]) -> String {
        let mut several = several.to_vec();
        several.sort_unstable();
        let groups: Vec<&Group> = several.iter().filter_map(|ix| self.group(*ix)).collect();
        let name = groups.first().map(|group| &*group.name).unwrap_or_default();
        let mut places: Vec<String> = several.iter().filter_map(|ix| self.within(*ix)).collect();
        places.dedup();
        if let [first, _, ..] = places.as_slice() {
            // `Staging/shop/payment`, and never with a space, because that would end the word.
            let path = first.rsplit(", ").map(|place| place.split_whitespace().collect::<Vec<_>>().join("-"));
            let path = path.collect::<Vec<_>>().join("/");
            let all: Vec<String> = places.iter().map(|place| place.replacen(", ", " in ", 1)).collect();
            let all: Vec<&str> = all.iter().map(String::as_str).collect();
            return format!(
                "{} places have something called {name}: {}. Write the place in front of it, as in {path}/{name}",
                all.len(),
                text::few(&all, SHOWN)
            );
        }
        let kinds: Vec<String> =
            groups.iter().map(|group| text::article(&text::inside_sentence(group.asset_type.name()))).collect();
        let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
        let how = groups.first().and_then(|group| group.asset_type.kubernetes_kind());
        let how = how.map(|kind| format!(". Write what it is in front of it, as in {}/{name}", kind.to_lowercase()));
        format!("{} assets are called {name}: {}{}", groups.len(), text::few(&kinds, SHOWN), how.unwrap_or_default())
    }
}
