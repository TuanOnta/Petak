//! What changed recently.

use petak_core::ids::AssetId;
use serde_json::Value;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::{Result, Store, assets::anywhere};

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

/// Which changes to look for.
#[derive(Clone, Debug, Default)]
pub struct ChangeFilter {
    /// Only older ones than this.
    pub before: Option<i64>,
    /// From this moment on.
    pub since: Option<OffsetDateTime>,
    /// Up to this moment, and without it.
    pub until: Option<OffsetDateTime>,
    /// Only changes of these assets. `None` means all of them.
    pub assets: Option<Vec<AssetId>>,
    /// And who started or stopped calling this one.
    pub called: Option<AssetId>,
    /// Words in the name of the asset, or in the name of what it is connected to.
    pub words: Vec<String>,
}

impl ChangeFilter {
    fn ids(&self) -> Option<Vec<Uuid>> {
        self.assets.as_ref().map(|ids| ids.iter().map(|id| id.0).collect())
    }

    fn patterns(&self) -> Vec<String> {
        self.words.iter().map(|word| anywhere(word)).collect()
    }
}

impl Store {
    /// The latest changes, newest first.
    pub async fn changes(&self, filter: &ChangeFilter, limit: i64) -> Result<Vec<ChangeRow>> {
        let (ids, patterns) = (filter.ids(), filter.patterns());
        Ok(sqlx::query!(
            r#"SELECT c.id AS "id!", c.at AS "at!", c.kind AS "kind!", c.asset_id AS "asset_id!", a.name AS "name!",
                      c.other_id AS "other_id?", o.name AS "other_name?", c.details AS "details!"
               FROM changes c
               JOIN assets a ON a.id = c.asset_id
               LEFT JOIN assets o ON o.id = c.other_id
               WHERE ($2::bigint IS NULL OR c.id < $2) AND ($3::timestamptz IS NULL OR c.at >= $3)
                 AND ($7::timestamptz IS NULL OR c.at < $7)
                 AND ($4::uuid[] IS NULL OR c.asset_id = ANY($4) OR c.other_id = $6)
                 AND (a.search_name LIKE ALL($5) OR o.search_name LIKE ALL($5))
               ORDER BY c.id DESC LIMIT $1"#,
            limit,
            filter.before,
            filter.since,
            ids.as_deref(),
            &patterns,
            filter.called.map(|id| id.0),
            filter.until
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

    /// How many changes fit, on all pages together.
    pub async fn count_changes(&self, filter: &ChangeFilter) -> Result<i64> {
        let (ids, patterns) = (filter.ids(), filter.patterns());
        Ok(sqlx::query_scalar!(
            r#"SELECT count(*) AS "total!"
               FROM changes c
               JOIN assets a ON a.id = c.asset_id
               LEFT JOIN assets o ON o.id = c.other_id
               WHERE ($1::timestamptz IS NULL OR c.at >= $1) AND ($2::uuid[] IS NULL OR c.asset_id = ANY($2))
                 AND (a.search_name LIKE ALL($3) OR o.search_name LIKE ALL($3)) AND ($4::timestamptz IS NULL OR c.at < $4)"#,
            filter.since,
            ids.as_deref(),
            &patterns,
            filter.until
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// How many changes there were on every day, where the clock is so many minutes ahead of UTC. Days without any are
    /// left out.
    pub async fn changes_by_day(&self, filter: &ChangeFilter, ahead: i32) -> Result<Vec<(Date, i64)>> {
        let (ids, patterns) = (filter.ids(), filter.patterns());
        Ok(sqlx::query!(
            r#"SELECT (c.at AT TIME ZONE 'UTC' + make_interval(mins => $1))::date AS "day!", count(*) AS "changes!"
               FROM changes c
               JOIN assets a ON a.id = c.asset_id
               LEFT JOIN assets o ON o.id = c.other_id
               WHERE ($2::timestamptz IS NULL OR c.at >= $2) AND ($3::uuid[] IS NULL OR c.asset_id = ANY($3))
                 AND (a.search_name LIKE ALL($4) OR o.search_name LIKE ALL($4))
               GROUP BY 1 ORDER BY 1"#,
            ahead,
            filter.since,
            ids.as_deref(),
            &patterns
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| (row.day, row.changes))
        .collect())
    }

    /// What these assets needed until lately, with who needed it. When something disappears, its connections disappear
    /// with it, so the graph itself does not know any more who missed it first.
    pub async fn lost_needs(&self, from: &[AssetId], since: OffsetDateTime) -> Result<Vec<(AssetId, AssetId)>> {
        let from: Vec<Uuid> = from.iter().map(|id| id.0).collect();
        Ok(sqlx::query!(
            "SELECT e.from_id, e.to_id FROM edges e JOIN assets a ON a.id = e.to_id
             WHERE e.from_id = ANY($1) AND e.missing_since > $2 AND a.missing_since > $2 AND a.parent_id IS NULL
             LIMIT 1000",
            &from,
            since
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| (row.from_id.into(), row.to_id.into()))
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
