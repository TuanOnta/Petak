//! What people paste, and what petak finds in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use petak_core::{
    graph::{EdgeInput, Graph, GraphInput, GroupInput, Ix},
    ids::{AssetId, EdgeId, SourceId},
    paste::{addressed, named, similar},
    text::search_form,
    types::{AssetType, EdgeKind},
};
use uuid::Uuid;

/// Groups as `name` or `namespace/name`.
struct Town {
    inputs: Vec<GroupInput>,
    graph: Graph,
    names: Vec<String>,
}

impl Town {
    fn new(groups: &[&str]) -> Self {
        Self::at(&groups.iter().map(|name| (*name, &[][..])).collect::<Vec<_>>())
    }

    /// Every group with its addresses.
    fn at(groups: &[(&str, &[&str])]) -> Self {
        let group = |(number, (text, addresses)): (usize, &(&str, &[&str]))| {
            let (namespace, name) = text.split_once('/').map_or((None, *text), |(place, name)| (Some(place), name));
            GroupInput {
                source: SourceId(Uuid::nil()),
                id: AssetId(Uuid::from_u128(number as u128 + 1)),
                name: name.to_owned(),
                asset_type: AssetType::from_text("deployment"),
                technology: None,
                namespace: namespace.map(str::to_owned),
                team: None,
                members: 0,
                missing_members: 0,
                missing_since: None,
                apps: Vec::new(),
                part_of: None,
                calls_known: false,
                addresses: addresses.iter().map(|address| (*address).to_owned()).collect(),
                wanted: petak_core::snapshot::Wanted::Unknown,
            }
        };
        let inputs: Vec<GroupInput> = groups.iter().enumerate().map(group).collect();
        let graph = Graph::build(GraphInput { groups: inputs.clone(), ..GraphInput::default() });
        let names = graph.groups().map(|(_, group)| search_form(&group.name)).collect();
        Self { inputs, graph, names }
    }

    fn all(&self) -> impl Iterator<Item = (Ix, &str)> {
        self.graph.groups().map(|(ix, _)| ix).zip(self.names.iter().map(String::as_str))
    }

    fn show(&self, ix: Ix) -> String {
        let group = self.graph.group(ix).unwrap();
        group.namespace.as_ref().map_or_else(|| group.name.to_string(), |place| format!("{place}/{}", group.name))
    }

    /// What is found, and whether it can only be that.
    fn ask(&self, text: &str) -> (Vec<String>, bool) {
        let found = named(&self.graph, self.all(), text);
        (found.groups.iter().map(|ix| self.show(*ix)).collect(), found.only.is_some())
    }
}

#[test]
fn a_pod_that_is_gone_still_leads_to_its_workload() {
    let town = Town::new(&["shop/payment", "shop/payment-api", "tools/report", "old-vm"]);
    for text in [
        "payment-7d9f8b6c5d-x2x9k",
        "shop/payment-7d9f8b6c5d-x2x9k",
        "pod/payment-7d9f8b6c5d-x2x9k",
        "Pod shop/payment-7d9f8b6c5d-x2x9k restarted 5 times",
        "namespace=\"shop\", pod=\"payment-7d9f8b6c5d-x2x9k\", container=\"payment\"",
    ] {
        assert_eq!(town.ask(text), (vec!["shop/payment".to_owned()], true), "{text}");
    }
    assert_eq!(town.ask("http://payment-api.shop.svc.cluster.local:8080/pay").0, ["shop/payment-api"]);
    assert_eq!(town.ask("old-vm.corp.example:9100"), (vec!["old-vm".to_owned()], true));
    // Something that only sounds alike is not named.
    assert_eq!(town.ask("payments-7d9f8b6c5d-x2x9k"), (Vec::new(), false));
}

#[test]
fn the_place_decides_between_two_of_the_same_name() {
    let town = Town::new(&["shop/payment", "staging/payment", "staging/report", "old-vm"]);
    assert_eq!(town.ask("staging/payment-7d9f8b6c5d-x2x9k"), (vec!["staging/payment".to_owned()], true));
    assert_eq!(town.ask("payment-7d9f8b6c5d-x2x9k"), (vec!["shop/payment".into(), "staging/payment".into()], false));
    // There is no report in the shop. The other one is shown, but nobody is sent there.
    assert_eq!(town.ask("shop/report-0"), (vec!["staging/report".to_owned()], false));
    // petak does not even know this place.
    for text in ["prod-eu/report-0", "report.prod-eu.svc:80", "namespace=\"prod-eu\", pod=\"report-0\""] {
        assert_eq!(town.ask(text), (vec!["staging/report".to_owned()], false), "{text}");
    }
    // A server is in no namespace at all.
    assert_eq!(town.ask("staging/old-vm"), (vec!["old-vm".to_owned()], true));
}

/// Every application of a real cluster is several things with the same name.
fn cluster() -> Town {
    let things = [
        ("shop", "payment", "deployment"),
        ("shop", "payment", "kubernetes-service"),
        ("shop", "payment", "ingress"),
        ("staging", "payment", "deployment"),
        ("staging", "payment", "kubernetes-service"),
        ("data", "kafka", "statefulset"),
        ("data", "kafka", "kubernetes-service"),
        // Nothing connects these two. The Service chooses no pods.
        ("tools", "report", "cronjob"),
        ("tools", "report", "kubernetes-service"),
    ];
    let mut town = Town::at(&things.map(|(place, name, _)| (format!("{place}/{name}").leak() as &str, &[][..])));
    let id = |number: usize| AssetId(Uuid::from_u128(number as u128 + 1));
    let mut groups: Vec<GroupInput> = town.inputs.clone();
    for (group, (.., kind)) in groups.iter_mut().zip(things) {
        group.asset_type = AssetType::from_text(kind);
    }
    let calls = [(1, 0), (2, 1), (4, 3), (6, 5)];
    let edges = calls.into_iter().enumerate().map(|(number, (from, to))| EdgeInput {
        id: EdgeId(Uuid::from_u128(number as u128 + 1)),
        from: id(from),
        to: id(to),
        kind: EdgeKind::Calls,
        flows: Vec::new(),
    });
    town.graph = Graph::build(GraphInput { groups, edges: edges.collect(), ..GraphInput::default() });
    town.names = town.graph.groups().map(|(_, group)| search_form(&group.name)).collect();
    town
}

#[test]
fn an_application_is_one_thing_although_it_has_several_parts() {
    let town = cluster();
    let ask = |text: &str| {
        let found = named(&town.graph, town.all(), text);
        let kind = |ix: Ix| town.graph.group(ix).map(|group| group.asset_type.id()).unwrap().to_owned();
        (
            found.groups.iter().map(|ix| format!("{} {}", town.show(*ix), kind(*ix))).collect::<Vec<_>>(),
            found.only.is_some(),
        )
    };
    // A pod belongs to a workload, and never to the Service in front of it.
    for text in [
        "data/kafka-0",
        "kafka-0.kafka.data.svc.cluster.local:9092",
        "namespace=\"data\", pod=\"kafka-0\", job=\"kube-state-metrics\"",
        "statefulset/kafka",
    ] {
        assert_eq!(ask(text), (vec!["data/kafka statefulset".to_owned()], true), "{text}");
    }
    assert_eq!(ask("tools/report-29384750-kq7zt"), (vec!["tools/report cronjob".to_owned()], true));
    // The name alone means all of them, and the workload holds up the others.
    let (groups, only) = ask("shop/payment");
    assert_eq!((groups[0].as_str(), groups.len(), only), ("shop/payment deployment", 3, true));
    // Someone who says which part it is means that part.
    for text in ["svc/kafka", "kafka.data.svc:9092", "service=\"kafka\""] {
        assert_eq!(ask(text), (vec!["data/kafka kubernetes-service".to_owned()], true), "{text}");
    }
    // Two places, or two parts that have nothing to do with each other, stay two things.
    assert_eq!((ask("payment-7d9f8b6c5d-x2x9k").0.len(), ask("payment-7d9f8b6c5d-x2x9k").1), (2, false));
    assert_eq!((ask("tools/report").0.len(), ask("tools/report").1), (2, false));
}

#[test]
fn an_address_leads_to_whatever_is_there() {
    let town = Town::at(&[
        ("shop/ing-shop", &["shop.example", "www.shop.example"]),
        ("shop/ing-all", &["*.apps.example"]),
        ("node-01", &["10.0.3.17", "2001:db8::17"]),
        ("node-02", &["10.0.3.171"]),
        ("shop/payment", &[]),
    ]);
    let ask = |text: &str| -> Vec<String> {
        addressed(&town.graph, text).groups.into_iter().map(|ix| town.show(ix)).collect()
    };
    assert_eq!(ask("https://shop.example/cart?id=1"), ["shop/ing-shop"]);
    assert_eq!(ask("GET WWW.Shop.Example:443 failed"), ["shop/ing-shop"]);
    // The number of another node only starts the same way.
    assert_eq!(ask("10.0.3.17:9100"), ["node-01"]);
    assert_eq!(ask("dial tcp 10.0.3.171:5432: connection refused"), ["node-02"]);
    assert_eq!(ask("[2001:db8::17]:9100"), ["node-01"]);
    assert_eq!(ask("http://blog.apps.example"), ["shop/ing-all"]);
    for other in ["apps.example", "a.b.apps.example", "10.0.3.1", "payment", "shop.example.org", "1.2"] {
        assert!(ask(other).is_empty(), "{other}");
    }
}

#[test]
fn a_text_can_name_several_things() {
    let town = Town::new(&["shop/checkout", "shop/payment", "shop/ledger-api"]);
    let (groups, only) = town.ask("checkout cannot reach ledger-api:443 since 01:20");
    assert_eq!((groups, only), (vec!["shop/ledger-api".into(), "shop/checkout".into()], false));
}

#[test]
fn typing_mistakes_lead_to_the_nearest_names() {
    let town = Town::new(&["payment", "payment-api", "paperless", "refund", "legacy-fraud-vm"]);
    let ask =
        |text: &str| -> Vec<String> { similar(town.all(), text, 5).into_iter().map(|ix| town.show(ix)).collect() };
    assert_eq!(ask("paymnet"), ["payment", "payment-api"]);
    assert_eq!(ask("legacy frud"), ["legacy-fraud-vm"]);
    assert_eq!(ask("refnud"), ["refund"]);
    assert!(ask("kafka").is_empty());
    assert!(ask("xy").is_empty());
}
