//! Suggests an owner, but only with a clue that points to exactly one team.

use std::collections::HashMap;

use crate::{
    graph::{Graph, Ix, TeamIx},
    text,
    types::EdgeKind,
};

/// Longer names are only searched in pieces of up to this many words.
const WORDS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub team: TeamIx,
    /// The clue, as a person would say it.
    pub reason: String,
}

#[derive(Clone, Copy, Debug)]
enum Clue {
    /// One team, and the first of its groups that says so.
    One(TeamIx, Ix),
    Several,
}

impl Clue {
    fn also(self, other: TeamIx) -> Self {
        match self {
            Clue::One(team, _) if team == other => self,
            Clue::One(..) | Clue::Several => Clue::Several,
        }
    }
}

pub struct Suggester<'g> {
    graph: &'g Graph,
    apps: HashMap<&'g str, Clue>,
    names: HashMap<String, Clue>,
    namespaces: HashMap<&'g str, Clue>,
}

impl<'g> Suggester<'g> {
    pub fn new(graph: &'g Graph) -> Self {
        let mut suggester = Self { graph, apps: HashMap::new(), names: HashMap::new(), namespaces: HashMap::new() };
        for (ix, group) in graph.groups().filter(|(_, group)| !group.is_missing()) {
            let Some(team) = group.team else { continue };
            let one = Clue::One(team, ix);
            for app in &group.apps {
                suggester.apps.entry(app).and_modify(|clue| *clue = clue.also(team)).or_insert(one);
            }
            let name = text::search_words(&group.name).join(" ");
            suggester.names.entry(name).and_modify(|clue| *clue = clue.also(team)).or_insert(one);
            if let Some(namespace) = &group.namespace {
                suggester.namespaces.entry(namespace).and_modify(|clue| *clue = clue.also(team)).or_insert(one);
            }
        }
        suggester
    }

    fn name(&self, ix: Ix) -> &str {
        self.graph.group(ix).map(|group| &*group.name).unwrap_or_default()
    }

    pub fn suggest(&self, asset: Ix) -> Option<Suggestion> {
        self.callers(asset)
            .or_else(|| self.labels(asset))
            .or_else(|| self.named_after(asset))
            .or_else(|| self.namespace(asset))
    }

    fn callers(&self, asset: Ix) -> Option<Suggestion> {
        let callers: Vec<Ix> = self.graph.backward(asset).collect();
        let team = self.graph.group(*callers.first()?)?.team?;
        if callers.iter().any(|caller| self.graph.group(*caller).and_then(|group| group.team) != Some(team)) {
            return None;
        }
        let names: Vec<&str> = callers.iter().map(|caller| self.name(*caller)).collect();
        // Nobody calls a volume, or the load balancer in front of an Ingress.
        let is_called =
            self.graph.needed_by(asset).any(|link| link.edges.iter().any(|edge| edge.kind == EdgeKind::Calls));
        let (one_does, several_do) = if is_called { ("calls", "call") } else { ("uses", "use") };
        let reason = match names.as_slice() {
            [one] => format!("Only {one} {one_does} it"),
            [one, two] => format!("Only {one} and {two} {several_do} it"),
            _ => format!("Everything that {one_does} it belongs to {}", self.graph.team(team)?.name),
        };
        Some(Suggestion { team, reason })
    }

    fn labels(&self, asset: Ix) -> Option<Suggestion> {
        self.graph.group(asset)?.apps.iter().find_map(|app| match self.apps.get(&**app)? {
            Clue::One(team, like) => {
                Some(Suggestion { team: *team, reason: format!("Same labels as {}", self.name(*like)) })
            }
            Clue::Several => None,
        })
    }

    fn named_after(&self, asset: Ix) -> Option<Suggestion> {
        let words = text::search_words(&self.graph.group(asset)?.name);
        // The longest name comes first, because it is the most exact one.
        let mut found: Option<(TeamIx, Ix)> = None;
        for size in (1..=words.len().min(WORDS)).rev() {
            for piece in words.windows(size) {
                match self.names.get(&piece.join(" ")) {
                    None => {}
                    Some(Clue::Several) => return None,
                    Some(Clue::One(team, like)) => match found {
                        None => found = Some((*team, *like)),
                        Some((other, _)) if other != *team => return None,
                        Some(_) => {}
                    },
                }
            }
        }
        let (team, like) = found?;
        Some(Suggestion { team, reason: format!("Named after {}", self.name(like)) })
    }

    fn namespace(&self, asset: Ix) -> Option<Suggestion> {
        match self.namespaces.get(self.graph.group(asset)?.namespace.as_deref()?)? {
            Clue::One(team, like) => {
                Some(Suggestion { team: *team, reason: format!("Same namespace as {}", self.name(*like)) })
            }
            Clue::Several => None,
        }
    }
}
