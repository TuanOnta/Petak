//! What is affected when something fails, and whom to call, in words. The command line and bots ask for it.

use clap::Args;
use petak_core::{
    graph::{Graph, Group, Ix, TeamIx},
    impact::Impact,
    paste, text,
};
use petak_store::{ChangeFilter, Store, StoreError};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime, macros::format_description};

use crate::{app::now, dto::NO_OWNER, routes::change_words};

/// The names of one team that are printed. The rest is only counted.
const NAMES: usize = 8;
const CHANGES: i64 = 5;
/// Names that someone may have meant.
const NEAR: usize = 5;
const LATELY: Duration = Duration::days(7);

#[derive(Args, Debug)]
pub struct ImpactArgs {
    /// The names of everything that fails at the same time. A pod is fine too, and so is shop/payment
    #[arg(required = true)]
    names: Vec<String>,
    /// Print JSON, for scripts and chat bots
    #[arg(long)]
    json: bool,
}

/// Why there is no answer.
#[derive(Debug, thiserror::Error)]
pub enum Unanswered {
    /// Nothing has this name, or several things do. The message says what to try.
    #[error("{0}")]
    Unclear(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The only group with this name. It must be the whole name, or the name of a pod, because a guess in the middle of an
/// incident is worse than no answer.
fn find(graph: &Graph, name: &str) -> Result<Ix, String> {
    let wanted = text::search_form(name.trim());
    let same: Vec<_> = graph.groups().filter(|(_, group)| text::search_form(&group.name) == wanted).collect();
    // A workload and the Service in front of it often have the same name. Then they are one application.
    let parts: Vec<Ix> = same.iter().map(|(ix, _)| *ix).collect();
    if let Some(base) = graph.base_of(&parts) {
        return Ok(base);
    }
    match same.as_slice() {
        [] => {
            let forms: Vec<(Ix, String)> =
                graph.groups().map(|(ix, group)| (ix, text::search_form(&group.name))).collect();
            if let Some(only) = paste::addressed(graph, name).only {
                return Ok(only);
            }
            let named = paste::named(graph, forms.iter().map(|(ix, name)| (*ix, name.as_str())), name);
            if let Some(only) = named.only {
                return Ok(only);
            }
            let is_one_name = |graph: &Graph, groups: &[Ix]| {
                let mut names = groups.iter().filter_map(|ix| graph.group(*ix)).map(|group| &group.name);
                names.next().is_some_and(|first| names.all(|name| name == first))
            };
            if named.groups.len() > 1 && is_one_name(graph, &named.groups) {
                return Err(graph.which(&named.groups));
            }
            if named.groups.len() > 1 {
                let all: Vec<String> = named.groups.iter().map(|ix| graph.full_name(*ix)).collect();
                let all: Vec<&str> = all.iter().map(String::as_str).take(NEAR).collect();
                return Err(format!(
                    "this names several assets, such as {}. Ask about one of them",
                    text::listed(&all)
                ));
            }
            let words = text::search_words(name);
            let mut near: Vec<Ix> = forms
                .iter()
                .filter(|(_, form)| !words.is_empty() && words.iter().all(|word| form.contains(word.as_str())))
                .map(|(ix, _)| *ix)
                .take(NEAR)
                .collect();
            if near.is_empty() {
                near = paste::similar(forms.iter().map(|(ix, form)| (*ix, form.as_str())), name, NEAR);
            }
            let near = graph.names(&graph.by_name_once(&near));
            let near: Vec<&str> = near.iter().map(String::as_str).collect();
            if near.is_empty() {
                return Err(format!("there is no asset called {name}"));
            }
            Err(format!("there is no asset called {name}. Did you mean {}?", text::one_of(&near)))
        }
        _ => Err(graph.which(&parts)),
    }
}

fn short(group: &Group) -> Option<String> {
    let lost = group.wanted.short(group.members).filter(|lost| *lost > 0)?;
    let (all, is) = (u64::from(group.members + lost), if lost == 1 { "is" } else { "are" });
    let unit = group.asset_type.unit().0;
    Some(format!("{} of {} of {} {is} missing", text::thousands(u64::from(lost)), text::count(all, unit), group.name))
}

fn team(graph: &Graph, team: Option<TeamIx>) -> (String, Option<String>) {
    team.and_then(|team| graph.team(team))
        .map_or((NO_OWNER.to_owned(), None), |team| (team.name.to_string(), team.channel.as_deref().map(str::to_owned)))
}

/// Everything that somebody has to know when these fail.
pub struct Answer {
    /// Sources that have stopped sending, and since when. What they say is old.
    quiet: Vec<(String, OffsetDateTime)>,
    failing: Vec<String>,
    /// Which of them have fewer members than they should: "2 of 12 pods of payment are missing".
    short: Vec<String>,
    impact: Impact,
    notes: Vec<(String, petak_store::NoteRow)>,
    changes: Vec<(OffsetDateTime, String)>,
    /// Where the map shows it, without the address of petak. Only when one thing fails.
    page: Option<String>,
}

impl Answer {
    /// The address of the map, for whoever wants to see it.
    pub fn link(&self, petak: &str) -> Option<String> {
        self.page.as_ref().map(|page| format!("{petak}{page}"))
    }
}

pub fn as_json(graph: &Graph, answer: &Answer) -> Value {
    let teams: Vec<Value> = answer
        .impact
        .teams
        .iter()
        .map(|one| {
            let (name, channel) = team(graph, one.team);
            json!({
                "team": one.team.map(|_| name), "channel": channel, "steps": one.distance, "assets": one.assets,
                "groups": graph.names(&graph.by_name_once(&one.groups)),
            })
        })
        .collect();
    json!({
        "failing": answer.failing,
        "missing": answer.short,
        "quietSources": answer.quiet.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        "assets": answer.impact.asset_count,
        "groups": answer.impact.groups.len(),
        "teams": teams,
        "notes": answer.notes.iter().map(|(asset, note)| json!({ "asset": asset, "text": note.text, "link": note.link })).collect::<Vec<_>>(),
        "changedLately": answer.changes.iter().map(|(_, text)| text).collect::<Vec<_>>(),
    })
}

pub fn as_text(graph: &Graph, answer: &Answer) -> String {
    let failing: Vec<&str> = answer.failing.iter().map(String::as_str).collect();
    let hold = if failing.len() == 1 { "holds" } else { "hold" };
    let teams = answer.impact.teams.iter().filter(|one| one.team.is_some()).count() as u64;
    let format = format_description!("[day] [month repr:short] [hour]:[minute]");
    let shown = |at: &OffsetDateTime| at.format(&format).unwrap_or_default();
    let mut lines: Vec<String> = answer
        .quiet
        .iter()
        .map(|(name, since)| {
            format!("Careful: {name} has sent nothing since {} (UTC). This is how it looked before.\n", shown(since))
        })
        .collect();
    lines.push(match answer.impact.asset_count {
        0 => format!("{} {hold} up nothing else that petak knows of.", text::listed(&failing)),
        assets if teams == 0 => format!("{} {hold} up {}.", text::listed(&failing), text::count(assets, "asset")),
        assets => format!(
            "{} {hold} up {} in {}.",
            text::listed(&failing),
            text::count(assets, "asset"),
            text::count(teams, "team")
        ),
    });
    lines.extend(answer.short.iter().map(|short| format!("{short}.")));
    let calls: Vec<(String, String)> = answer
        .impact
        .teams
        .iter()
        .map(|one| {
            let (name, channel) = team(graph, one.team);
            let who = match (one.team, channel) {
                (None, _) => "Nobody owns".to_owned(),
                (Some(_), Some(channel)) => format!("Call {name} ({channel})"),
                (Some(_), None) => format!("Call {name}"),
            };
            let all = graph.names(&graph.by_name_once(&one.groups));
            let mut shown = all.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", ");
            if all.len() > NAMES {
                shown.push_str(&format!(", and {} more", text::thousands((all.len() - NAMES) as u64)));
            }
            (who, shown)
        })
        .collect();
    let width = calls.iter().map(|(who, _)| who.chars().count()).max().unwrap_or_default();
    if !calls.is_empty() {
        lines.push(String::new());
    }
    lines.extend(calls.into_iter().map(|(who, shown)| format!("  {who:<width$}  {shown}")));
    for (asset, note) in &answer.notes {
        lines.push(format!("\nWhat to do about {asset}:"));
        lines.extend(note.text.lines().map(|line| format!("  {line}")));
        lines.extend(note.link.iter().map(|link| format!("  Runbook: {link}")));
    }
    if !answer.changes.is_empty() {
        lines.push("\nChanged lately, in it or in what it needs (UTC):".to_owned());
        lines.extend(answer.changes.iter().map(|(at, text)| format!("  {}  {text}", shown(at))));
    }
    lines.join("\n")
}

/// Who is affected when these assets fail, what to do, and what changed before that.
pub async fn answer(graph: &Graph, store: &Store, names: &[String]) -> Result<Answer, Unanswered> {
    let starts =
        names.iter().map(|name| find(graph, name)).collect::<Result<Vec<Ix>, _>>().map_err(Unanswered::Unclear)?;
    let mut notes = Vec::new();
    let mut changes: Vec<(i64, OffsetDateTime, String)> = Vec::new();
    for ix in &starts {
        let Some(group) = graph.group(*ix) else { continue };
        if let Some(note) = store.note(group.id).await? {
            notes.push((graph.full_name(*ix), note));
        }
        let near = petak_core::routes::connected(graph, *ix, petak_core::routes::Way::Ahead);
        let assets = near.keys().chain([ix]).filter_map(|ix| graph.group(*ix)).map(|group| group.id).collect();
        let filter = ChangeFilter {
            since: Some(now() - LATELY),
            assets: Some(assets),
            called: Some(group.id),
            ..ChangeFilter::default()
        };
        for row in store.changes(&filter, CHANGES).await? {
            if let Some(words) = change_words(&row, graph)
                && !changes.iter().any(|(id, ..)| *id == row.id)
            {
                changes.push((row.id, row.at, words));
            }
        }
    }
    changes.sort_by_key(|(id, ..)| std::cmp::Reverse(*id));
    let sources = store.sources().await?.into_iter();
    let page = match starts.as_slice() {
        [ix] => graph.group(*ix).map(|group| {
            let view = graph.choose_view(*ix).open.and_then(|team| graph.team(team));
            let view = view.map_or_else(|| "nobody".to_owned(), |team| team.id.to_string());
            format!("/teams/{view}?asset={}", group.id)
        }),
        [] | [_, _, ..] => None,
    };
    Ok(Answer {
        page,
        quiet: sources.filter_map(|source| source.quiet_since(now()).map(|since| (source.name, since))).collect(),
        failing: starts.iter().map(|ix| graph.full_name(*ix)).collect(),
        short: starts.iter().filter_map(|ix| graph.group(*ix)).filter_map(short).collect(),
        impact: graph.impact_of_all(&starts),
        notes,
        changes: changes.into_iter().map(|(_, at, words)| (at, words)).collect(),
    })
}

/// The same for the command line. It reads the database itself, so it also answers when the web app is what fails.
pub async fn impact(store: &Store, args: &ImpactArgs) -> anyhow::Result<String> {
    let graph = Graph::build(store.load_graph().await?.input);
    let answer = answer(&graph, store, &args.names).await?;
    Ok(if args.json { serde_json::to_string_pretty(&as_json(&graph, &answer))? } else { as_text(&graph, &answer) })
}
