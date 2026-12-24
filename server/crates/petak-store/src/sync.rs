//! Saves a snapshot. Either all of it is saved, or nothing is.

use std::{
    collections::{BTreeSet, HashMap},
    time::Instant,
};

use petak_core::{
    ids::{AssetId, SourceId, TeamId},
    snapshot::{End, Snapshot, SnapshotAsset, SnapshotEdge},
    sync::{self, AssetChange, EdgeChange, EdgePlan, Known, KnownAsset, KnownEdge},
    types::{AssetType, EdgeKind, KnownType, Technology},
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};

use crate::{
    BATCH, Result, Store, StoreError, calls,
    owners::{self, Scope},
    raise_version,
    sources::SyncStatus,
};

/// Pods come and go all day. Missing ones are kept this long.
const KEEP_MEMBERS: Duration = Duration::days(7);
const KEEP_EDGES: Duration = Duration::days(30);
const KEEP_CHANGES: Duration = Duration::days(90);
/// A collector can send one every minute.
const KEEP_RUNS: Duration = Duration::days(90);
/// So many new assets change how PostgreSQL should look for them.
const MANY: u32 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub run: i64,
    pub complete: bool,
    pub problems: Vec<String>,
    pub seen: u32,
    pub added: u32,
    pub missing: u32,
}

/// One number per source, so that two syncs of it never run at once.
fn lock_key(source: SourceId) -> i64 {
    let (high, low) = source.0.as_u64_pair();
    i64::from_ne_bytes((high ^ low).to_ne_bytes())
}

impl Store {
    /// Shows that a sync has started, before anything is saved.
    pub async fn start_sync(&self, source: SourceId, now: OffsetDateTime) -> Result<i64> {
        let run = sqlx::query_scalar!(
            "INSERT INTO sync_runs (source_id, status, started_at) SELECT id, 'running', $2 FROM sources WHERE id = $1 RETURNING id",
            source.0,
            now
        )
        .fetch_optional(&self.pool)
        .await?;
        run.ok_or(StoreError::NotFound)
    }

    pub async fn fail_sync(&self, run: i64, problem: &str, now: OffsetDateTime) -> Result<()> {
        sqlx::query!(
            "UPDATE sync_runs SET status = 'failed', finished_at = $2, problems = $3 WHERE id = $1 AND status = 'running'",
            run,
            now,
            json!([problem])
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Saves a snapshot and closes its run, whatever happens.
    pub async fn sync(&self, source: SourceId, snapshot: Snapshot, now: OffsetDateTime) -> Result<Outcome> {
        let run = self.start_sync(source, now).await?;
        let clock = Instant::now();
        let done = self.save_snapshot(source, run, snapshot, now, clock).await;
        if let Err(error) = &done {
            let problem = match error {
                StoreError::Busy => "Another sync of this source was still running",
                StoreError::Database(_)
                | StoreError::Migrate(_)
                | StoreError::Unreadable(_)
                | StoreError::NotFound
                | StoreError::Taken => "petak could not save this snapshot",
            };
            self.fail_sync(run, problem, now + clock.elapsed()).await?;
        }
        done
    }

    async fn save_snapshot(
        &self,
        source: SourceId,
        run: i64,
        snapshot: Snapshot,
        now: OffsetDateTime,
        clock: Instant,
    ) -> Result<Outcome> {
        let mut tx = self.begin().await?;
        let locked = sqlx::query_scalar!(r#"SELECT pg_try_advisory_xact_lock($1) AS "locked!""#, lock_key(source))
            .fetch_one(&mut *tx)
            .await?;
        if !locked {
            return Err(StoreError::Busy);
        }
        let known = known(&mut tx, source).await?;
        let plan = sync::plan(snapshot, &known);

        let teams = team_ids(&mut tx, plan.groups.iter().chain(&plan.members)).await?;
        let mut ids: HashMap<String, AssetId> = HashMap::with_capacity(plan.groups.len() + plan.members.len());
        for part in plan.groups.chunks(BATCH) {
            save_assets(&mut tx, source, part, plan.complete, &HashMap::new(), &teams, &mut ids, now).await?;
        }
        // Members take the team of their group, so the groups are decided first.
        owners::work_out(&mut tx, Scope::Source(source), !known.first, now).await?;
        let homes = homes(&mut tx, source).await?;
        for part in plan.members.chunks(BATCH) {
            save_assets(&mut tx, source, part, plan.complete, &homes, &teams, &mut ids, now).await?;
        }
        if plan.added > MANY {
            // PostgreSQL knows nothing about new rows yet, and would search through all of them again and again.
            sqlx::query!("ANALYZE assets").execute(&mut *tx).await?;
        }
        let missing: Vec<_> = plan.missing.iter().map(|id| id.0).collect();
        sqlx::query!("UPDATE assets SET missing_since = $2 WHERE id = ANY($1)", &missing, now)
            .execute(&mut *tx)
            .await?;

        let known_edges = known_edges(&mut tx, source).await?;
        let at = at_addresses(&mut tx, &plan.edges).await?;
        let edges = sync::plan_edges(plan.edges, &ids, &at, &known, &known_edges, plan.complete);
        save_edges(&mut tx, source, &edges, now).await?;
        calls::save_clues(&mut tx, source, plan.clues, &ids, plan.complete).await?;

        write_asset_changes(&mut tx, &plan.changes, &ids, now).await?;
        write_edge_changes(&mut tx, &edges.changes, now).await?;

        let status = if plan.complete { SyncStatus::Complete } else { SyncStatus::Partial };
        sqlx::query!(
            "UPDATE sync_runs SET status = $2, finished_at = greatest($3, started_at), seen = $4, added = $5, missing = $6,
                                  problems = $7
             WHERE id = $1",
            run,
            status.id(),
            now + clock.elapsed(),
            plan.seen as i32,
            plan.added as i32,
            plan.gone as i32,
            json!(plan.problems)
        )
        .execute(&mut *tx)
        .await?;
        tidy(&mut tx, source, now).await?;
        if known.accept_small {
            sqlx::query!("UPDATE sources SET accept_small = false WHERE id = $1", source.0).execute(&mut *tx).await?;
        }
        raise_version(&mut tx).await?;
        tx.commit().await?;
        Ok(Outcome {
            run,
            complete: plan.complete,
            problems: plan.problems,
            seen: plan.seen,
            added: plan.added,
            missing: plan.gone,
        })
    }
}

/// The types for which [`AssetType::is_task`] is true.
fn task_types() -> Vec<String> {
    let tasks = KnownType::ALL.iter().filter(|kind| AssetType::Known(**kind).is_task());
    tasks.map(|kind| kind.id().to_owned()).collect()
}

async fn known(tx: &mut PgConnection, source: SourceId) -> Result<Known> {
    let row = sqlx::query!(
        r#"SELECT accept_small,
                  NOT EXISTS (SELECT 1 FROM sync_runs r WHERE r.source_id = s.id AND r.status IN ('complete', 'partial')) AS "first!"
           FROM sources s WHERE id = $1"#,
        source.0
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(StoreError::NotFound)?;
    let assets = sqlx::query!(
        r#"SELECT id, external_id, parent_id, missing_since IS NOT NULL AS "missing!", type = ANY($2) AS "task!"
           FROM assets WHERE source_id = $1"#,
        source.0,
        &task_types()
    )
    .fetch_all(tx)
    .await?
    .into_iter()
    .map(|row| KnownAsset {
        id: row.id.into(),
        external_id: row.external_id,
        parent: row.parent_id.map(Into::into),
        missing: row.missing,
        task: row.task,
    })
    .collect();
    Ok(Known { first: row.first, accept_small: row.accept_small, assets })
}

/// The asset at every address that these edges name, when there is exactly one. A Service with an outside name is only
/// another word for what it leads to, so it does not count.
async fn at_addresses(tx: &mut PgConnection, edges: &[SnapshotEdge]) -> Result<HashMap<String, AssetId>> {
    let wanted: BTreeSet<&String> = edges
        .iter()
        .flat_map(|edge| [&edge.from, &edge.to])
        .filter_map(|end| match end {
            End::At(address) => Some(address),
            End::Here(_) | End::Other(_) => None,
        })
        .collect();
    if wanted.is_empty() {
        return Ok(HashMap::new());
    }
    let list: Vec<String> = wanted.iter().map(|address| (*address).clone()).collect();
    let rows = sqlx::query!(
        r#"SELECT a.id, a.details->>'addresses' AS "addresses!" FROM assets a JOIN sources s ON s.id = a.source_id
           WHERE a.parent_id IS NULL AND a.missing_since IS NULL
             AND string_to_array(a.details->>'addresses', ', ') && $1
             AND NOT (s.kind = 'kubernetes' AND a.type = $2)"#,
        &list,
        KnownType::ExternalApi.id()
    )
    .fetch_all(tx)
    .await?;
    let mut found: HashMap<String, Option<AssetId>> = HashMap::new();
    for row in &rows {
        for address in row.addresses.split(", ").filter(|address| wanted.contains(&(*address).to_owned())) {
            found.entry(address.to_owned()).and_modify(|only| *only = None).or_insert(Some(row.id.into()));
        }
    }
    Ok(found.into_iter().filter_map(|(address, id)| Some((address, id?))).collect())
}

async fn known_edges(tx: &mut PgConnection, source: SourceId) -> Result<Vec<KnownEdge>> {
    sqlx::query!(
        r#"SELECT id, from_id, to_id, kind, missing_since IS NOT NULL AS "missing!" FROM edges WHERE source_id = $1"#,
        source.0
    )
    .fetch_all(tx)
    .await?
    .into_iter()
    .map(|row| {
        Ok(KnownEdge {
            id: row.id.into(),
            from: row.from_id.into(),
            to: row.to_id.into(),
            kind: EdgeKind::from_id(&row.kind)
                .ok_or_else(|| StoreError::Unreadable(format!("a connection of the kind {}", row.kind)))?,
            missing: row.missing,
        })
    })
    .collect()
}

/// The teams that the source names, by their name in lower case.
async fn team_ids(
    tx: &mut PgConnection,
    assets: impl Iterator<Item = &SnapshotAsset>,
) -> Result<HashMap<String, TeamId>> {
    if assets.filter_map(|asset| asset.team.as_ref()).next().is_none() {
        return Ok(HashMap::new());
    }
    Ok(sqlx::query!(r#"SELECT id, lower(name) AS "name!" FROM teams"#)
        .fetch_all(tx)
        .await?
        .into_iter()
        .map(|row| (row.name, row.id.into()))
        .collect())
}

/// The group that a member belongs to, and the team that owns it.
#[derive(Clone, Copy)]
struct Home {
    group: AssetId,
    team: Option<uuid::Uuid>,
}

async fn homes(tx: &mut PgConnection, source: SourceId) -> Result<HashMap<String, Home>> {
    Ok(sqlx::query!("SELECT external_id, id, team_id FROM assets WHERE source_id = $1 AND parent_id IS NULL", source.0)
        .fetch_all(tx)
        .await?
        .into_iter()
        .map(|row| (row.external_id, Home { group: row.id.into(), team: row.team_id }))
        .collect())
}

/// Members are saved after `owners::work_out`, because they take the team that their group has by then.
///
/// A sync that is not `complete` can know an asset only from hearsay, such as a Deployment from its pods. It adds to
/// what is stored, and takes nothing away. Otherwise one missing permission would also cost the owners.
#[expect(clippy::too_many_arguments, reason = "every one of them is a different part of the same sync")]
async fn save_assets(
    tx: &mut PgConnection,
    source: SourceId,
    assets: &[SnapshotAsset],
    complete: bool,
    homes: &HashMap<String, Home>,
    teams: &HashMap<String, TeamId>,
    ids: &mut HashMap<String, AssetId>,
    now: OffsetDateTime,
) -> Result<()> {
    let texts =
        |pick: fn(&SnapshotAsset) -> &str| -> Vec<String> { assets.iter().map(|one| pick(one).to_owned()).collect() };
    let types: Vec<AssetType> = assets.iter().map(|asset| AssetType::from_text(&asset.asset_type)).collect();
    let type_ids: Vec<String> = types.iter().map(|kind| kind.id().to_owned()).collect();
    let home = |asset: &SnapshotAsset| asset.parent.as_ref().and_then(|parent| homes.get(parent)).copied();
    let parent_ids: Vec<Option<uuid::Uuid>> = assets.iter().map(|asset| home(asset).map(|home| home.group.0)).collect();
    let owners: Vec<Option<uuid::Uuid>> = assets.iter().map(|asset| home(asset).and_then(|home| home.team)).collect();
    let technologies: Vec<Option<String>> = assets
        .iter()
        .map(|asset| asset.technology.as_deref().and_then(Technology::from_id).map(|known| known.id().to_owned()))
        .collect();
    let namespaces: Vec<Option<String>> = assets.iter().map(|asset| asset.namespace.clone()).collect();
    let labels: Vec<Value> = assets.iter().map(|asset| json!(asset.labels)).collect();
    let details: Vec<Value> = assets.iter().map(|asset| json!(asset.details)).collect();
    let team_ids: Vec<Option<uuid::Uuid>> = assets
        .iter()
        .map(|asset| asset.team.as_ref().and_then(|team| teams.get(&team.trim().to_lowercase())).map(|id| id.0))
        .collect();
    let rows = sqlx::query!(
        "INSERT INTO assets (source_id, external_id, parent_id, type, raw_type, technology, name, namespace, labels,
                             details, source_team_id, team_id, team_reason, first_seen_at, last_seen_at)
         SELECT $1, u.external_id, u.parent_id, u.type, u.raw_type, u.technology, u.name, u.namespace, u.labels,
                u.details, u.team_id, u.owner_id, CASE WHEN u.owner_id IS NOT NULL THEN 'parent' END, $13, $13
         FROM UNNEST($2::text[], $3::uuid[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[], $9::jsonb[],
                     $10::jsonb[], $11::uuid[], $12::uuid[])
              AS u(external_id, parent_id, type, raw_type, technology, name, namespace, labels, details, team_id, owner_id)
         ON CONFLICT (source_id, external_id) DO UPDATE SET
             parent_id = EXCLUDED.parent_id, type = EXCLUDED.type, raw_type = EXCLUDED.raw_type,
             technology = CASE WHEN $14 THEN EXCLUDED.technology ELSE coalesce(EXCLUDED.technology, assets.technology) END,
             name = EXCLUDED.name, namespace = EXCLUDED.namespace,
             labels = CASE WHEN $14 THEN EXCLUDED.labels ELSE assets.labels || EXCLUDED.labels END,
             details = EXCLUDED.details, source_team_id = EXCLUDED.source_team_id,
             -- The owner of a group was already decided. Only a member is told here.
             team_id = CASE WHEN EXCLUDED.parent_id IS NULL THEN assets.team_id ELSE EXCLUDED.team_id END,
             team_reason = CASE WHEN EXCLUDED.parent_id IS NULL THEN assets.team_reason ELSE EXCLUDED.team_reason END,
             team_rule_id = CASE WHEN EXCLUDED.parent_id IS NULL THEN assets.team_rule_id END,
             last_seen_at = EXCLUDED.last_seen_at, missing_since = NULL
         RETURNING id, external_id",
        source.0,
        &texts(|asset| &asset.external_id),
        &parent_ids as &[Option<uuid::Uuid>],
        &type_ids,
        &texts(|asset| &asset.asset_type),
        &technologies as &[Option<String>],
        &texts(|asset| &asset.name),
        &namespaces as &[Option<String>],
        &labels,
        &details,
        &team_ids as &[Option<uuid::Uuid>],
        &owners as &[Option<uuid::Uuid>],
        now,
        complete
    )
    .fetch_all(tx)
    .await?;
    ids.extend(rows.into_iter().map(|row| (row.external_id, row.id.into())));
    Ok(())
}

async fn save_edges(tx: &mut PgConnection, source: SourceId, plan: &EdgePlan, now: OffsetDateTime) -> Result<()> {
    for part in plan.seen.chunks(BATCH) {
        let from: Vec<_> = part.iter().map(|edge| edge.from.0).collect();
        let to: Vec<_> = part.iter().map(|edge| edge.to.0).collect();
        let kinds: Vec<String> = part.iter().map(|edge| edge.kind.id().to_owned()).collect();
        let evidence: Vec<Value> = part.iter().map(|edge| json!(edge.evidence)).collect();
        // An asset of another source can be removed while a file is being read. Its edges are left out.
        sqlx::query!(
            "INSERT INTO edges (from_id, to_id, kind, source_id, evidence, last_seen_at)
             SELECT u.from_id, u.to_id, u.kind, $1, u.evidence, $6
             FROM UNNEST($2::uuid[], $3::uuid[], $4::text[], $5::jsonb[]) AS u(from_id, to_id, kind, evidence)
             JOIN assets f ON f.id = u.from_id
             JOIN assets t ON t.id = u.to_id
             ON CONFLICT (from_id, to_id, kind, source_id) DO UPDATE SET
                 evidence = EXCLUDED.evidence, last_seen_at = EXCLUDED.last_seen_at, missing_since = NULL",
            source.0,
            &from,
            &to,
            &kinds,
            &evidence,
            now
        )
        .execute(&mut *tx)
        .await?;
    }
    let missing: Vec<_> = plan.missing.iter().map(|id| id.0).collect();
    sqlx::query!("UPDATE edges SET missing_since = $2 WHERE id = ANY($1)", &missing, now).execute(tx).await?;
    Ok(())
}

async fn write_asset_changes(
    tx: &mut PgConnection,
    changes: &[AssetChange],
    ids: &HashMap<String, AssetId>,
    now: OffsetDateTime,
) -> Result<()> {
    let nothing = || json!({});
    let rows: Vec<(uuid::Uuid, &str, Value)> = changes
        .iter()
        .filter_map(|change| match change {
            AssetChange::Added { external_id } => Some((ids.get(external_id)?.0, "asset_added", nothing())),
            AssetChange::Returned { external_id } => Some((ids.get(external_id)?.0, "asset_returned", nothing())),
            AssetChange::Missing { id } => Some((id.0, "asset_missing", nothing())),
            AssetChange::MembersMissing { external_id, lost, of } => {
                Some((ids.get(external_id)?.0, "members_missing", json!({ "lost": lost, "of": of })))
            }
        })
        .collect();
    for part in rows.chunks(BATCH) {
        let assets: Vec<_> = part.iter().map(|(id, ..)| *id).collect();
        let kinds: Vec<String> = part.iter().map(|(_, kind, _)| (*kind).to_owned()).collect();
        let details: Vec<Value> = part.iter().map(|(.., details)| details.clone()).collect();
        sqlx::query!(
            "INSERT INTO changes (at, kind, asset_id, details)
             SELECT $1, u.kind, u.asset_id, u.details
             FROM UNNEST($2::uuid[], $3::text[], $4::jsonb[]) AS u(asset_id, kind, details)",
            now,
            &assets,
            &kinds,
            &details
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

pub(crate) async fn write_edge_changes(
    tx: &mut PgConnection,
    changes: &[EdgeChange],
    now: OffsetDateTime,
) -> Result<()> {
    for part in changes.chunks(BATCH) {
        let from: Vec<_> = part.iter().map(|change| change.from.0).collect();
        let to: Vec<_> = part.iter().map(|change| change.to.0).collect();
        let kinds: Vec<String> =
            part.iter().map(|change| if change.added { "edge_added" } else { "edge_missing" }.to_owned()).collect();
        let details: Vec<Value> = part.iter().map(|change| json!({ "kind": change.kind.id() })).collect();
        sqlx::query!(
            "INSERT INTO changes (at, kind, asset_id, other_id, details)
             SELECT $1, u.kind, u.from_id, u.to_id, u.details
             FROM UNNEST($2::uuid[], $3::uuid[], $4::text[], $5::jsonb[]) AS u(from_id, to_id, kind, details)",
            now,
            &from,
            &to,
            &kinds,
            &details
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Removes what has been gone for long enough.
async fn tidy(tx: &mut PgConnection, source: SourceId, now: OffsetDateTime) -> Result<()> {
    // Clusters start tasks all day long, and nobody wants to clean up after each of them. Nodes are replaced too, but for a
    // few days people want to know which one is gone. The same goes for a kind that petak does not know, such as a run of a
    // pipeline. What others rely on stays, and so does whatever somebody has said something about.
    sqlx::query!(
        "DELETE FROM assets a USING sources s
         WHERE a.source_id = $1 AND s.id = $1 AND s.kind = 'kubernetes' AND a.parent_id IS NULL
           AND (a.missing_since IS NOT NULL AND a.type = ANY($2) OR a.missing_since < $3 AND a.type = ANY($4))
           AND NOT EXISTS (SELECT 1 FROM edges e WHERE e.to_id = a.id AND e.kind <> 'runs_on')
           AND NOT EXISTS (SELECT 1 FROM edges e WHERE e.from_id = a.id AND e.source_id IS NULL)
           AND NOT EXISTS (SELECT 1 FROM manual_owners m WHERE m.asset_id = a.id)
           AND NOT EXISTS (SELECT 1 FROM notes n WHERE n.asset_id = a.id)",
        source.0,
        &task_types(),
        now - KEEP_MEMBERS,
        &[AssetType::UNKNOWN_ID, KnownType::KubernetesNode.id()].map(str::to_owned)
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM assets WHERE parent_id IS NOT NULL AND missing_since < $1", now - KEEP_MEMBERS)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM edges WHERE source_id IS NOT NULL AND missing_since < $1", now - KEEP_EDGES)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM changes WHERE at < $1", now - KEEP_CHANGES).execute(&mut *tx).await?;
    // The last good one stays, however old it is. Without it, the next one would look like the first.
    sqlx::query!(
        "DELETE FROM sync_runs old WHERE old.source_id = $1 AND old.started_at < $2
           AND EXISTS (SELECT 1 FROM sync_runs newer WHERE newer.source_id = $1 AND newer.started_at > old.started_at
                       AND newer.status IN ('complete', 'partial'))",
        source.0,
        now - KEEP_RUNS
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM sessions WHERE expires_at < $1", now).execute(tx).await?;
    Ok(())
}
