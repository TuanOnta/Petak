//! What changed recently.

use petak_core::ids::AssetId;
use serde_json::Value;
use time::OffsetDateTime;

use crate::{Result, Store};

#[derive(Clone, Debug)]
pub struct ChangeRow {
    pub id: i64,
    pub at: OffsetDateTime,
    pub kind: String,
    pub asset: AssetId,
    pub name: String,
    pub other: Option<AssetId>,
    pub other_name: Option<String>,
    pub details: Value,
}

impl Store {
    /// The latest changes, newest first.
    pub async fn changes(&self, limit: i64) -> Result<Vec<ChangeRow>> {
        Ok(sqlx::query!(
            r#"SELECT c.id AS "id!", c.at AS "at!", c.kind AS "kind!", c.asset_id AS "asset_id!", a.name AS "name!",
                      c.other_id AS "other_id?", o.name AS "other_name?", c.details AS "details!"
               FROM changes c
               JOIN assets a ON a.id = c.asset_id
               LEFT JOIN assets o ON o.id = c.other_id
               ORDER BY c.at DESC, c.id DESC LIMIT $1"#,
            limit
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| ChangeRow {
            id: row.id,
            at: row.at,
            kind: row.kind,
            asset: row.asset_id.into(),
            name: row.name,
            other: row.other_id.map(Into::into),
            other_name: row.other_name,
            details: row.details,
        })
        .collect())
    }

    /// The groups that lost members since the given time, with the size they had before. Newest first.
    pub async fn shrunk(&self, since: OffsetDateTime) -> Result<Vec<(AssetId, u32)>> {
        Ok(sqlx::query!(
            r#"SELECT DISTINCT ON (asset_id) asset_id, (details->>'of')::int AS "of!", at
               FROM changes WHERE kind = 'members_missing' AND at > $1 AND details ? 'of'
               ORDER BY asset_id, at DESC LIMIT 5000"#,
            since
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| (row.asset_id.into(), row.of.unsigned_abs()))
        .collect())
    }
}
