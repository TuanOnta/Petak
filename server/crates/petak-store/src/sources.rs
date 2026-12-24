//! Where assets come from, and how the last syncs went.

use petak_core::{ids::SourceId, sync::is_quiet};
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::{
    Actor, Result, Store, StoreError, audit,
    owners::{self, Scope},
    raise_version,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Kubernetes,
    Csv,
}

impl SourceKind {
    pub const fn id(self) -> &'static str {
        match self {
            SourceKind::Kubernetes => "kubernetes",
            SourceKind::Csv => "csv",
        }
    }

    pub fn from_id(id: &str) -> Result<Self> {
        match id {
            "kubernetes" => Ok(SourceKind::Kubernetes),
            "csv" => Ok(SourceKind::Csv),
            _ => Err(StoreError::Unreadable(format!("a source of the kind {id}"))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    Running,
    Complete,
    Partial,
    Failed,
}

impl SyncStatus {
    pub const fn id(self) -> &'static str {
        match self {
            SyncStatus::Running => "running",
            SyncStatus::Complete => "complete",
            SyncStatus::Partial => "partial",
            SyncStatus::Failed => "failed",
        }
    }

    pub fn from_id(id: &str) -> Result<Self> {
        match id {
            "running" => Ok(SyncStatus::Running),
            "complete" => Ok(SyncStatus::Complete),
            "partial" => Ok(SyncStatus::Partial),
            "failed" => Ok(SyncStatus::Failed),
            _ => Err(StoreError::Unreadable(format!("a sync with the status {id}"))),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyncRunRow {
    pub id: i64,
    pub status: SyncStatus,
    pub started_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
    pub seen: i32,
    pub added: i32,
    pub missing: i32,
    pub problems: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SourceRow {
    pub id: SourceId,
    pub kind: SourceKind,
    pub name: String,
    pub has_token: bool,
    pub accept_small: bool,
    pub created_at: OffsetDateTime,
    pub last_run: Option<SyncRunRow>,
    /// When the last two good syncs finished, the newest first.
    pub heard: Vec<OffsetDateTime>,
}

impl SourceRow {
    /// When a collector that used to send all the time was last heard, if it has stopped. What it said is old by now.
    pub fn quiet_since(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        let is_quiet = self.kind == SourceKind::Kubernetes && is_quiet(&self.heard, now);
        self.heard.first().copied().filter(|_| is_quiet)
    }
}

pub(crate) fn problems(value: Value) -> Vec<String> {
    serde_json::from_value(value).unwrap_or_default()
}

impl Store {
    pub async fn sources(&self) -> Result<Vec<SourceRow>> {
        sqlx::query!(
            r#"SELECT s.id AS "id!", s.kind AS "kind!", s.name AS "name!", s.token_hash IS NOT NULL AS "has_token!",
                      s.accept_small AS "accept_small!", s.created_at AS "created_at!",
                      r.id AS "run_id?", r.status AS "status?", r.started_at AS "started_at?", r.finished_at AS "finished_at?",
                      r.seen AS "seen?", r.added AS "added?", r.missing AS "missing?", r.problems AS "problems?",
                      ARRAY(SELECT finished_at FROM sync_runs WHERE source_id = s.id AND status IN ('complete', 'partial')
                            ORDER BY started_at DESC, id DESC LIMIT 2) AS "heard!"
               FROM sources s
               LEFT JOIN LATERAL (
                   SELECT * FROM sync_runs WHERE source_id = s.id ORDER BY started_at DESC, id DESC LIMIT 1
               ) r ON true
               ORDER BY lower(s.name) LIMIT 500"#
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| {
            let last_run = match (row.run_id, row.status, row.started_at) {
                (Some(id), Some(status), Some(started_at)) => Some(SyncRunRow {
                    id,
                    status: SyncStatus::from_id(&status)?,
                    started_at,
                    finished_at: row.finished_at,
                    seen: row.seen.unwrap_or_default(),
                    added: row.added.unwrap_or_default(),
                    missing: row.missing.unwrap_or_default(),
                    problems: row.problems.map(problems).unwrap_or_default(),
                }),
                _ => None,
            };
            Ok(SourceRow {
                id: row.id.into(),
                kind: SourceKind::from_id(&row.kind)?,
                name: row.name,
                has_token: row.has_token,
                accept_small: row.accept_small,
                created_at: row.created_at,
                last_run,
                heard: row.heard,
            })
        })
        .collect()
    }

    pub async fn has_sources(&self) -> Result<bool> {
        Ok(sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM sources) AS "any!""#).fetch_one(&self.pool).await?)
    }

    pub async fn find_source(&self, name: &str) -> Result<Option<SourceId>> {
        Ok(sqlx::query_scalar!("SELECT id FROM sources WHERE name = $1", name)
            .fetch_optional(&self.pool)
            .await?
            .map(Into::into))
    }

    pub async fn source(&self, id: SourceId) -> Result<(SourceKind, String)> {
        let row = sqlx::query!("SELECT kind, name FROM sources WHERE id = $1", id.0)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(StoreError::NotFound)?;
        Ok((SourceKind::from_id(&row.kind)?, row.name))
    }

    pub async fn create_source(
        &self,
        kind: SourceKind,
        name: &str,
        token_hash: Option<&str>,
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<SourceId> {
        let mut tx = self.begin().await?;
        let id = sqlx::query_scalar!(
            "INSERT INTO sources (kind, name, token_hash, created_at) VALUES ($1, $2, $3, $4) RETURNING id",
            kind.id(),
            name,
            token_hash,
            now
        )
        .fetch_one(&mut *tx)
        .await?;
        let after = json!({ "name": name, "kind": kind.id() });
        audit(&mut tx, actor, "source_created", &id.to_string(), None, Some(after), now).await?;
        tx.commit().await?;
        Ok(id.into())
    }

    /// Rules that name this source go on naming it. Whatever other rules say is worked out again.
    pub async fn rename_source(&self, id: SourceId, name: &str, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let old = sqlx::query_scalar!("SELECT name FROM sources WHERE id = $1 FOR UPDATE", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        if old == name {
            return Ok(());
        }
        sqlx::query!("UPDATE sources SET name = $2 WHERE id = $1", id.0, name).execute(&mut *tx).await?;
        sqlx::query!(
            "UPDATE team_rules
             SET patterns = ARRAY(SELECT CASE WHEN lower(one) = lower($1) THEN $2 ELSE one END
                                  FROM unnest(patterns) WITH ORDINALITY AS p(one, place) ORDER BY place)
             WHERE field = 'source' AND lower($1) IN (SELECT lower(one) FROM unnest(patterns) AS one)",
            old,
            name
        )
        .execute(&mut *tx)
        .await?;
        owners::work_out(&mut tx, Scope::Source(id), true, now).await?;
        let (before, after) = (json!({ "name": old }), json!({ "name": name }));
        audit(&mut tx, actor, "source_renamed", &id.to_string(), Some(before), Some(after), now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// The old token stops working at once.
    pub async fn replace_token(&self, id: SourceId, token_hash: &str, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let done =
            sqlx::query!("UPDATE sources SET token_hash = $2 WHERE id = $1 AND kind = 'kubernetes'", id.0, token_hash)
                .execute(&mut *tx)
                .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        audit(&mut tx, actor, "source_token_replaced", &id.to_string(), None, None, now).await?;
        Ok(tx.commit().await?)
    }

    pub async fn delete_source(&self, id: SourceId, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let row = sqlx::query!("DELETE FROM sources WHERE id = $1 RETURNING name, kind", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        let before = json!({ "name": row.name, "kind": row.kind });
        audit(&mut tx, actor, "source_deleted", &id.to_string(), Some(before), None, now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// Every source that a collector may send to, with the hash of its token.
    pub async fn token_hashes(&self) -> Result<Vec<(SourceId, String)>> {
        Ok(sqlx::query!(
            r#"SELECT id, token_hash AS "token_hash!" FROM sources WHERE token_hash IS NOT NULL LIMIT 1000"#
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| (row.id.into(), row.token_hash))
        .collect())
    }

    /// The next snapshot of this source counts as complete, even when it is much smaller.
    pub async fn accept_small(&self, run: i64, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let source = sqlx::query_scalar!(
            "UPDATE sources SET accept_small = true
             WHERE id = (SELECT source_id FROM sync_runs WHERE id = $1 AND status = 'partial') RETURNING id",
            run
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        audit(&mut tx, actor, "small_sync_accepted", &source.to_string(), None, Some(json!({ "run": run })), now)
            .await?;
        Ok(tx.commit().await?)
    }

    /// Removes everything on the map. People and the audit log stay. Only for demo data.
    pub async fn clear_map(&self) -> Result<()> {
        let mut tx = self.begin().await?;
        sqlx::query!("TRUNCATE sources, teams, flows RESTART IDENTITY CASCADE").execute(&mut *tx).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// Whatever was running when the server stopped did not finish.
    pub async fn close_interrupted_syncs(&self, now: OffsetDateTime) -> Result<()> {
        sqlx::query!(
            r#"UPDATE sync_runs SET status = 'failed', finished_at = $1, problems = '["petak stopped during this sync"]'
               WHERE status = 'running'"#,
            now
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
