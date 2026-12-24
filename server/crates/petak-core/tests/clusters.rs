//! Several clusters with the same names in them, and teams with more applications than a map can show.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use petak_core::{
    calls::CallSuggester,
    graph::{EdgeInput, Graph, GraphInput, GroupInput, HostingInput, Ix, SourceInput},
    ids::{AssetId, EdgeId, SourceId},
    impact::Holds,
    paste::{addressed, named},
    refer::Lead,
    text::search_form,
    types::{AssetType, EdgeKind},
    view::{LIMIT, Part, View},
};
use uuid::Uuid;

#[derive(Default)]
struct Town {
    input: GraphInput,
}

impl Town {
    /// Names that end with `.csv` are files.
    fn new(sources: &[&str]) -> Self {
        let source = |(number, name): (usize, &&str)| SourceInput {
            // The other way round than their names, because the order must not depend on it.
            id: SourceId(Uuid::from_u128(900 - number as u128)),
            name: name.trim_end_matches(".csv").to_owned(),
            is_cluster: !name.ends_with(".csv"),
        };
        Self {
            input: GraphInput { sources: sources.iter().enumerate().map(source).collect(), ..GraphInput::default() },
        }
    }

    /// Adds `namespace/name`, or only `name`, and says what it is called.
    fn add(&mut self, source: &str, path: &str, kind: &str) -> AssetId {
        let source = self.input.sources.iter().find(|one| one.name == source).unwrap().id;
        let (namespace, name) = path.split_once('/').map_or((None, path), |(place, name)| (Some(place), name));
        // Not in the order in which they are added.
        let id = AssetId(Uuid::from_u128(self.input.groups.len() as u128 * 7919 % 10_007 + 1));
        self.input.groups.push(GroupInput {
            id,
            source,
            name: name.to_owned(),
            asset_type: AssetType::from_text(kind),
            technology: None,
            namespace: namespace.map(str::to_owned),
            team: None,
            members: if kind == "deployment" { 3 } else { 0 },
            missing_members: 0,
            missing_since: None,
            apps: Vec::new(),
            part_of: None,
            calls_known: false,
            addresses: Vec::new(),
            wanted: petak_core::snapshot::Wanted::Unknown,
        });
        id
    }

    fn call(&mut self, from: AssetId, to: AssetId) {
        self.connect(from, to, EdgeKind::Calls);
    }

    fn uses(&mut self, from: AssetId, to: AssetId) {
        self.connect(from, to, EdgeKind::Uses);
    }

    fn connect(&mut self, from: AssetId, to: AssetId, kind: EdgeKind) {
        let id = EdgeId(Uuid::from_u128(self.input.edges.len() as u128 + 1));
        self.input.edges.push(EdgeInput { id, from, to, kind, flows: Vec::new() });
    }

    /// A Deployment, with a Service of the same name in front of it.
    fn application(&mut self, source: &str, path: &str) -> (AssetId, AssetId) {
        let (service, workload) = (self.add(source, path, "kubernetes-service"), self.add(source, path, "deployment"));
        self.call(service, workload);
        (service, workload)
    }

    fn graph(&self) -> Graph {
        Graph::build(self.input.clone())
    }
}

fn view(graph: &Graph, part: Option<&Part>, selected: Option<Ix>) -> (Vec<String>, usize) {
    let holds: Vec<Holds> = graph.all_holds();
    let View { buildings, lines } = graph.view(None, part, selected, &holds);
    assert!(buildings.len() <= LIMIT);
    (buildings.iter().map(|building| graph.part_name(building)).collect(), lines.len())
}

#[test]
fn equal_names_are_told_apart_by_where_they_are() {
    let mut town = Town::new(&["Staging", "Production", "Servers.csv"]);
    let (_, production) = town.application("Production", "shop/payment");
    let staging = town.add("Staging", "shop/payment", "deployment");
    let server = town.add("Servers", "payment", "server");
    let cart = town.application("Production", "shop/cart").1;
    let redis =
        [town.add("Production", "shop/redis", "statefulset"), town.add("Production", "tools/redis", "statefulset")];
    let nodes = [town.add("Production", "node-1", "node"), town.add("Staging", "node-1", "node")];
    let graph = town.graph();
    let at = |id: AssetId| graph.find(id).unwrap();
    let within = |id: AssetId| graph.within(at(id)).unwrap_or_default();

    assert_eq!([production, staging, server].map(within), ["shop, Production", "shop, Staging", "Servers"]);
    assert_eq!(within(cart), "", "the Service in front of it is at the same place");
    assert_eq!(redis.map(within), ["shop", "tools"]);
    assert_eq!(nodes.map(within), ["Production", "Staging"]);

    assert_eq!(graph.full_name(at(staging)), "payment (shop, Staging)");
    assert_eq!(graph.names(&[at(staging), at(cart)]), ["payment", "cart"], "in this list there is only one");
    assert_eq!(graph.names(&nodes.map(at)), ["node-1 (Production)", "node-1 (Staging)"]);
    // Whoever is called reads a name once for every place, and not for every part of an application.
    let everything: Vec<Ix> = graph.groups().map(|(ix, _)| ix).collect();
    assert_eq!(graph.by_name_once(&everything).len(), 8);
    assert_eq!(graph.base_of(&[at(production), at(staging)]), None);

    // IDs are different in every database, and the order of equal names must not be.
    let order: Vec<String> = everything.iter().map(|ix| graph.full_name(*ix)).collect();
    let mut other = Town { input: town.input.clone() };
    for (number, group) in other.input.groups.iter_mut().enumerate() {
        group.id = AssetId(Uuid::from_u128(5000 - number as u128));
    }
    let other = other.graph();
    assert_eq!(other.groups().map(|(ix, _)| other.full_name(ix)).collect::<Vec<_>>(), order);
}

#[test]
fn one_cluster_can_be_looked_at_alone() {
    let mut town = Town::new(&["Production", "Staging", "Servers.csv"]);
    let database = town.add("Servers", "old-db", "server");
    let mut pairs = Vec::new();
    for source in ["Production", "Staging"] {
        let (service, workload) = town.application(source, "shop/payment");
        let node = town.add(source, "node-1", "node");
        town.call(workload, database);
        town.input.hostings.push(HostingInput { group: workload, hosts: vec![node], members: 3 });
        pairs.push((service, workload, node));
    }
    let graph = town.graph();
    let staging = graph.sources().iter().find(|source| &*source.name == "Staging").unwrap().id;
    let alone = graph.only(staging);
    // It is the same as if the other cluster had never been connected.
    let mut without = Town { input: town.input.clone() };
    let production = without.input.sources.iter().find(|source| source.name == "Production").unwrap().id;
    without.input.groups.retain(|group| group.source != production);
    let without = without.graph();
    let shown = |graph: &Graph| {
        let name = |ix: Ix| graph.full_name(ix);
        let groups: Vec<String> = graph.groups().map(|(ix, _)| name(ix)).collect();
        let links: Vec<_> = graph.links().iter().map(|link| (name(link.from), name(link.to))).collect();
        let holds: Vec<Holds> = graph.all_holds();
        (groups, links, holds, graph.owned_by(None).len(), graph.assets(), graph.weak_spots(&graph.all_holds()).len())
    };
    assert_eq!(shown(&alone), shown(&without));
    assert_eq!(shown(&alone).0, ["node-1", "old-db", "payment", "payment"], "nobody has to be told apart here");
    // The node and the old server hold up what is left, and nothing else.
    let holds = |graph: &Graph, id: AssetId| graph.all_holds()[graph.place(graph.find(id).unwrap())].groups;
    assert_eq!((holds(&graph, database), holds(&alone, database), holds(&alone, pairs[1].2)), (4, 2, 2));
    assert_eq!(alone.find(pairs[0].1), None);
    assert_eq!(shown(&alone.only(staging)), shown(&alone));
}

#[test]
fn an_alert_says_which_cluster_it_means() {
    let mut town = Town::new(&["Production EU", "Staging", "Servers.csv"]);
    for source in ["Production EU", "Staging"] {
        town.application(source, "shop/payment");
        town.input.groups.last_mut().unwrap().addresses = vec!["10.96.0.7".to_owned()];
    }
    town.application("Staging", "shop/report");
    town.add("Servers", "old-vm", "server");
    let graph = town.graph();
    let names: Vec<(Ix, String)> = graph.groups().map(|(ix, group)| (ix, search_form(&group.name))).collect();
    let ask = |text: &str| {
        let found = named(&graph, names.iter().map(|(ix, name)| (*ix, name.as_str())), text);
        (found.groups.iter().map(|ix| graph.full_name(*ix)).collect::<Vec<_>>(), found.only.is_some())
    };
    let pod = "namespace=\"shop\", pod=\"payment-7d9f8b6c5d-x2x9k\"";
    let both = vec!["payment (Production EU)".to_owned(), "payment (Staging)".to_owned()];
    assert_eq!(ask(pod), (both.clone(), false));
    for (cluster, name) in [("staging", "payment (Staging)"), ("production-eu", "payment (Production EU)")] {
        for label in ["cluster", "k8s_cluster_name", "exported_cluster"] {
            assert_eq!(
                ask(&format!("{label}=\"{cluster}\", {pod}")),
                (vec![name.to_owned()], true),
                "{label} {cluster}"
            );
        }
    }
    // Written as a path.
    for text in ["staging/payment", "Staging/shop/payment", "staging/deployment/payment-7d9f8b6c5d-x2x9k"] {
        let (names, is_sure) = ask(text);
        assert!(is_sure && names.iter().all(|name| name == "payment (Staging)"), "{text}: {names:?}");
    }
    // A cluster that petak does not know. What it has is shown, but nobody is sent there.
    assert_eq!(ask(&format!("cluster=\"us\", {pod}")), (both, false));
    assert_eq!(ask("cluster=\"us\", pod=\"report-7d9f8b6c5d-x2x9k\""), (vec!["report".to_owned()], false));
    assert_eq!(ask("cluster=\"production-eu\", pod=\"report-7d9f8b6c5d-x2x9k\""), (vec!["report".to_owned()], false));
    // The monitoring of a cluster also watches servers outside of it.
    assert_eq!(ask("cluster=\"staging\", instance=\"old-vm:9100\""), (vec!["old-vm".to_owned()], true));

    let there = |text: &str| {
        let found = addressed(&graph, text);
        (found.groups.iter().map(|ix| graph.full_name(*ix)).collect::<Vec<_>>(), found.only.is_some())
    };
    assert_eq!(there("dial tcp 10.96.0.7:5432").0.len(), 2);
    assert_eq!(there("cluster=\"staging\" dial tcp 10.96.0.7:5432"), (vec!["payment (Staging)".to_owned()], true));

    // With one cluster there is nothing to choose, whatever the alert calls it.
    let mut town = Town::new(&["Kubernetes"]);
    town.application("Kubernetes", "shop/payment");
    let graph = town.graph();
    let names = graph.groups().map(|(ix, _)| (ix, "payment"));
    assert!(named(&graph, names, &format!("cluster=\"us\", {pod}")).only.is_some());
}

#[test]
fn a_crowded_map_shows_applications_before_it_combines_anything() {
    let mut town = Town::new(&["Kubernetes"]);
    let apps: Vec<_> = (0..25).map(|number| town.application("Kubernetes", &format!("shop/app-{number:02}"))).collect();
    // Two of them have more: a claim, and a Service that nobody calls. One claim is shared, so it belongs to nobody.
    for app in [apps[1].1, apps[2].1] {
        let number = town.input.groups.len();
        let claim = town.add("Kubernetes", &format!("shop/data-{number}"), "persistent-volume-claim");
        town.uses(app, claim);
        let inside = town.add("Kubernetes", &format!("shop/inside-{number}"), "kubernetes-service");
        town.call(inside, app);
    }
    let shared = town.add("Kubernetes", "shop/shared", "persistent-volume-claim");
    town.uses(apps[1].1, shared);
    town.uses(apps[2].1, shared);
    // app-00 needs all the others.
    for (service, _) in &apps[1..] {
        town.call(apps[0].1, *service);
    }
    let graph = town.graph();
    let (names, lines) = view(&graph, None, None);
    assert_eq!(names.len(), 26, "every application is one building: {names:?}");
    assert_eq!((names[0].as_str(), names[25].as_str(), lines), ("app-00", "shared", 26));

    // What is selected stands for itself, and so does everything around it.
    let selected = graph.find(apps[3].1).unwrap();
    let (names, _) = view(&graph, None, Some(selected));
    assert_eq!(names.iter().filter(|name| *name == "app-03").count(), 2, "the workload and its Service");
    assert_eq!(names.len(), 27);
}

#[test]
fn one_large_namespace_does_not_become_one_building() {
    let mut town = Town::new(&["Kubernetes"]);
    let mut before = None;
    for number in 0..60 {
        let (service, workload) = town.application("Kubernetes", &format!("shop/app-{number:02}"));
        // Every one is called by the one before it, so the last ones hold up the most.
        if let Some(before) = before.replace(workload) {
            town.call(before, service);
        }
    }
    let graph = town.graph();
    let namespace: Part = "ns:shop".parse().unwrap();
    for part in [None, Some(&namespace)] {
        let (names, _) = view(&graph, part, None);
        assert_eq!(names.len(), LIMIT);
        assert!(names.contains(&"app-59".to_owned()) && !names.contains(&"app-00".to_owned()));
        assert!(names.contains(&"Everything else".to_owned()));
    }

    // With other namespaces next to it, the least important ones give way first.
    for number in 0..12 {
        town.application("Kubernetes", &format!("tools/tool-{number}"));
        town.add("Kubernetes", &format!("batch/job-{number}"), "cronjob");
    }
    let (names, _) = view(&town.graph(), None, None);
    assert!(names.contains(&"24 groups in tools".to_owned()) || !names.iter().any(|name| name.starts_with("tool-")));
    assert!(names.contains(&"app-59".to_owned()), "{names:?}");
}

#[test]
fn the_same_namespace_of_two_clusters_is_two_things() {
    let mut town = Town::new(&["Staging", "Production"]);
    for source in ["Production", "Staging"] {
        for number in 0..8 {
            for place in ["cart", "data", "shop", "tools", "web", "zoo"] {
                town.application(source, &format!("{place}/{place}-{number}"));
            }
        }
    }
    let graph = town.graph();
    let (names, _) = view(&graph, None, None);
    let combined: Vec<&String> = names.iter().filter(|name| name.contains(" in ")).collect();
    assert!(combined.iter().any(|name| *name == "16 groups in cart, Production"), "{names:?}");
    assert!(combined.iter().any(|name| *name == "16 groups in cart, Staging"), "{names:?}");

    // Only the inside of one of them opens.
    let view = graph.view(None, None, None, &[]);
    let one = view.buildings.iter().find(|one| graph.part_name(one) == "16 groups in cart, Staging").unwrap();
    let part = one.part.clone().unwrap();
    assert_eq!(part.to_string().parse::<Part>(), Ok(part.clone()));
    let inside = graph.contents(None, Some(&part)).own;
    assert_eq!(inside.len(), 16);
    assert!(inside.iter().all(|ix| graph.within(*ix).is_some_and(|place| place == "Staging")));
    // An older link without the source still shows both.
    assert_eq!(graph.contents(None, Some(&"ns:cart".parse().unwrap())).own.len(), 32);
    for wrong in ["ns", "ns@x:cart", "loose:x", "rest@", "near:x", ""] {
        assert!(wrong.parse::<Part>().is_err(), "{wrong}");
    }
}

#[test]
fn a_file_can_say_where_the_other_end_is() {
    let mut town = Town::new(&["Production EU", "Staging", "Servers.csv"]);
    let mut all = Vec::new();
    for (source, place) in [("Production EU", "shop"), ("Production EU", "tools"), ("Staging", "shop")] {
        all.push(town.application(source, &format!("{place}/payment")).1);
    }
    let cart = town.application("Staging", "shop/cart").1;
    let odd = town.add("Servers", "a/b", "server");
    let graph = town.graph();
    let to = |id: AssetId| Lead::To(graph.find(id).unwrap());
    // A workload and the Service in front of it are one thing.
    assert_eq!(graph.refer("cart", None), to(cart));
    assert_eq!(graph.refer("a/b", None), to(odd), "a name can have a slash itself");
    for (written, id) in [
        ("tools/payment", all[1]),
        ("staging/payment", all[2]),
        ("production-eu/shop/payment", all[0]),
        ("Staging/deployment/payment", all[2]),
    ] {
        assert_eq!(graph.refer(written, None), to(id), "{written}");
    }
    for nothing in ["Cart", "shop/nobody", "nowhere/cart", "ingress/cart", "", "/", "cart/"] {
        assert_eq!(graph.refer(nothing, None), Lead::Nothing, "{nothing}");
    }
    let which = |written: &str| match graph.refer(written, None) {
        Lead::Several(all) => graph.which(&all),
        other @ (Lead::To(_) | Lead::Nothing) => panic!("{written}: {other:?}"),
    };
    assert_eq!(
        which("payment"),
        "3 places have something called payment: shop in Production EU, shop in Staging, and tools. Write the place in \
         front of it, as in Production-EU/shop/payment"
    );
    assert!(which("shop/payment").ends_with("as in Production-EU/shop/payment"));
    // A file already knows what is in it.
    let servers = graph.source(graph.group(graph.find(odd).unwrap()).unwrap().source).unwrap().id;
    assert_eq!(graph.refer("a/b", Some(servers)), Lead::Nothing);
}

#[test]
fn a_cluster_never_gets_the_database_of_another_one() {
    let mut town = Town::new(&["Production", "Staging"]);
    let mut stores = Vec::new();
    for source in ["Production", "Staging"] {
        town.application(source, "shop/checkout");
        stores.push(town.add(source, "shop/checkout-postgresql", "database"));
    }
    let graph = town.graph();
    let suggester = CallSuggester::new(&graph);
    for (ix, group) in graph.groups().filter(|(_, group)| group.asset_type.is_workload()) {
        let found: Vec<Ix> = suggester.suggest(ix).iter().map(|clue| clue.to).collect();
        let own = stores
            .iter()
            .filter_map(|id| graph.find(*id))
            .filter(|ix| graph.group(*ix).unwrap().source == group.source);
        assert_eq!(found, own.collect::<Vec<_>>(), "{}", graph.full_name(ix));
    }
}
