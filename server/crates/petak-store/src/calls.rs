//! What is known about calls that no source can see: what a person has settled, and what a source allows.

use std::collections::HashMap;

use petak_core::{
    ids::{AssetId, SourceId},
    snapshot::{End, Evidence, SnapshotEdge},
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;

use crate::{Actor, BATCH, Result, Store, StoreError, audit, raise_version};

/// A connection that a source allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClueRow {
    pub from: AssetId,
    pub to: AssetId,
    pub evidence: Evidence,
}

/// Replaces what this source allows. A sync that is not `complete` may not have seen every rule, so it only adds.
pub(crate) async fn save_clues(
    tx: &mut PgConnection,
    source: SourceId,
    clues: Vec<SnapshotEdge>,
    ids: &HashMap<String, AssetId>,
    complete: bool,
) -> Result<()> {
    let id_of = |end: &End| match end {
        End::Here(id) => ids.get(id).copied(),
        End::Other(id) => Some(*id),
        End::At(_) => None,
    };
    let rows: Vec<(uuid::Uuid, uuid::Uuid, Value)> = clues
        .iter()
        .filter_map(|clue| Some((id_of(&clue.from)?.0, id_of(&clue.to)?.0, json!(clue.evidence))))
        .filter(|(from, to, _)| from != to)
        .collect();
    if complete {
        let from: Vec<_> = rows.iter().map(|(from, ..)| *from).collect();
        let to: Vec<_> = rows.iter().map(|(_, to, _)| *to).collect();
        sqlx::query!(
            "DELETE FROM call_clues c WHERE source_id = $1 AND NOT EXISTS (
                 SELECT 1 FROM UNNEST($2::uuid[], $3::uuid[]) AS u(from_id, to_id)
                 WHERE u.from_id = c.from_id AND u.to_id = c.to_id)",
            source.0,
            &from,
            &to
        )
        .execute(&mut *tx)
        .await?;
    }
    for part in rows.chunks(BATCH) {
        let from: Vec<_> = part.iter().map(|(from, ..)| *from).collect();
        let to: Vec<_> = part.iter().map(|(_, to, _)| *to).collect();
        let evidence: Vec<Value> = part.iter().map(|(.., evidence)| evidence.clone()).collect();
        sqlx::query!(
            "INSERT INTO call_clues (from_id, to_id, source_id, evidence)
             SELECT u.from_id, u.to_id, $1, u.evidence
             FROM UNNEST($2::uuid[], $3::uuid[], $4::jsonb[]) AS u(from_id, to_id, evidence)
             ON CONFLICT (from_id, to_id, source_id) DO UPDATE SET evidence = EXCLUDED.evidence
                 WHERE call_clues.evidence <> EXCLUDED.evidence",
            source.0,
            &from,
            &to,
            &evidence
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

impl Store {
    /// What sources allow these groups to call.
    pub async fn call_clues(&self, from: &[AssetId]) -> Result<Vec<ClueRow>> {
        let from: Vec<_> = from.iter().map(|id| id.0).collect();
        Ok(sqlx::query!(
            "SELECT from_id, to_id, evidence FROM call_clues WHERE from_id = ANY($1) ORDER BY from_id, to_id",
            &from
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| ClueRow {
            from: row.from_id.into(),
            to: row.to_id.into(),
            evidence: serde_json::from_value(row.evidence).unwrap_or_default(),
        })
        .collect())
    }

    /// Notes that petak knows everything a group calls, or takes that back.
    pub async fn set_calls_known(&self, asset: AssetId, known: bool, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let name = sqlx::query_scalar!(
            "SELECT name FROM assets WHERE id = $1 AND parent_id IS NULL AND missing_since IS NULL FOR UPDATE",
            asset.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let done = if known {
            sqlx::query!(
                "INSERT INTO known_calls (asset_id, set_by, set_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
                asset.0,
                actor.0.map(|user| user.0),
                now
            )
            .execute(&mut *tx)
            .await?
        } else {
            sqlx::query!("DELETE FROM known_calls WHERE asset_id = $1", asset.0).execute(&mut *tx).await?
        };
        if done.rows_affected() > 0 {
            let shown = |known: bool| json!({ "asset": name, "known": known });
            let (before, after) = (shown(!known), shown(known));
            audit(&mut tx, actor, "calls_known", &asset.to_string(), Some(before), Some(after), now).await?;
            raise_version(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }
}
