//! Loads a CSV file from the command line, and finds what its rows say about other sources.

use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
};

use anyhow::{Context, bail};
use clap::Args;
use petak_collector::csv::{self, Found};
use petak_core::{
    graph::{Graph, Ix},
    ids::{AssetId, SourceId},
    refer::Lead,
};
use petak_store::{Actor, SourceKind, Store};

use crate::app::now;

#[derive(Args, Debug)]
pub struct ImportArgs {
    /// The CSV file
    file: PathBuf,
    /// The name of the source. A new file for the same source replaces the old one
    #[arg(long)]
    source: String,
    /// Check the file without saving anything
    #[arg(long)]
    check: bool,
}

/// Finds what a file means that is not in it: an ID that another source uses, or else a name. `ids` holds the first ones.
pub fn elsewhere(graph: &Graph, ids: &[(String, AssetId)], source: SourceId) -> impl Fn(&str) -> Found {
    let mut by_id: HashMap<&str, Vec<Ix>> = HashMap::new();
    for (id, asset) in ids {
        by_id.entry(id).or_default().extend(graph.find(*asset));
    }
    let asset = |ix: Ix| graph.group(ix).map_or(Found::Nothing, |group| Found::One(group.id));
    move |text| match by_id.get(text).map(Vec::as_slice) {
        Some([one]) => asset(*one),
        // Two clusters can have the same ID, because it is made from the name.
        Some(several @ [_, _, ..]) => Found::Several(graph.which(several)),
        Some([]) | None => match graph.refer(text, Some(source)) {
            Lead::To(ix) => asset(ix),
            Lead::Several(all) => Found::Several(graph.which(&all)),
            Lead::Nothing => Found::Nothing,
        },
    }
}

pub async fn run(store: &Store, args: ImportArgs) -> anyhow::Result<()> {
    let file = std::fs::read(&args.file).with_context(|| format!("cannot read {}", args.file.display()))?;
    let teams: BTreeSet<String> = store.teams().await?.into_iter().map(|team| team.name.to_lowercase()).collect();
    let sheet = csv::read(&file, None, &teams)?;
    if let Some(error) = sheet.missing_column() {
        bail!("{error} Name the columns name, type, id, team, called_by, runs_on, namespace, or technology.");
    }
    let known = store.find_source(&args.source).await?;
    if let Some(source) = known
        && store.source(source).await?.0 != SourceKind::Csv
    {
        bail!("the source {} reads a cluster, not a file", args.source);
    }
    let rows = sheet.rows;
    let source = known.unwrap_or(SourceId(uuid::Uuid::nil()));
    let ids = store.look_up(&sheet.unanswered(), source).await?;
    let graph = Graph::build(store.load_graph().await?.input);
    let checked = sheet.check(&elsewhere(&graph, &ids, source));
    println!("{} of {rows} rows are fine", checked.snapshot.assets.len());
    for problem in &checked.problems {
        println!("  row {}: {}", problem.row, problem.message);
    }
    if args.check {
        return Ok(());
    }
    if checked.snapshot.assets.is_empty() {
        bail!("there is nothing to import");
    }
    let source = match known {
        Some(source) => source,
        None => store.create_source(SourceKind::Csv, &args.source, None, Actor(None), now()).await?,
    };
    let done = store.sync(source, checked.snapshot, now()).await?;
    println!("{} assets imported, {} new, {} not seen any more", done.seen, done.added, done.missing);
    if !done.complete {
        println!("The import is partial, so nothing was marked missing.");
    }
    Ok(())
}
