//! How does one asset reach another?

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use crate::graph::{Graph, Ix};

/// How many routes are returned.
pub const SHOWN: usize = 3;
/// Counting stops here.
pub const COUNTED: u32 = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routes {
    /// The shortest routes, from start to end. For equal lengths, by the names along the route.
    pub routes: Vec<Vec<Ix>>,
    pub total: u32,
    /// There may be more routes than `total`.
    pub more_than: bool,
    /// The groups that every route passes through, in order, without the two ends.
    pub shared: Vec<Ix>,
    /// Only the opposite direction works, and the routes run that way.
    pub reversed: bool,
    /// When neither direction works: the closest groups that call both.
    pub common_callers: Vec<Ix>,
}

/// `keep_counting` is asked now and then. When it says no, the count so far is returned.
pub fn find(graph: &Graph, from: Ix, to: Ix, keep_counting: &mut dyn FnMut() -> bool) -> Routes {
    if from == to {
        return Routes::default();
    }
    if let Some(routes) = one_way(graph, from, to, keep_counting) {
        return routes;
    }
    if let Some(routes) = one_way(graph, to, from, keep_counting) {
        return Routes { reversed: true, ..routes };
    }
    let calls_from = distances(graph, from, Way::Back);
    let calls_to = distances(graph, to, Way::Back);
    let mut both: Vec<(u32, Ix)> =
        calls_from.iter().filter_map(|(caller, steps)| Some((steps + calls_to.get(caller)?, *caller))).collect();
    both.sort_unstable();
    Routes { common_callers: both.into_iter().take(SHOWN).map(|(_, caller)| caller).collect(), ..Routes::default() }
}

/// Every group that is connected to `end`, with its distance in steps. With `Way::Ahead`, the groups it reaches.
pub fn connected(graph: &Graph, end: Ix, way: Way) -> HashMap<Ix, u32> {
    let mut found = distances(graph, end, way);
    found.remove(&end);
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Ahead,
    Back,
}

fn distances(graph: &Graph, start: Ix, way: Way) -> HashMap<Ix, u32> {
    let mut found = HashMap::from([(start, 0)]);
    let mut queue = VecDeque::from([(start, 0)]);
    while let Some((group, steps)) = queue.pop_front() {
        let mut visit = |next: Ix| {
            found.entry(next).or_insert_with(|| {
                queue.push_back((next, steps + 1));
                steps + 1
            });
        };
        match way {
            Way::Ahead => graph.forward(group).for_each(&mut visit),
            Way::Back => graph.backward(group).for_each(&mut visit),
        }
    }
    found
}

fn one_way(graph: &Graph, from: Ix, to: Ix, keep_counting: &mut dyn FnMut() -> bool) -> Option<Routes> {
    let ahead = distances(graph, from, Way::Ahead);
    if !ahead.contains_key(&to) {
        return None;
    }
    // Only groups that the start can reach and that can reach the end can be on a route.
    let mut useful = distances(graph, to, Way::Back);
    useful.retain(|group, _| ahead.contains_key(group));
    let map = Map { graph, to, useful };
    let routes = map.shortest(from);
    let shared = routes.first().map(|route| map.shared(route)).unwrap_or_default();
    let (total, more_than) = map.count(from, keep_counting);
    let total = total.max(routes.len() as u32);
    Some(Routes { routes, total, more_than, shared, ..Routes::default() })
}

struct Map<'g> {
    graph: &'g Graph,
    to: Ix,
    useful: HashMap<Ix, u32>,
}

impl Map<'_> {
    fn next(&self, group: Ix) -> impl Iterator<Item = Ix> {
        self.graph.forward(group).filter(|next| self.useful.contains_key(next))
    }

    /// The best routes, one after the other. Each new one leaves an earlier one at some group,
    /// so the best way around every group of every earlier route is tried.
    fn shortest(&self, from: Ix) -> Vec<Vec<Ix>> {
        let mut best: Vec<Vec<Ix>> = Vec::new();
        let mut tries: BTreeSet<(usize, Vec<Ix>)> = BTreeSet::new();
        if let Some(first) = self.shortest_after(&[from], &HashSet::new()) {
            tries.insert((first.len(), first));
        }
        while best.len() < SHOWN
            && let Some((_, route)) = tries.pop_first()
        {
            for turn in 1..route.len() {
                let Some(start) = route.get(..turn) else { continue };
                let taken: HashSet<Ix> = best
                    .iter()
                    .chain([&route])
                    .filter(|other| other.get(..turn) == Some(start))
                    .filter_map(|other| other.get(turn).copied())
                    .collect();
                if let Some(other) = self.shortest_after(start, &taken) {
                    tries.insert((other.len(), other));
                }
            }
            best.push(route);
        }
        best
    }

    /// The shortest route that begins with `start` and then does not go to a group in `taken`.
    fn shortest_after(&self, start: &[Ix], taken: &HashSet<Ix>) -> Option<Vec<Ix>> {
        let turn = *start.last()?;
        // Distances to the end, without passing through the start again.
        let mut steps = HashMap::from([(self.to, 0_u32)]);
        let mut queue = VecDeque::from([self.to]);
        while let Some(group) = queue.pop_front() {
            let so_far = steps.get(&group).copied()?;
            for before in self.graph.backward(group) {
                if self.useful.contains_key(&before) && !start.contains(&before) && !steps.contains_key(&before) {
                    steps.insert(before, so_far + 1);
                    queue.push_back(before);
                }
            }
        }
        let mut route = start.to_vec();
        // Groups come in the order of their names, so the first one with the fewest steps is right.
        let mut at = self
            .next(turn)
            .filter(|next| !taken.contains(next))
            .filter_map(|next| Some((*steps.get(&next)?, next)))
            .min()?
            .1;
        while at != self.to {
            route.push(at);
            at = self.next(at).filter_map(|next| Some((*steps.get(&next)?, next))).min()?.1;
        }
        route.push(at);
        Some(route)
    }

    /// The groups on `route` that no other route can avoid.
    fn shared(&self, route: &[Ix]) -> Vec<Ix> {
        let places: HashMap<Ix, usize> = route.iter().enumerate().map(|(place, group)| (*group, place)).collect();
        let mut furthest = 0;
        let mut seen: HashSet<Ix> = HashSet::new();
        let mut shared = Vec::new();
        for (place, group) in route.iter().enumerate() {
            if *group == self.to {
                break;
            }
            // Nothing before this group leads past it.
            if place > 0 && furthest == place {
                shared.push(*group);
            }
            let mut stack = vec![*group];
            while let Some(at) = stack.pop() {
                for next in self.next(at) {
                    match places.get(&next) {
                        Some(place) => furthest = furthest.max(*place),
                        None if seen.insert(next) => stack.push(next),
                        None => {}
                    }
                }
            }
        }
        shared
    }

    /// Counts the routes that never visit a group twice.
    fn count(&self, from: Ix, keep_counting: &mut dyn FnMut() -> bool) -> (u32, bool) {
        let mut total = 0;
        let mut on_route = HashSet::from([from]);
        let mut stack: Vec<(Ix, Vec<Ix>)> = vec![(from, self.next(from).collect())];
        let mut looked: u32 = 0;
        while let Some((group, left)) = stack.last_mut() {
            looked = looked.wrapping_add(1);
            if looked.is_multiple_of(1024) && !keep_counting() {
                return (total, true);
            }
            let Some(next) = left.pop() else {
                on_route.remove(group);
                stack.pop();
                continue;
            };
            if next == self.to {
                if total == COUNTED {
                    return (total, true);
                }
                total += 1;
            } else if on_route.insert(next) {
                stack.push((next, self.next(next).collect()));
            }
        }
        (total, false)
    }
}
