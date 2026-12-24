//! Loads a CSV file from the command line.

use std::{collections::BTreeSet, path::PathBuf};

use anyhow::{Context, bail};
use clap::Args;
use petak_collector::csv;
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
    let nobody = petak_core::ids::SourceId(uuid::Uuid::nil());
    let others = store.look_up(&sheet.unanswered(), known.unwrap_or(nobody)).await?;
    let checked = sheet.check(&others);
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
