//! What people paste from an alert, a log, or a terminal, and which names are in it.
//!
//! An alert says `payment-prod/payment-7d9f8b6c5d-x2x9k`, and that pod may be gone for hours. The workload it belonged to
//! is still there, and that is what someone wants to find.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    net::IpAddr,
};

use crate::{
    graph::{Graph, Group, Ix},
    ids::SourceId,
    text::{search_form, search_words},
};

/// Nobody has so many names in one line, and every one of them is looked for.
const MOST_NAMES: usize = 60;
/// A text with more words than this is a sentence, and not a name with a mistake in it.
const MOST_WORDS: usize = 8;

/// What a name stands for, as far as the text says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Anything,
    /// Whatever pods belong to: the text names a pod, or only cutting off its last parts led to this name.
    Workload,
    /// One kind of Kubernetes, such as `Service`.
    Kind(&'static str),
}

impl Sort {
    /// What `pod`, `svc`, or `deployment.apps` says about the name that belongs to it.
    pub(crate) fn read(word: &str) -> Option<Self> {
        let word = word.split('.').next().unwrap_or_default().to_lowercase();
        Some(match word.as_str() {
            "po" | "pod" | "pods" | "rs" | "replicaset" | "replicasets" | "container" | "containers" => Sort::Workload,
            "cj" | "cronjob" | "cronjobs" => Sort::Kind("CronJob"),
            "deploy" | "deployment" | "deployments" => Sort::Kind("Deployment"),
            "ds" | "daemonset" | "daemonsets" => Sort::Kind("DaemonSet"),
            "gateway" | "gateways" => Sort::Kind("Gateway"),
            "httproute" | "httproutes" => Sort::Kind("HTTPRoute"),
            "ing" | "ingress" | "ingresses" => Sort::Kind("Ingress"),
            "job" | "jobs" => Sort::Kind("Job"),
            "no" | "node" | "nodes" => Sort::Kind("Node"),
            "persistentvolumeclaim" | "persistentvolumeclaims" | "pvc" => Sort::Kind("PersistentVolumeClaim"),
            "service" | "services" | "svc" => Sort::Kind("Service"),
            "statefulset" | "statefulsets" | "sts" => Sort::Kind("StatefulSet"),
            _ => return None,
        })
    }

    pub(crate) fn fits(self, group: &Group) -> bool {
        match self {
            Sort::Anything => true,
            Sort::Workload => group.asset_type.is_workload(),
            Sort::Kind(kind) => group.asset_type.kubernetes_kind() == Some(kind),
        }
    }
}

/// Whether what follows such a word is a namespace.
fn is_place(word: &str) -> bool {
    matches!(word, "namespace" | "namespaces" | "exported_namespace" | "ns")
}

/// Whether what follows such a word is a cluster: `cluster`, `cluster_name`, `k8s_cluster`, or `kube_cluster_name`.
fn is_cluster(word: &str) -> bool {
    let word = word.trim_end_matches("_name");
    word == "cluster" || word.ends_with("_cluster")
}

/// Labels of an alert that say how it was found, and not what it is about.
fn is_about_the_alert(key: &str) -> bool {
    matches!(
        key,
        "alertname"
            | "container"
            | "container_id"
            | "endpoint"
            | "image"
            | "image_id"
            | "job"
            | "phase"
            | "prometheus"
            | "reason"
            | "severity"
            | "uid"
    )
}

/// One thing that a text can mean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meant {
    /// In its search form.
    pub name: String,
    pub sort: Sort,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pasted {
    /// What the text talks about, the clearest first. Of each one, the first name that exists is meant: the pod itself,
    /// or else the workload that such a pod belongs to.
    pub mentions: Vec<Vec<Meant>>,
    /// Every part that could be a namespace, or a source.
    pub parts: Vec<String>,
    /// Whether the text says in which namespace the name is, even if petak does not know that one.
    pub says_where: bool,
    /// What the labels say about the cluster, in the search form.
    pub clusters: Vec<String>,
    /// Everything that could be a host name or an IP address, without the port.
    pub hosts: Vec<String>,
}

/// Letters and digits that Kubernetes uses for the end of a name. There is no vowel, so that they never make a word.
fn is_random(part: &str) -> bool {
    part.chars().all(|letter| "bcdfghjklmnpqrstvwxz2456789".contains(letter))
}

/// Whether Kubernetes made up this last part of a name: `x2x9k`, `7d9f8b6c5d`, `29384750`, or the `0` of a StatefulSet.
fn is_made_up(part: &str) -> bool {
    let has_digit = part.chars().any(|letter| letter.is_ascii_digit());
    match part.len() {
        0 => false,
        _ if part.chars().all(|letter| letter.is_ascii_digit()) => true,
        4 => has_digit && is_random(part),
        5..=10 => is_random(part),
        _ => false,
    }
}

/// The name itself, and then without the one or two parts that Kubernetes adds for every pod.
fn with_owners(name: &str, sort: Sort) -> Vec<(&str, Sort)> {
    let mut names = vec![(name, sort)];
    let mut rest = name;
    for _ in 0..2 {
        match rest.rsplit_once('-') {
            Some((before, last)) if !before.is_empty() && is_made_up(last) => {
                names.push((before, Sort::Workload));
                rest = before;
            }
            Some(_) | None => break,
        }
    }
    names
}

/// The names that one part between slashes can mean: `payment-api.payment-prod.svc.cluster.local:8080`.
fn names_in(part: &str, sort: Sort) -> Vec<(&str, Sort)> {
    let host = part.split(':').next().unwrap_or_default();
    let mut names = vec![(host, sort)];
    let labels: Vec<&str> = host.split('.').collect();
    if let [first, second, rest @ ..] = labels.as_slice() {
        let service = Sort::Kind("Service");
        let is_service = rest.first() == Some(&"svc");
        names.extend(with_owners(first, if is_service { service } else { sort }));
        // `pg-0.pg.data.svc`: a pod, and then the Service in front of it.
        if rest.iter().skip(1).any(|label| *label == "svc") {
            names.extend(with_owners(second, service));
        }
    } else {
        names.extend(with_owners(host, sort));
    }
    names
}

fn is_end(letter: char) -> bool {
    letter.is_whitespace() || "\"'`=,;|<>()[]{}".contains(letter)
}

struct Word<'t> {
    text: &'t str,
    /// In `pod="payment-0"` and in `pod: payment-0`, `payment-0` belongs to the key `pod`.
    key: Option<String>,
    /// It is such a key itself, and so the name of nothing.
    is_label: bool,
}

fn words(text: &str) -> Vec<Word<'_>> {
    let mut found: Vec<Word<'_>> = Vec::new();
    let mut is_key = false;
    for piece in text.split_inclusive(is_end) {
        let body = piece.strip_suffix(is_end).unwrap_or(piece);
        let word = body.trim_matches(|letter: char| !letter.is_alphanumeric());
        if word.is_empty() {
            is_key |= body.contains(':');
        } else {
            let key = found.last().filter(|_| is_key).map(|before| before.text.to_lowercase());
            // `pod: payment-0`. Any other word in front of a colon can be the name of something that has a problem.
            if let (Some(key), Some(before)) = (&key, found.last_mut()) {
                before.is_label |=
                    Sort::read(key).is_some() || is_place(key) || is_cluster(key) || is_about_the_alert(key);
            }
            found.push(Word { text: word, key, is_label: false });
            is_key = body.ends_with(':');
        }
        // Not in `https://shop.example/cart?id=1`.
        let is_plain = |word: &str| word.chars().all(|letter| letter.is_alphanumeric() || letter == '_');
        if piece.ends_with('=')
            && let Some(last) = found.last_mut().filter(|last| is_plain(last.text))
        {
            (is_key, last.is_label) = (true, true);
        }
    }
    found
}

/// Finds the names in a pasted text.
pub fn read(text: &str) -> Pasted {
    let mut pasted = Pasted::default();
    let mut clear = Vec::new();
    let mut plain = Vec::new();
    for Word { text: word, key, is_label } in words(text) {
        if is_label || key.as_deref().is_some_and(is_about_the_alert) {
            continue;
        }
        if key.as_deref().is_some_and(is_cluster) {
            pasted.clusters.push(search_form(word));
            continue;
        }
        if key.as_deref().is_some_and(is_place) {
            pasted.says_where = true;
            pasted.parts.push(word.to_lowercase());
            continue;
        }
        // Of an address only the host is a name. What comes before an `@` is a login.
        let (path, is_address) = match word.split_once("://") {
            Some((_, rest)) => (rest.split(['/', '?', '#']).next().unwrap_or_default(), true),
            None => (word, false),
        };
        let path = path.rsplit('@').next().unwrap_or_default();
        let host = path.split('/').next().unwrap_or_default();
        // The colons of an IPv6 address are no port.
        let host = if host.parse::<IpAddr>().is_ok() { host } else { host.split(':').next().unwrap_or_default() };
        if host.contains(['.', ':']) {
            pasted.hosts.push(host.to_lowercase());
        }
        let segments: Vec<&str> = path.split('/').filter(|segment| !segment.is_empty()).collect();
        let several = segments.len() > 1;
        // `exported_pod` and `job_name` are the longer names of the same labels.
        let key = key.as_deref().map(|key| key.trim_start_matches("exported_").trim_end_matches("_name"));
        let mut names: Vec<Meant> = Vec::new();
        // The last part is the name, and the ones before it say where: `payment-prod/pod/payment-0`.
        for (place, segment) in segments.iter().enumerate().rev() {
            let before = place.checked_sub(1).and_then(|place| segments.get(place)).copied();
            if several && (Sort::read(segment).is_some() || is_place(&segment.to_lowercase())) {
                continue;
            }
            pasted.parts.extend(segment.split(['.', ':']).map(str::to_lowercase));
            if before.is_some_and(|before| is_place(&before.to_lowercase())) {
                pasted.says_where = true;
                continue;
            }
            pasted.says_where |= !names.is_empty() || segment.contains(".svc");
            let sort = before.or(key).and_then(Sort::read).unwrap_or(Sort::Anything);
            for (name, sort) in names_in(segment, sort) {
                let name = search_form(name);
                if !name.trim().is_empty() && !names.iter().any(|known| known.name == name) {
                    names.push(Meant { name, sort });
                }
            }
        }
        if names.is_empty() {
            continue;
        }
        let is_clear = is_address || word.contains(['-', '.', '/', ':', '_', '@']);
        if is_clear { &mut clear } else { &mut plain }.push(names);
    }
    let mut left = MOST_NAMES;
    for names in clear.into_iter().chain(plain) {
        if left < names.len() {
            break;
        }
        if !pasted.mentions.contains(&names) {
            left -= names.len();
            pasted.mentions.push(names);
        }
    }
    pasted.parts.retain(|part| !part.is_empty());
    pasted.parts.sort_unstable();
    pasted.parts.dedup();
    pasted
}

/// What a text is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// In the order of the text.
    pub groups: Vec<Ix>,
    /// The group that the text can only mean. It comes first.
    pub only: Option<Ix>,
}

/// The groups that are reached at an address in this text: `https://shop.example/cart`, or `10.0.3.17:9100`.
pub fn addressed(graph: &Graph, text: &str) -> Named {
    let pasted = read(text);
    let hosts = &pasted.hosts;
    if hosts.is_empty() {
        return Named::default();
    }
    // An Ingress can stand for every name in front of a dot.
    let is_at = |address: &str| {
        hosts.iter().any(|host| match address.strip_prefix("*.") {
            Some(rest) => host.split_once('.').is_some_and(|(_, name)| name == rest),
            None => host == address,
        })
    };
    let mut found: Vec<Ix> = graph
        .groups()
        .filter(|(_, group)| group.addresses.iter().any(|address| is_at(address)))
        .map(|(ix, _)| ix)
        .collect();
    // Every cluster gives its Services addresses from the same few ranges.
    let sources = Sources::said(graph, &pasted, &HashSet::new());
    let is_there = |ix: &Ix| graph.group(*ix).is_some_and(|group| sources.has_cluster_of(graph, group));
    if found.iter().any(is_there) {
        found.retain(is_there);
    }
    found.sort_by_key(|ix| (!graph.is_live(*ix), *ix));
    let only = found.first().copied().filter(|one| found.len() == 1 && is_there(one));
    Named { groups: found, only }
}

/// The groups that a pasted text names. `names` holds the search form of the name of every group.
pub fn named<'n>(graph: &Graph, names: impl IntoIterator<Item = (Ix, &'n str)>, text: &str) -> Named {
    let pasted = read(text);
    // For every name: the mentions it is in, and its place there.
    let mut wanted: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    for (mention, names) in pasted.mentions.iter().enumerate() {
        for (place, meant) in names.iter().enumerate() {
            wanted.entry(&meant.name).or_default().push((mention, place));
        }
    }
    let mut found: Vec<(usize, Vec<Ix>)> = vec![(usize::MAX, Vec::new()); pasted.mentions.len()];
    let mut places: HashSet<&str> = HashSet::new();
    for (ix, name) in names {
        let namespace = graph.group(ix).and_then(|group| group.namespace.as_deref());
        places.extend(namespace.filter(|name| pasted.parts.iter().any(|part| part == name)));
        for (mention, place) in wanted.get(name).into_iter().flatten() {
            let Some((best, groups)) = found.get_mut(*mention) else { continue };
            if place < best {
                (*best, *groups) = (*place, vec![ix]);
            } else if place == best {
                groups.push(ix);
            }
        }
    }
    // The text may also say where: `staging/payment` is not the one in production. When petak does not know the place,
    // it shows what has the name, but it does not claim that this is it.
    let sources = Sources::said(graph, &pasted, &places);
    let is_there = |ix: &Ix| {
        let Some(group) = graph.group(*ix) else { return false };
        let is_in_place = group.namespace.as_deref().is_none_or(|name| match places.is_empty() {
            true => !pasted.says_where || !sources.in_path.is_empty(),
            false => places.contains(name),
        });
        is_in_place && sources.has(graph, group)
    };
    let mut groups: Vec<Ix> = Vec::new();
    let mut meant: Vec<Option<Ix>> = Vec::new();
    for (names, (place, mut mentioned)) in pasted.mentions.iter().zip(found) {
        if mentioned.iter().any(is_there) {
            mentioned.retain(is_there);
        }
        let sort = names.get(place).map_or(Sort::Anything, |name| name.sort);
        let fits = |ix: &Ix| graph.group(*ix).is_some_and(|group| sort.fits(group));
        if mentioned.iter().any(fits) {
            mentioned.retain(fits);
        }
        mentioned.sort_by_key(|ix| (!graph.is_live(*ix), *ix));
        let one = match mentioned.as_slice() {
            [] => continue,
            [one] => Some(*one),
            // A workload and the Service in front of it are one thing for whoever wrote this.
            several => graph.base_of(several),
        };
        meant.push(one.filter(is_there));
        for ix in one.into_iter().chain(mentioned) {
            if !groups.contains(&ix) {
                groups.push(ix);
            }
        }
    }
    let only = match meant.as_slice() {
        [Some(first), rest @ ..] if rest.iter().all(|other| *other == Some(*first)) => Some(*first),
        _ => None,
    };
    Named { groups, only }
}

/// The sources that a text names.
struct Sources {
    /// `Staging/payment`, or simply `payment staging`.
    in_path: BTreeSet<SourceId>,
    /// `cluster="staging"`.
    in_label: BTreeSet<SourceId>,
    /// There is such a label, there are several clusters, and petak knows none with this name.
    is_strange: bool,
}

impl Sources {
    fn said(graph: &Graph, pasted: &Pasted, namespaces: &HashSet<&str>) -> Self {
        let called = |names: &dyn Fn(&str) -> bool| -> BTreeSet<SourceId> {
            graph.sources().iter().filter(|source| names(&search_form(&source.name))).map(|source| source.id).collect()
        };
        // Most of the time, a part of a path is a namespace.
        let is_part = |name: &str| {
            pasted.parts.iter().any(|part| !namespaces.contains(part.as_str()) && search_form(part) == name)
        };
        let in_label = called(&|name| pasted.clusters.iter().any(|cluster| cluster == name));
        let clusters = graph.sources().iter().filter(|source| source.is_cluster).count();
        Self {
            in_path: called(&is_part),
            is_strange: in_label.is_empty() && !pasted.clusters.is_empty() && clusters > 1,
            in_label,
        }
    }

    /// Whether the text can mean this group.
    fn has(&self, graph: &Graph, group: &Group) -> bool {
        if self.in_path.is_empty() { self.has_cluster_of(graph, group) } else { self.in_path.contains(&group.source) }
    }

    /// Whether the labels can mean this group. An alert of a cluster can also be about a server that no cluster knows.
    fn has_cluster_of(&self, graph: &Graph, group: &Group) -> bool {
        let is_in_cluster = graph.source(group.source).is_some_and(|source| source.is_cluster);
        !is_in_cluster
            || if self.in_label.is_empty() { !self.is_strange } else { self.in_label.contains(&group.source) }
    }
}

/// The groups whose names are nearly what someone typed, the most alike first.
pub fn similar<'n>(names: impl IntoIterator<Item = (Ix, &'n str)>, text: &str, most: usize) -> Vec<Ix> {
    let words = search_words(text);
    if words.len() > MOST_WORDS {
        return Vec::new();
    }
    let speller = Speller::new(&words);
    let mut found: Vec<(usize, usize, Ix)> =
        names.into_iter().filter_map(|(ix, name)| Some((speller.mistakes_in(name)?, name.len(), ix))).collect();
    found.sort_unstable();
    found.into_iter().take(most).map(|(.., ix)| ix).collect()
}

/// How many letters are wrong, missing, or too many, or have changed places. Stops counting at `most + 1`.
fn mistakes(typed: &[char], name: &[char], most: usize) -> usize {
    if typed.len().abs_diff(name.len()) > most {
        return most + 1;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=name.len()).collect();
    for (i, letter) in typed.iter().enumerate() {
        let mut row = Vec::with_capacity(name.len() + 1);
        row.push(i + 1);
        for (j, other) in name.iter().enumerate() {
            let at = |list: &[usize], place: usize| list.get(place).copied().unwrap_or(usize::MAX - 1);
            let mut cost = (at(&last, j) + usize::from(letter != other)).min(at(&last, j + 1) + 1).min(at(&row, j) + 1);
            let swapped = i > 0 && j > 0 && typed.get(i - 1) == Some(other) && name.get(j - 1) == Some(letter);
            if swapped {
                cost = cost.min(at(&before, j - 1) + 1);
            }
            row.push(cost);
        }
        if row.iter().all(|cost| *cost > most) {
            return most + 1;
        }
        before = last;
        last = row;
    }
    last.last().copied().unwrap_or_default()
}

/// Compares names with what someone typed.
struct Speller {
    words: Vec<Vec<char>>,
}

impl Speller {
    /// `typed` is what someone typed, as separate words.
    fn new(typed: &[String]) -> Self {
        Self { words: typed.iter().map(|word| word.chars().collect()).collect() }
    }

    /// How many mistakes someone made who meant this name. `None` when they meant something else. `name` is in its
    /// search form, and it may have more words than the text, or more letters at the end of a word.
    fn mistakes_in(&self, name: &str) -> Option<usize> {
        let parts: Vec<Vec<char>> = name.split_whitespace().map(|part| part.chars().collect()).collect();
        let mut sum = 0;
        for word in &self.words {
            // Short words are too much alike.
            let most = match word.len() {
                0..=3 => 0,
                4..=7 => 1,
                _ => 2,
            };
            let best = parts
                .iter()
                .map(|part| {
                    let start = part.get(..word.len().min(part.len())).unwrap_or_default();
                    mistakes(word, part, most).min(mistakes(word, start, most))
                })
                .min()?;
            if best > most {
                return None;
            }
            sum += best;
        }
        Some(sum)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<Vec<String>> {
        let names = |mention: Vec<Meant>| mention.into_iter().map(|meant| meant.name).collect();
        read(text).mentions.into_iter().map(names).collect()
    }

    fn first(text: &str) -> Vec<String> {
        all(text).into_iter().next().unwrap_or_default()
    }

    #[test]
    fn a_pod_leads_to_its_workload() {
        for (pod, workload) in [
            ("payment-7d9f8b6c5d-x2x9k", "payment"),
            ("payment-7d9f-2cf5x", "payment"),
            ("node-exporter-bcdfg", "node exporter"),
            ("pg-transactions-0", "pg transactions"),
            ("nightly-report-29384750-kq7zt", "nightly report"),
        ] {
            let names = first(pod);
            assert_eq!(names[0], search_form(pod), "the pod itself comes first");
            assert!(names.contains(&workload.to_owned()), "{pod}: {names:?}");
        }
        // These are names that people gave. Nothing is cut off.
        for name in ["legacy-fraud-vm", "db01", "payment-v2", "checkout-api", "web-http"] {
            assert_eq!(first(name), [search_form(name)]);
        }
    }

    #[test]
    fn addresses_and_paths_lead_to_a_name() {
        for (text, name) in [
            ("payment-prod/payment-7d9f8b6c5d-x2x9k", "payment"),
            ("pod/payment", "payment"),
            ("payment-prod/deployment.apps/payment", "payment"),
            ("payment-api.payment-prod.svc.cluster.local:8080", "payment api"),
            ("payment-api.payment-prod", "payment api"),
            ("https://user:secret@payment-api:8443/pay?id=1", "payment api"),
            ("legacy-fraud-vm.corp.example", "legacy fraud vm"),
            ("node-01:9100", "node 01"),
            ("root@legacy-fraud-vm", "legacy fraud vm"),
            ("pod=\"payment-7d9f8b6c5d-x2x9k\"", "payment"),
            ("«payment»,", "payment"),
        ] {
            assert!(all(text).iter().any(|names| names.contains(&name.to_owned())), "{text}: {:?}", all(text));
        }
        let service = first("pg-0.pg.data-prod.svc.cluster.local");
        assert!(service.contains(&"pg".to_owned()), "{service:?}");
        assert!(all("https://user:secret@payment-api:8443/pay").iter().flatten().all(|name| !name.contains("secret")));
    }

    #[test]
    fn a_whole_alert_can_be_pasted() {
        let text = "[FIRING:1] KubePodCrashLooping: Pod payment-prod/payment-7d9f8b6c5d-x2x9k (payment) is waiting";
        let mentions = all(text);
        assert_eq!(mentions[0], ["firing"]);
        assert!(mentions[1].contains(&"payment".to_owned()), "{mentions:?}");
        assert!(read(text).parts.contains(&"payment-prod".to_owned()));
        assert!(mentions.iter().any(|names| names == &["kubepodcrashlooping"]));
        // A very long text ends the search, and not the server.
        let long = "word-".repeat(50) + &" some-name-1x2y3".repeat(5000);
        assert!(read(&long).mentions.iter().map(Vec::len).sum::<usize>() <= MOST_NAMES);
        for odd in ["", " ", "://", "@@@", "///", "...", "-", "a/b/c/d", "::", "\u{1f600}", "é-0"] {
            read(odd);
        }
    }

    #[test]
    fn the_labels_of_an_alert_say_what_they_are() {
        let sorts = |text: &str| -> Vec<(String, Sort)> {
            read(text)
                .mentions
                .into_iter()
                .filter_map(|mention| mention.into_iter().next_back())
                .map(|meant| (meant.name, meant.sort))
                .collect()
        };
        let labels = "alertname=\"KubePodNotReady\", cluster=\"eu\", container=\"proxy\", job=\"kube-state-metrics\", \
            namespace=\"shop\", pod=\"payment-7d9f8b6c5d-x2x9k\", severity=\"critical\"";
        assert_eq!(sorts(labels), [("payment".to_owned(), Sort::Workload)]);
        assert!(read(labels).says_where && read(labels).parts.contains(&"shop".to_owned()));
        for (text, name, sort) in [
            ("service: payment", "payment", Sort::Kind("Service")),
            ("svc/payment", "payment", Sort::Kind("Service")),
            ("statefulset = pg", "pg", Sort::Kind("StatefulSet")),
            ("job_name=\"nightly-report\"", "nightly report", Sort::Kind("Job")),
            ("exported_pod=\"payment\"", "payment", Sort::Workload),
            ("payment.shop.svc:80", "payment", Sort::Kind("Service")),
            ("deployment.apps/payment", "payment", Sort::Kind("Deployment")),
            ("payment", "payment", Sort::Anything),
        ] {
            assert_eq!(sorts(text), [(name.to_owned(), sort)], "{text}");
        }
        // The path that the API of Kubernetes uses.
        let path = read("/api/v1/namespaces/shop/pods/payment-7d9f8b6c5d-x2x9k");
        assert!(path.says_where && path.mentions[0].iter().all(|meant| meant.name != "shop"), "{path:?}");
    }

    #[test]
    fn a_few_wrong_letters_are_forgiven() {
        let mistakes = |typed: &str, name: &str| Speller::new(&search_words(typed)).mistakes_in(&search_form(name));
        assert_eq!(mistakes("paymnet", "payment"), Some(1));
        assert_eq!(mistakes("paymnet api", "payment-api"), Some(1));
        assert_eq!(mistakes("legacy-frud", "legacy-fraud-vm"), Some(1));
        assert_eq!(mistakes("chekout", "checkout-api"), Some(1));
        assert_eq!(mistakes("transacions", "pg-transactions"), Some(1));
        assert_eq!(mistakes("payment", "payment"), Some(0));
        // Short words and other words are not the same thing.
        assert_eq!(mistakes("app", "api"), None);
        assert_eq!(mistakes("refund", "payment"), None);
        assert_eq!(mistakes("kafka", "redis-session"), None);
        assert_eq!(mistakes("payment zebra", "payment-api"), None);
    }
}
