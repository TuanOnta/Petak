//! Who owns what: assets without an owner, choices by people, and the rules.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
};
use petak_core::{
    city,
    graph::{Group, Ix, TeamInput},
    ids::{AssetId, RuleId, TeamId},
    impact::Holds,
    owners::{self, Field, Reason, Rule},
    snapshot::NAMESPACE_LABEL,
    suggest::Suggester,
    text,
};
use petak_store::{Assignment, NewRule, StoreError, SubjectRow};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app::{App, Copy, now},
    auth::{Admin, Editor, Viewer},
    dto::{FlowRef, GroupRef, ListQuery, TeamRef, cleaned, group_ref, group_refs, page_size, team_ref},
    error::{Answer, ApiError, ErrorBody},
    routes::city::{CityDistrict, CityLine, CityMap, map},
};

/// Owners that can be set at once.
const BATCH: usize = 1_000;
const RULES: usize = 1_000;
const PATTERNS: usize = 200;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suggested {
    pub team: TeamRef,
    /// The clue in plain words, such as "Only payment calls it".
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnownedItem {
    pub group: GroupRef,
    /// What belongs to it and has no owner either, such as the Service in front of a workload. Give them the same one.
    pub with: Vec<GroupRef>,
    /// Assets that are affected when it fails.
    pub holds_assets: u64,
    pub holds_groups: u32,
    /// `None` when no clue points to exactly one team.
    pub suggestion: Option<Suggested>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnownedList {
    /// Highest impact first.
    pub items: Vec<UnownedItem>,
    pub next: Option<String>,
    /// How many of them fit the filter. An application counts once, with everything that belongs to it.
    pub total: u64,
    /// How many assets have no owner, without the filter.
    pub assets: u64,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// Assets without an owner, highest impact first
#[utoipa::path(get, path = "/api/unowned", tag = "Owners", params(ListQuery), responses((status = 200, body = UnownedList)))]
pub async fn unowned(
    _: Viewer,
    State(app): State<App>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Answer<UnownedList> {
    let Query(query) = query?;
    let copy = app.copy();
    let graph = &copy.graph;
    let words = text::search_words(&query.q);
    let nobody: Vec<Ix> = graph.owned_by(None).collect();
    let mut all: Vec<(Holds, Vec<Ix>)> = graph
        .by_application(&nobody)
        .into_iter()
        .filter(|parts| parts.iter().any(|ix| copy.fits(*ix, &words)))
        .map(|parts| (parts.iter().map(|ix| copy.holds_of(*ix)).max().unwrap_or_default(), parts))
        .collect();
    all.sort_by_key(|(holds, parts)| (Reverse(*holds), parts.first().copied()));
    let limit = page_size(query.limit);
    let total = all.len();
    let start = query.cursor.as_deref().and_then(|cursor| cursor.parse::<usize>().ok()).unwrap_or_default().min(total);
    let suggester = Suggester::new(graph);
    Ok(Json(UnownedList {
        items: all
            .into_iter()
            .skip(start)
            .take(limit)
            .filter_map(|(holds, parts)| {
                let (first, others) = parts.split_first()?;
                Some(UnownedItem {
                    group: group_ref(graph, graph.group(*first)?),
                    with: group_refs(graph, others),
                    holds_assets: holds.assets,
                    holds_groups: holds.groups,
                    // Callers call the Service, so the clue is often there and not at the workload.
                    suggestion: parts.iter().find_map(|ix| suggester.suggest(*ix)).and_then(|suggestion| {
                        Some(Suggested { team: team_ref(graph, Some(suggestion.team))?, reason: suggestion.reason })
                    }),
                })
            })
            .collect(),
        next: (start + limit < total).then(|| (start + limit).to_string()),
        total: total as u64,
        assets: nobody.iter().filter_map(|ix| graph.group(*ix)).map(Group::assets).sum(),
        graph_version: copy.pulse.version,
        synced_at: copy.pulse.synced_at,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewOwner {
    /// `None` forgets the choice, and the rules apply again.
    #[schema(value_type = Option<String>)]
    pub team_id: Option<TeamId>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OwnerChoice {
    #[schema(value_type = String)]
    pub asset_id: AssetId,
    #[schema(value_type = Option<String>)]
    pub team_id: Option<TeamId>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OwnerChoices {
    /// At most 1,000.
    pub items: Vec<OwnerChoice>,
}

async fn assign(
    app: &App,
    copy: &Copy,
    person: &crate::auth::Person,
    choices: &[Assignment],
) -> Result<StatusCode, ApiError> {
    for choice in choices {
        if choice.team.is_some_and(|team| copy.graph.find_team(team).is_none()) {
            return Err(ApiError::not_found("team_not_found", "This team does not exist any more."));
        }
    }
    let missing = ("asset_not_found", "This asset does not exist any more, or it belongs to a group.");
    let owners = app
        .store()
        .assign(choices, person.actor(), now())
        .await
        .map_err(|error| ApiError::store(error, missing, missing))?;
    app.patch(|graph| graph.with_some_owners(&owners)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Choose the owner of an asset. Syncs and rules never change this choice
#[utoipa::path(put, path = "/api/assets/{id}/owner", tag = "Owners", params(("id" = String, Path)), request_body = NewOwner,
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn set_owner(
    Editor(person): Editor,
    State(app): State<App>,
    id: Result<Path<AssetId>, PathRejection>,
    body: Result<Json<NewOwner>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let (Path(asset), Json(NewOwner { team_id })) = (id?, body?);
    assign(&app, &app.copy(), &person, &[Assignment { asset, team: team_id }]).await
}

/// Choose several owners at once. All of them are saved, or none
#[utoipa::path(post, path = "/api/owners/batch", tag = "Owners", request_body = OwnerChoices,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_owners(
    Editor(person): Editor,
    State(app): State<App>,
    body: Result<Json<OwnerChoices>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let Json(OwnerChoices { items }) = body?;
    if items.is_empty() || items.len() > BATCH {
        return Err(ApiError::bad_input("bad_batch", format!("Choose between 1 and {BATCH} owners at once.")));
    }
    let choices: Vec<Assignment> =
        items.iter().map(|choice| Assignment { asset: choice.asset_id, team: choice.team_id }).collect();
    assign(&app, &app.copy(), &person, &choices).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum RuleField {
    Namespace,
    Label,
    Name,
    Type,
    Source,
}

impl From<&Field> for RuleField {
    fn from(field: &Field) -> Self {
        match field {
            Field::Namespace => RuleField::Namespace,
            Field::Label { .. } => RuleField::Label,
            Field::Name => RuleField::Name,
            Field::Type => RuleField::Type,
            Field::Source => RuleField::Source,
        }
    }
}

/// A rule as a person writes it. The team is an existing one, or the name of a new one.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleInput {
    /// Set when it is a saved rule that is kept.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub id: Option<RuleId>,
    pub enabled: bool,
    pub field: RuleField,
    /// The name of the label, when the field is `label`.
    #[serde(default)]
    pub label_key: Option<String>,
    /// Any of them may match. `*` matches anything.
    pub patterns: Vec<String>,
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub team_id: Option<TeamId>,
    pub team_name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RulesInput {
    /// In order. The first rule that matches wins.
    pub items: Vec<RuleInput>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleItem {
    #[serde(flatten)]
    pub rule: RuleInput,
    /// How many assets get their owner from this rule.
    pub assets: u64,
    pub groups: u32,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleList {
    /// In order. The first rule that matches wins.
    pub items: Vec<RuleItem>,
    /// Assets that have an owner with these rules, whatever the reason.
    pub owned: u64,
    pub unowned: u64,
    /// The city as these rules would draw it.
    pub districts: Vec<CityDistrict>,
    pub lines: Vec<CityLine>,
    pub flows: Vec<FlowRef>,
    pub graph_version: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
}

/// "namespace payment-prod, payment-staging", or "namespace label team=payment"
pub fn rule_words(rule: &Rule) -> String {
    let patterns = rule.patterns.join(", ");
    match &rule.field {
        Field::Label { key } => match key.strip_prefix(NAMESPACE_LABEL) {
            Some(key) => format!("namespace label {key}={patterns}"),
            None => format!("label {key}={patterns}"),
        },
        Field::Namespace | Field::Name | Field::Type | Field::Source => format!("{} {patterns}", rule.field.id()),
    }
}

/// Rules with a team for each. Teams that do not exist yet get a made-up ID, for this answer only.
struct Tried {
    rules: Vec<Rule>,
    teams: Vec<TeamInput>,
}

fn problem(row: usize, message: &str) -> ApiError {
    ApiError::bad_input("bad_rule", format!("Rule {}: {message}", row + 1)).with(serde_json::json!({ "rule": row }))
}

fn field(rule: &RuleInput, row: usize) -> Result<Field, ApiError> {
    Ok(match rule.field {
        RuleField::Namespace => Field::Namespace,
        RuleField::Name => Field::Name,
        RuleField::Type => Field::Type,
        RuleField::Source => Field::Source,
        RuleField::Label => {
            let key = rule.label_key.as_deref().and_then(|key| cleaned(key, 317));
            Field::Label { key: key.ok_or_else(|| problem(row, "write the name of the label."))? }
        }
    })
}

fn patterns(rule: &RuleInput, row: usize) -> Result<Vec<String>, ApiError> {
    let patterns: Vec<String> = rule.patterns.iter().filter(|text| !text.trim().is_empty()).cloned().collect();
    if patterns.is_empty() {
        return Err(problem(row, "write what to look for."));
    }
    if patterns.len() > PATTERNS {
        return Err(problem(row, "use fewer values."));
    }
    patterns
        .iter()
        .map(|text| cleaned(text, 253).ok_or_else(|| problem(row, "one of the values is too long.")))
        .collect()
}

fn team_name(rule: &RuleInput, row: usize) -> Result<String, ApiError> {
    cleaned(&rule.team_name, 80).ok_or_else(|| problem(row, "choose a team."))
}

fn check(rules: &[RuleInput]) -> Result<(), ApiError> {
    if rules.len() > RULES {
        return Err(ApiError::bad_input("too_many_rules", format!("Use at most {RULES} rules.")));
    }
    let mut ids = HashSet::new();
    for (row, rule) in rules.iter().enumerate() {
        field(rule, row)?;
        patterns(rule, row)?;
        if rule.team_id.is_none() {
            team_name(rule, row)?;
        }
        if rule.id.is_some_and(|id| !ids.insert(id)) {
            return Err(problem(row, "it is in the list twice."));
        }
    }
    Ok(())
}

fn tried(copy: &Copy, inputs: &[RuleInput]) -> Result<Tried, ApiError> {
    check(inputs)?;
    let mut teams: Vec<TeamInput> = copy
        .graph
        .teams()
        .map(|(_, team)| TeamInput {
            id: team.id,
            name: team.name.to_string(),
            channel: team.channel.as_deref().map(str::to_owned),
            link: team.link.as_deref().map(str::to_owned),
            city_slot: team.city_slot,
        })
        .collect();
    let mut rules = Vec::with_capacity(inputs.len());
    for (row, input) in inputs.iter().enumerate() {
        let team = match input.team_id {
            Some(id) => id,
            None => {
                let name = team_name(input, row)?;
                match teams.iter().find(|team| team.name.to_lowercase() == name.to_lowercase()) {
                    Some(team) => team.id,
                    None => {
                        let id = TeamId(Uuid::from_u128(1 + row as u128));
                        let slot = city::free_slot(teams.iter().filter_map(|team| team.city_slot));
                        teams.push(TeamInput { id, name, channel: None, link: None, city_slot: Some(slot) });
                        id
                    }
                }
            }
        };
        rules.push(Rule {
            // Only to count what each rule finds.
            id: RuleId(Uuid::from_u128(row as u128)),
            enabled: input.enabled,
            field: field(input, row)?,
            patterns: patterns(input, row)?,
            team,
        });
    }
    Ok(Tried { rules, teams })
}

/// What these rules would find, without saving anything.
fn result(copy: &Copy, subjects: &[SubjectRow], inputs: Vec<RuleInput>) -> Result<RuleList, ApiError> {
    let Tried { rules, teams } = tried(copy, &inputs)?;
    let mut found: HashMap<RuleId, (u64, u32)> = HashMap::new();
    let mut owners: HashMap<AssetId, TeamId> = HashMap::new();
    let (mut owned, mut unowned) = (0, 0);
    for row in subjects {
        let assets = row.subject.assets;
        let Some(decision) = owners::decide(&row.subject, row.manual, row.source, &rules) else {
            unowned += assets;
            continue;
        };
        owned += assets;
        owners.insert(row.id, decision.team);
        match decision.reason {
            Reason::Rule(id) => {
                let (sum, groups) = found.entry(id).or_default();
                *sum += assets;
                *groups += 1;
            }
            Reason::Manual | Reason::Source => {}
        }
    }
    // Teams that own nothing yet would only be empty places on this map.
    let used: HashSet<TeamId> =
        owners.values().copied().chain(rules.iter().filter(|rule| rule.enabled).map(|rule| rule.team)).collect();
    let teams = teams.into_iter().filter(|team| used.contains(&team.id)).collect();
    let graph = copy.graph.with_owners(teams, |asset| owners.get(&asset).copied());
    let CityMap { districts, lines, flows, graph_version, synced_at, .. } = map(&graph, copy.pulse);
    Ok(RuleList {
        items: inputs
            .into_iter()
            .zip(&rules)
            .map(|(rule, tried)| {
                let (assets, groups) = found.get(&tried.id).copied().unwrap_or_default();
                RuleItem { rule, assets, groups }
            })
            .collect(),
        owned,
        unowned,
        districts,
        lines,
        flows,
        graph_version,
        synced_at,
    })
}

async fn saved(app: &App, copy: &Copy) -> Result<Vec<RuleInput>, StoreError> {
    Ok(app
        .store()
        .rules()
        .await?
        .into_iter()
        .map(|row| RuleInput {
            id: Some(row.rule.id),
            enabled: row.rule.enabled,
            field: RuleField::from(&row.rule.field),
            label_key: match row.rule.field {
                Field::Label { key } => Some(key),
                Field::Namespace | Field::Name | Field::Type | Field::Source => None,
            },
            patterns: row.rule.patterns,
            team_id: Some(row.rule.team),
            team_name: copy
                .graph
                .find_team(row.rule.team)
                .and_then(|team| copy.graph.team(team))
                .map(|team| team.name.to_string())
                .unwrap_or_default(),
        })
        .collect())
}

/// The rules that find owners, with what each one finds
#[utoipa::path(get, path = "/api/team-rules", tag = "Owners", responses((status = 200, body = RuleList)))]
pub async fn rules(_: Viewer, State(app): State<App>) -> Answer<RuleList> {
    let copy = app.copy();
    let (inputs, subjects) = (saved(&app, &copy).await?, app.store().subjects().await?);
    Ok(Json(result(&copy, &subjects, inputs)?))
}

/// Try rules without saving them
#[utoipa::path(post, path = "/api/team-rules/preview", tag = "Owners", request_body = RulesInput,
    responses((status = 200, body = RuleList), (status = 422, body = ErrorBody)))]
pub async fn preview(
    _: Admin,
    State(app): State<App>,
    body: Result<Json<RulesInput>, JsonRejection>,
) -> Answer<RuleList> {
    let Json(RulesInput { items }) = body?;
    let subjects = app.store().subjects().await?;
    Ok(Json(result(&app.copy(), &subjects, items)?))
}

/// Rules drafted from labels and namespaces, for everything that has no rule yet
#[utoipa::path(get, path = "/api/team-rules/draft", tag = "Owners", responses((status = 200, body = RuleList)))]
pub async fn draft(_: Admin, State(app): State<App>) -> Answer<RuleList> {
    let copy = app.copy();
    let subjects = app.store().subjects().await?;
    let mut inputs = saved(&app, &copy).await?;
    // What a saved rule, a source, or a person already decided needs no draft.
    let rules = tried(&copy, &inputs)?.rules;
    let open: Vec<owners::Subject> = subjects
        .iter()
        .filter(|row| row.subject.assets > 0 && owners::decide(&row.subject, row.manual, row.source, &rules).is_none())
        .map(|row| row.subject.clone())
        .collect();
    let teams: BTreeMap<String, TeamId> =
        copy.graph.teams().map(|(_, team)| (team.name.to_lowercase(), team.id)).collect();
    inputs.extend(owners::draft(&open).into_iter().map(|draft| RuleInput {
        id: None,
        enabled: true,
        field: RuleField::from(&draft.field),
        label_key: match draft.field {
            Field::Label { key } => Some(key),
            Field::Namespace | Field::Name | Field::Type | Field::Source => None,
        },
        patterns: draft.patterns,
        team_id: teams.get(&draft.team.to_lowercase()).copied(),
        team_name: draft.team,
    }));
    inputs.truncate(RULES);
    Ok(Json(result(&copy, &subjects, inputs)?))
}

/// Replace the whole list of rules. Teams that do not exist yet are created
#[utoipa::path(put, path = "/api/team-rules", tag = "Owners", request_body = RulesInput,
    responses((status = 200, body = RuleList), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn save_rules(
    Admin(person): Admin,
    State(app): State<App>,
    body: Result<Json<RulesInput>, JsonRejection>,
) -> Answer<RuleList> {
    let Json(RulesInput { items }) = body?;
    check(&items)?;
    let mut new_teams: Vec<String> = Vec::new();
    let mut rules: Vec<(NewRule, Option<String>)> = Vec::with_capacity(items.len());
    for (row, rule) in items.iter().enumerate() {
        let name = if rule.team_id.is_none() { Some(team_name(rule, row)?) } else { None };
        if let Some(name) = &name
            && !new_teams.iter().any(|known| known.to_lowercase() == name.to_lowercase())
        {
            new_teams.push(name.clone());
        }
        let new = NewRule {
            id: rule.id,
            enabled: rule.enabled,
            field: field(rule, row)?,
            patterns: patterns(rule, row)?,
            // Replaced below, once the new teams exist.
            team: rule.team_id.unwrap_or(TeamId(Uuid::nil())),
        };
        rules.push((new, name.map(|name| name.to_lowercase())));
    }
    app.store()
        .save_rules(
            &new_teams,
            move |teams| {
                rules
                    .into_iter()
                    .map(|(mut rule, name)| {
                        if let Some(name) = name {
                            rule.team = *teams.get(&name).ok_or(StoreError::NotFound)?;
                        }
                        Ok(rule)
                    })
                    .collect()
            },
            person.actor(),
            now(),
        )
        .await
        .map_err(|error| {
            let gone = ("rule_not_found", "Someone else changed the rules or the teams. Load the page again.");
            ApiError::store(error, gone, gone)
        })?;
    app.refresh().await?;
    let copy = app.copy();
    let (inputs, subjects) = (saved(&app, &copy).await?, app.store().subjects().await?);
    Ok(Json(result(&copy, &subjects, inputs)?))
}
