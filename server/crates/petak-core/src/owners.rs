//! Who owns an asset, and why.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{
    ids::{RuleId, TeamId},
    text,
    types::KnownType,
};

/// A label must be on this many groups before it says something about teams.
const LABEL_IS_COMMON: usize = 5;
/// The labels of a group itself come first, and then the ones of its namespace.
const TEAM_LABELS: [&str; 4] = ["team", "owner", "namespace/team", "namespace/owner"];
const SYSTEM_NAMESPACES: [&str; 3] = ["kube-node-lease", "kube-public", "kube-system"];
const PLATFORM: &str = "Platform";

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Namespace,
    Label { key: String },
    Name,
    Type,
    Source,
}

impl Field {
    pub const fn id(&self) -> &'static str {
        match self {
            Field::Namespace => "namespace",
            Field::Label { .. } => "label",
            Field::Name => "name",
            Field::Type => "type",
            Field::Source => "source",
        }
    }

    pub fn from_columns(id: &str, label_key: Option<String>) -> Option<Self> {
        match (id, label_key) {
            ("namespace", None) => Some(Field::Namespace),
            ("label", Some(key)) => Some(Field::Label { key }),
            ("name", None) => Some(Field::Name),
            ("type", None) => Some(Field::Type),
            ("source", None) => Some(Field::Source),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub id: RuleId,
    pub enabled: bool,
    pub field: Field,
    /// Any of them may match.
    pub patterns: Vec<String>,
    pub team: TeamId,
}

/// What a rule can look at.
#[derive(Clone, Debug, Default)]
pub struct Subject {
    pub name: String,
    pub type_id: String,
    pub raw_type: String,
    pub source: String,
    pub namespace: Option<String>,
    pub labels: BTreeMap<String, String>,
    /// How many assets this group stands for.
    pub assets: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Manual,
    Source,
    Rule(RuleId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub team: TeamId,
    pub reason: Reason,
}

fn fits(field: &Field, patterns: &[String], subject: &Subject) -> bool {
    let any = |value: &str| patterns.iter().any(|pattern| text::matches(pattern, value));
    match field {
        Field::Namespace => subject.namespace.as_deref().is_some_and(any),
        Field::Label { key } => subject.labels.get(key).is_some_and(|value| any(value)),
        Field::Name => any(&subject.name),
        Field::Type => any(&subject.type_id) || any(&subject.raw_type),
        Field::Source => any(&subject.source),
    }
}

/// The first match wins: a person, then the source, then the rules in their order.
pub fn decide(subject: &Subject, manual: Option<TeamId>, source: Option<TeamId>, rules: &[Rule]) -> Option<Decision> {
    if let Some(team) = manual {
        return Some(Decision { team, reason: Reason::Manual });
    }
    if let Some(team) = source {
        return Some(Decision { team, reason: Reason::Source });
    }
    rules
        .iter()
        .find(|rule| rule.enabled && fits(&rule.field, &rule.patterns, subject))
        .map(|rule| Decision { team: rule.team, reason: Reason::Rule(rule.id) })
}

/// A rule that nobody has confirmed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub field: Field,
    pub patterns: Vec<String>,
    pub team: String,
}

/// Drafts rules from labels and namespaces, for the groups that no source and no person gave an owner.
pub fn draft(groups: &[Subject]) -> Vec<Draft> {
    let mut drafts: Vec<Draft> = Vec::new();
    let mut left: Vec<&Subject> = groups.iter().collect();
    for key in TEAM_LABELS {
        let mut values: BTreeMap<&str, usize> = BTreeMap::new();
        for value in left.iter().filter_map(|group| group.labels.get(key)).filter(|value| !value.trim().is_empty()) {
            *values.entry(value).or_default() += 1;
        }
        if values.values().sum::<usize>() < LABEL_IS_COMMON {
            continue;
        }
        let mut values: Vec<(&str, usize)> = values.into_iter().collect();
        values.sort_by(|a, b| (b.1, a.0).cmp(&(a.1, b.0)));
        drafts.extend(values.into_iter().map(|(value, _)| Draft {
            field: Field::Label { key: key.to_owned() },
            patterns: vec![value.to_owned()],
            team: text::title(value),
        }));
        // An empty value names no team, so such a group still waits for one.
        left.retain(|group| group.labels.get(key).is_none_or(|value| value.trim().is_empty()));
    }

    let mut teams: HashMap<&str, (usize, BTreeSet<&str>)> = HashMap::new();
    let mut system: BTreeSet<&str> = BTreeSet::new();
    for namespace in left.iter().filter_map(|group| group.namespace.as_deref()) {
        if SYSTEM_NAMESPACES.contains(&namespace) {
            system.insert(namespace);
            continue;
        }
        let name = namespace.split('-').next().filter(|name| !name.is_empty()).unwrap_or(namespace);
        let (count, namespaces) = teams.entry(name).or_default();
        *count += 1;
        namespaces.insert(namespace);
    }
    let mut teams: Vec<(&str, usize, BTreeSet<&str>)> =
        teams.into_iter().map(|(name, (count, namespaces))| (name, count, namespaces)).collect();
    teams.sort_by(|a, b| (b.1, a.0).cmp(&(a.1, b.0)));
    drafts.extend(teams.into_iter().map(|(name, _, namespaces)| Draft {
        field: Field::Namespace,
        patterns: namespaces.into_iter().map(str::to_owned).collect(),
        team: text::title(name),
    }));

    if !system.is_empty() {
        drafts.push(Draft {
            field: Field::Namespace,
            patterns: system.into_iter().map(str::to_owned).collect(),
            team: PLATFORM.to_owned(),
        });
    }
    let node = KnownType::KubernetesNode.id();
    if left.iter().any(|group| group.type_id == node) {
        drafts.push(Draft { field: Field::Type, patterns: vec![node.to_owned()], team: PLATFORM.to_owned() });
    }
    drafts
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn team(number: u128) -> TeamId {
        TeamId(Uuid::from_u128(number))
    }

    fn rule(number: u128, field: Field, patterns: &[&str], to: TeamId) -> Rule {
        Rule {
            id: RuleId(Uuid::from_u128(number)),
            enabled: true,
            field,
            patterns: patterns.iter().map(|pattern| (*pattern).to_owned()).collect(),
            team: to,
        }
    }

    fn subject(name: &str, namespace: Option<&str>, labels: &[(&str, &str)]) -> Subject {
        Subject {
            name: name.to_owned(),
            type_id: "deployment".to_owned(),
            raw_type: "Deployment".to_owned(),
            source: "Production".to_owned(),
            namespace: namespace.map(str::to_owned),
            labels: labels.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect(),
            assets: 1,
        }
    }

    #[test]
    fn a_person_wins_then_the_source_then_the_first_rule() {
        let asset = subject("payment", Some("payment-prod"), &[("team", "Billing")]);
        let rules = [
            rule(1, Field::Name, &["no-match"], team(1)),
            rule(2, Field::Namespace, &["other", "payment-*"], team(2)),
            rule(3, Field::Label { key: "team".to_owned() }, &["billing"], team(3)),
        ];
        assert_eq!(decide(&asset, Some(team(9)), Some(team(8)), &rules).map(|d| d.reason), Some(Reason::Manual));
        assert_eq!(decide(&asset, None, Some(team(8)), &rules).map(|d| d.reason), Some(Reason::Source));
        assert_eq!(decide(&asset, None, None, &rules).map(|d| d.team), Some(team(2)));
        let mut off = rules.clone();
        off[1].enabled = false;
        assert_eq!(decide(&asset, None, None, &off).map(|d| d.team), Some(team(3)));
        assert_eq!(decide(&subject("x", None, &[]), None, None, &rules), None);
    }

    #[test]
    fn rules_can_look_at_type_and_source() {
        let asset = subject("a", None, &[]);
        assert!(decide(&asset, None, None, &[rule(1, Field::Type, &["deploy*"], team(1))]).is_some());
        assert!(decide(&asset, None, None, &[rule(1, Field::Source, &["production"], team(1))]).is_some());
    }

    #[test]
    fn drafts_labels_first_then_namespaces_then_the_platform() {
        let mut groups: Vec<Subject> =
            (0..5).map(|n| subject(&format!("m{n}"), Some("apps"), &[("team", "mobile")])).collect();
        groups.push(subject("payment", Some("payment-prod"), &[]));
        groups.push(subject("payment", Some("payment-staging"), &[]));
        groups.push(subject("ledger", Some("ledger"), &[]));
        groups.push(subject("dns", Some("kube-system"), &[]));
        groups.push(Subject { type_id: "kubernetes-node".to_owned(), ..subject("node-1", None, &[]) });
        let drafts: Vec<(String, Vec<String>, String)> =
            draft(&groups).into_iter().map(|d| (d.field.id().to_owned(), d.patterns, d.team)).collect();
        let expected = [
            ("label", vec!["mobile"], "Mobile"),
            ("namespace", vec!["payment-prod", "payment-staging"], "Payment"),
            ("namespace", vec!["ledger"], "Ledger"),
            ("namespace", vec!["kube-system"], "Platform"),
            ("type", vec!["kubernetes-node"], "Platform"),
        ]
        .map(|(field, patterns, to)| {
            (field.to_owned(), patterns.into_iter().map(str::to_owned).collect::<Vec<_>>(), to.to_owned())
        });
        assert_eq!(drafts, expected);
    }

    #[test]
    fn the_label_of_a_namespace_names_the_team_when_the_group_does_not() {
        let place = ("namespace/team", "web");
        let mut groups: Vec<Subject> = (0..6).map(|n| subject(&format!("m{n}"), Some("a-1"), &[place])).collect();
        groups.extend((0..5).map(|n| subject(&format!("own-{n}"), Some("a-1"), &[place, ("team", "mobile")])));
        groups.push(subject("other", Some("b-1"), &[("namespace/owner", "")]));
        let drafts: Vec<(Field, String)> = draft(&groups).into_iter().map(|draft| (draft.field, draft.team)).collect();
        let label = |key: &str, team: &str| (Field::Label { key: key.to_owned() }, team.to_owned());
        let expected = [label("team", "Mobile"), label("namespace/team", "Web"), (Field::Namespace, "B".to_owned())];
        assert_eq!(drafts, expected);
    }

    #[test]
    fn a_rare_label_says_nothing_about_teams() {
        let groups: Vec<Subject> = (0..4).map(|n| subject(&format!("m{n}"), None, &[("team", "mobile")])).collect();
        assert_eq!(draft(&groups), []);
    }
}
