//! Lists as CSV files, for spreadsheets and for reports.

use std::{borrow::Cow, cmp::Reverse};

use axum::{
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    http::header,
    response::{IntoResponse, Response},
};
use petak_core::{
    graph::{Graph, Group, Ix},
    ids::AssetId,
    impact::Impact,
    suggest::Suggester,
    text,
};
use petak_store::{ChangeFilter, MemberFilter, MemberPage};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use utoipa::IntoParams;

use crate::{
    app::{App, Copy, Seen, now},
    auth::Viewer,
    dto::{NO_OWNER, chosen_team},
    error::{ApiError, ErrorBody},
    routes::{
        assets::{gone, whole},
        weak::reason,
        what_if::{named, starts},
    },
};

/// More rows than any list of petak has, and still a file that a spreadsheet opens.
const ROWS: i64 = 200_000;

/// The lists that can leave petak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum List {
    /// Everything that is affected when the `assets` fail.
    Impact,
    /// The members of the only asset in `assets`.
    Members,
    /// Every group of the `team`.
    Groups,
    /// Everything without an owner.
    Unowned,
    WeakSpots,
    Changes,
}

impl List {
    const fn id(self) -> &'static str {
        match self {
            List::Impact => "impact",
            List::Members => "members",
            List::Groups => "groups",
            List::Unowned => "unowned",
            List::WeakSpots => "weak-spots",
            List::Changes => "changes",
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExportQuery {
    /// The IDs of assets, separated by commas.
    #[serde(default)]
    pub assets: String,
    /// The ID of a team, or `nobody` for everything without an owner.
    pub team: Option<String>,
    /// Words that every row has to fit, as in the list on the page.
    #[serde(default)]
    pub q: String,
    /// Only changes from this moment on.
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[param(value_type = Option<String>)]
    pub from: Option<OffsetDateTime>,
    /// Only changes before this moment.
    #[serde(default, with = "time::serde::rfc3339::option")]
    #[param(value_type = Option<String>)]
    pub to: Option<OffsetDateTime>,
}

/// Rows of text, with the names of the columns first.
type Table = Vec<Vec<String>>;

/// A spreadsheet runs a cell that starts like a formula. Names come from outside, so such a cell gets a quote in front.
fn safe(cell: &str) -> Cow<'_, str> {
    if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        Cow::Owned(format!("'{cell}"))
    } else {
        Cow::Borrowed(cell)
    }
}

fn written(table: &Table) -> Option<Vec<u8>> {
    // Without this mark, Excel takes the file for something older than UTF-8.
    let mut writer = csv::Writer::from_writer("\u{feff}".as_bytes().to_vec());
    for row in table {
        writer.write_record(row.iter().map(|cell| safe(cell).into_owned())).ok()?;
    }
    writer.into_inner().ok()
}

fn moment(time: OffsetDateTime) -> String {
    time.replace_nanosecond(0).unwrap_or(time).format(&Rfc3339).unwrap_or_default()
}

fn columns(names: &[&str]) -> Table {
    vec![names.iter().map(|name| (*name).to_owned()).collect()]
}

fn team_name(graph: &Graph, group: &Group) -> String {
    group.team.and_then(|team| graph.team(team)).map_or(NO_OWNER, |team| &team.name).to_owned()
}

/// The namespace and the source. Two groups with the same name differ in one of them.
fn place(graph: &Graph, group: &Group) -> [String; 2] {
    let source = graph.source(group.source).map(|source| source.name.to_string());
    [group.namespace.as_deref().unwrap_or_default().to_owned(), source.unwrap_or_default()]
}

fn affected(graph: &Graph, impact: &Impact) -> Table {
    let names = ["name", "type", "namespace", "source", "team", "reach them at", "assets", "steps away"];
    let mut table = columns(&names);
    table.extend(impact.groups.iter().filter_map(|one| {
        let group = graph.group(one.group)?;
        let channel = group.team.and_then(|team| graph.team(team)).and_then(|team| team.channel.as_deref());
        let [namespace, source] = place(graph, group);
        Some(vec![
            group.name.to_string(),
            group.asset_type.name().to_owned(),
            namespace,
            source,
            team_name(graph, group),
            channel.unwrap_or_default().to_owned(),
            group.assets().to_string(),
            one.distance.to_string(),
        ])
    }));
    table
}

fn groups(copy: &Copy, owner: Option<petak_core::graph::TeamIx>, words: &[String]) -> Table {
    let graph = &copy.graph;
    let mut table = columns(&["name", "type", "namespace", "source", "assets", "holds up", "not seen since"]);
    let mut all: Vec<(Ix, &Group)> = graph
        .owned_by(owner)
        .filter(|ix| copy.fits(*ix, words))
        .filter_map(|ix| Some((ix, graph.group(ix)?)))
        .collect();
    all.sort_by_key(|(ix, _)| (Reverse(copy.holds_of(*ix)), *ix));
    table.extend(all.into_iter().map(|(ix, group)| {
        let [namespace, source] = place(graph, group);
        vec![
            group.name.to_string(),
            group.asset_type.name().to_owned(),
            namespace,
            source,
            group.assets().to_string(),
            copy.holds_of(ix).assets.to_string(),
            group.missing_since.map(moment).unwrap_or_default(),
        ]
    }));
    table
}

fn unowned(copy: &Copy, words: &[String]) -> Table {
    let graph = &copy.graph;
    let suggester = Suggester::new(graph);
    let mut table = columns(&["name", "type", "namespace", "source", "assets", "holds up", "suggested team", "clue"]);
    let mut all: Vec<(Ix, &Group)> =
        graph.owned_by(None).filter(|ix| copy.fits(*ix, words)).filter_map(|ix| Some((ix, graph.group(ix)?))).collect();
    all.sort_by_key(|(ix, _)| (Reverse(copy.holds_of(*ix)), *ix));
    table.extend(all.into_iter().map(|(ix, group)| {
        let suggestion = suggester.suggest(ix);
        let team = suggestion.as_ref().and_then(|one| graph.team(one.team)).map(|team| team.name.to_string());
        let [namespace, source] = place(graph, group);
        vec![
            group.name.to_string(),
            group.asset_type.name().to_owned(),
            namespace,
            source,
            group.assets().to_string(),
            copy.holds_of(ix).assets.to_string(),
            team.unwrap_or_default(),
            suggestion.map(|one| one.reason).unwrap_or_default(),
        ]
    }));
    table
}

async fn members(app: &App, copy: &Copy, asset: AssetId, words: Vec<String>) -> Result<Table, ApiError> {
    let ix = copy.find(asset).ok_or_else(gone)?;
    let filter = MemberFilter { words, missing: whole(copy.graph.group(ix)) };
    let rows = app.store().members(asset, &filter, &MemberPage::First, ROWS).await?;
    let mut table = columns(&["name", "runs on", "first seen", "last seen", "not seen since"]);
    table.extend(rows.into_iter().map(|row| {
        vec![
            row.name,
            row.hosts.join("; "),
            moment(row.first_seen_at),
            moment(row.last_seen_at),
            row.missing_since.map(moment).unwrap_or_default(),
        ]
    }));
    Ok(table)
}

/// A list as a CSV file
#[utoipa::path(get, path = "/api/export/{list}", tag = "Map", params(
        ("list" = String, Path, description = "`impact`, `members`, `groups`, `unowned`, `weak-spots`, or `changes`"), ExportQuery),
    responses((status = 200, body = String, content_type = "text/csv"), (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
pub async fn export(
    Viewer(person): Viewer,
    State(app): State<App>,
    seen: Seen,
    list: Result<Path<List>, PathRejection>,
    query: Result<Query<ExportQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let (Path(list), Query(query)) = (list?, query?);
    let copy = seen.with(&named(&query.assets))?;
    let graph = &copy.graph;
    let words = text::search_words(&query.q);
    let team = chosen_team(graph, query.team.as_deref())?;
    let table = match list {
        List::Impact => affected(graph, &graph.impact_of_all(&starts(&copy, &query.assets)?)),
        List::Members => {
            let asset = query.assets.parse().map_err(|_| gone())?;
            members(&app, &copy, asset, words).await?
        }
        List::Groups => {
            let team = team.ok_or_else(|| ApiError::bad_input("no_team", "Name the team."))?;
            groups(&copy, team, &words)
        }
        List::Unowned => unowned(&copy, &words),
        List::WeakSpots => {
            let mut table = columns(&["name", "type", "namespace", "source", "team", "why", "holds up"]);
            table.extend(graph.weak_spots(copy.holds()).into_iter().filter_map(|spot| {
                let group = graph.group(spot.group).filter(|group| team.is_none_or(|team| group.team == team))?;
                let [namespace, source] = place(graph, group);
                Some(vec![
                    group.name.to_string(),
                    group.asset_type.name().to_owned(),
                    namespace,
                    source,
                    team_name(graph, group),
                    reason(graph, &spot),
                    spot.holds.assets.to_string(),
                ])
            }));
            table
        }
        List::Changes => {
            let assets =
                team.map(|team| graph.owned_by(team).filter_map(|ix| graph.group(ix)).map(|group| group.id).collect());
            let filter = ChangeFilter { assets, words, since: query.from, until: query.to, ..ChangeFilter::default() };
            let rows = app.store().changes(&filter, ROWS).await?;
            let mut table = columns(&["when", "what", "asset", "type", "namespace", "source", "team"]);
            table.extend(rows.iter().filter_map(|row| {
                let group = graph.find(row.asset).and_then(|ix| graph.group(ix));
                let [namespace, source] = group.map(|group| place(graph, group)).unwrap_or_default();
                Some(vec![
                    moment(row.at),
                    super::changes::words(row, graph)?,
                    row.name.clone(),
                    group.map(|group| group.asset_type.name().to_owned()).unwrap_or_default(),
                    namespace,
                    source,
                    group.map(|group| team_name(graph, group)).unwrap_or_default(),
                ])
            }));
            table
        }
    };
    // The map shows an attacker what to hit first. When a part of it leaves petak, that is worth remembering.
    app.store().record_export(list.id(), table.len().saturating_sub(1), person.actor(), now()).await?;
    let day = now().date();
    let name = format!("attachment; filename=\"petak-{}-{day}.csv\"", list.id());
    let file = written(&table).ok_or_else(ApiError::broken)?;
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()), (header::CONTENT_DISPOSITION, name)], file)
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_becomes_a_formula() {
        for evil in ["=1+1", "+1", "-1", "@SUM(A1)", "\tx"] {
            assert_eq!(safe(evil), format!("'{evil}"));
        }
        assert_eq!(safe("payment-api"), "payment-api");
        let table = vec![vec!["=cmd|' /C calc'!A0".to_owned(), "a,\"b\"\nc".to_owned()]];
        let text = String::from_utf8(written(&table).unwrap()).unwrap();
        assert_eq!(text, "\u{feff}'=cmd|' /C calc'!A0,\"a,\"\"b\"\"\nc\"\n");
    }
}
