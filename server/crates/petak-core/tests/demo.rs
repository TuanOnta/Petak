//! Every answer in `fixtures/demo/expected.json`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{Demo, list, strings, text};
use petak_core::{
    city::{NOBODY_SLOT, Place},
    graph::{FlowIx, Ix, TeamIx},
    impact::{Start, Walker},
    routes,
    suggest::Suggester,
    view::LIMIT,
};
use serde_json::Value;

#[test]
fn impact_and_best_view_of_every_group() {
    let demo = Demo::load();
    let expected = demo.expected["impact"].as_object().expect("impact");
    assert_eq!(expected.len(), demo.graph.len());
    let mut walker = Walker::new(&demo.graph);
    for (name, answer) in expected {
        let start = demo.at(name);
        let impact = walker.impact(Start::Group(start));
        let mut groups: Vec<String> = impact.groups.iter().map(|affected| demo.name(affected.group)).collect();
        groups.sort();
        assert_eq!(groups, strings(&answer["groups"]), "{name}");
        assert_eq!(impact.asset_count, answer["assetCount"].as_u64().expect("a number"), "{name}");
        let view = demo.graph.choose_view(start).open;
        let view = view.and_then(|team| demo.graph.team(team)).map(|team| demo.team_key(team.id).to_owned());
        assert_eq!(view.as_deref(), answer["bestView"].as_str(), "{name}");
    }
}

#[test]
fn routes_between_groups() {
    let demo = Demo::load();
    for answer in list(&demo.expected, "routes") {
        let (from, to) = (text(answer, "from"), text(answer, "to"));
        let found = routes::find(&demo.graph, demo.at(&from), demo.at(&to), &mut || true);
        let what = format!("{from} to {to}");
        assert_eq!(found.reversed, answer["reversed"].as_bool().expect("yes or no"), "{what}");
        // The fixture counts the asked direction only. We also return the routes that run the other way.
        let (shown, total) = if found.reversed { (Vec::new(), 0) } else { (found.routes.clone(), found.total) };
        let shown: Vec<Vec<String>> = shown.iter().map(|route| demo.names(route)).collect();
        let shortest: Vec<Vec<String>> = list(answer, "shortest").iter().map(strings).collect();
        assert_eq!(shown, shortest, "{what}");
        assert_eq!(Some(u64::from(total)), answer["total"].as_u64(), "{what}");
        assert!(!found.more_than);
        if found.reversed {
            let route = found.routes.first().expect("a route the other way");
            assert_eq!((route.first(), route.last()), (Some(&demo.at(&to)), Some(&demo.at(&from))));
        }
    }
}

#[test]
fn teams_to_call_come_nearest_first() {
    let demo = Demo::load();
    let impact = demo.graph.impact(Start::Group(demo.at("legacy-fraud-vm")));
    assert_eq!((impact.groups.len(), impact.asset_count), (13, 630));
    let teams: Vec<(String, u32, usize)> = impact
        .teams
        .iter()
        .map(|team| {
            let name = demo.graph.team(team.team.expect("an owner")).expect("a team").name.to_string();
            (name, team.distance, team.groups.len())
        })
        .collect();
    assert_eq!(teams[0], ("Payment".to_owned(), 1, 2));
    assert!(teams.windows(2).all(|pair| (pair[0].1, usize::MAX - pair[0].2) <= (pair[1].1, usize::MAX - pair[1].2)));
}

#[test]
fn a_failure_goes_from_team_to_team() {
    let demo = Demo::load();
    let name = |team: Option<TeamIx>| {
        team.map_or("nobody".to_owned(), |ix| demo.graph.team(ix).expect("a team").name.to_string())
    };
    let ways = |starts: &[&str]| -> Vec<String> {
        let starts: Vec<Ix> = starts.iter().map(|name| demo.at(name)).collect();
        let crossings = demo.graph.crossings(&starts, &demo.graph.impact_of_all(&starts));
        let flow = |ix: &FlowIx| demo.graph.flow(*ix).expect("a flow").name.to_string();
        crossings
            .iter()
            .map(|way| {
                let flows: Vec<String> = way.flows.iter().map(flow).collect();
                format!("{} {} > {} ({})", way.distance, name(way.from), name(way.to), flows.join(", "))
            })
            .collect()
    };
    assert_eq!(
        ways(&["legacy-fraud-vm"]),
        [
            "0 nobody > Payment (Payment)",
            "2 Payment > Merchant (Checkout)",
            // The connections to Platform are on two flows, and only this one ends at the server.
            "2 Payment > Platform (Payment)",
            "5 Merchant > Mobile (Checkout, Search)",
        ]
    );
    assert_eq!(
        ways(&["redis-session", "kafka-events"]),
        ["0 Data > Payment (Checkout, Payment)", "2 Payment > Platform (Checkout, Payment)"]
    );
    // Nothing needs it, so its failure stays where it is.
    assert!(ways(&["lb-public"]).is_empty());
}

#[test]
fn shared_groups_cut_every_route() {
    let demo = Demo::load();
    let found = routes::find(&demo.graph, demo.at("mobile-edge"), demo.at("pg-transactions"), &mut || true);
    assert_eq!(
        demo.names(&found.shared),
        ["mobile-gw", "merchant-gw", "merchant-api", "merchant", "payment-api", "payment"]
    );
    let both = routes::find(&demo.graph, demo.at("checkout"), demo.at("kafka-events"), &mut || true);
    assert_eq!((both.routes.len(), both.reversed), (0, false));
    let callers = petak_core::routes::find(&demo.graph, demo.at("payment"), demo.at("refund"), &mut || true);
    assert_eq!(demo.names(&callers.common_callers).first().map(String::as_str), Some("lb-public"));
}

#[test]
fn every_team_view_fits_and_holds_only_connected_groups() {
    let demo = Demo::load();
    let holds = demo.graph.all_holds();
    let owners: Vec<_> = demo.graph.teams().map(|(ix, _)| Some(ix)).chain([None]).collect();
    for owner in owners {
        let view = demo.graph.view(owner, None, None, &holds);
        assert!(!view.buildings.is_empty() && view.buildings.len() <= LIMIT);
        for building in &view.buildings {
            let ix = building.groups[0];
            let own = demo.graph.group(ix).unwrap().team == owner;
            assert!(own || demo.graph.neighbours(ix).any(|other| demo.graph.group(other).unwrap().team == owner));
        }
    }
    let payment = demo.graph.teams().find(|(_, team)| &*team.name == "Payment").unwrap().0;
    let mut names: Vec<String> = demo
        .graph
        .view(Some(payment), None, None, &holds)
        .buildings
        .iter()
        .map(|building| demo.name(building.groups[0]))
        .collect();
    names.sort();
    // merchant calls payment-api, and refund-console calls refund-api, so both are next to Payment.
    for near in ["merchant", "refund-console", "legacy-fraud-vm", "ing-checkout", "pg-transactions"] {
        assert!(names.iter().any(|name| name == near), "{near} is missing from {names:?}");
    }
}

#[test]
fn the_city_has_one_district_per_team_and_one_for_nobody() {
    let demo = Demo::load();
    let city = demo.graph.city();
    assert_eq!((city.districts.len(), city.teams, city.assets), (9, 8, 1347));
    let nobody = city.districts.iter().find(|district| district.place == Place::Nobody).expect("no owner");
    assert_eq!((nobody.slot, nobody.assets), (NOBODY_SLOT, 3));
    assert!(city.districts.iter().all(|district| (1..=4).contains(&district.types.len())));
    assert!(city.lines.iter().all(|line| line.flow.is_some() && line.from != line.to));
}

#[test]
fn suggestions_name_the_only_caller() {
    let demo = Demo::load();
    let suggester = Suggester::new(&demo.graph);
    let suggest = |name: &str| {
        let suggestion = suggester.suggest(demo.at(name)).expect("a suggestion");
        (demo.graph.team(suggestion.team).unwrap().name.to_string(), suggestion.reason)
    };
    assert_eq!(suggest("legacy-fraud-vm"), ("Payment".to_owned(), "Only payment calls it".to_owned()));
    assert_eq!(suggest("legacy-report-vm"), ("Data".to_owned(), "Only ledger calls it".to_owned()));
    assert_eq!(suggest("legacy-batch-vm"), ("Internal tools".to_owned(), "Only ops-runner calls it".to_owned()));
}

#[test]
fn the_fixture_is_not_empty() {
    let demo = Demo::load();
    assert_eq!(list(&demo.expected, "routes").len(), 5);
    assert!(
        demo.expected["impact"]["legacy-fraud-vm"]["groups"].as_array().is_some_and(|all: &Vec<Value>| all.len() == 13)
    );
}
