//! Looking up single assets.

use petak_core::{
    ids::{AssetId, RuleId, SourceId, TeamId},
    types::{AssetType, Technology},
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Actor, Result, Store, StoreError, audit, raise_version, sources::SourceKind};

/// Words that the search index looks up. Any further words are checked on what it finds.
const INDEXED_WORDS: usize = 4;

#[derive(Clone, Debug)]
pub struct Found {
    pub id: AssetId,
    pub name: String,
    pub asset_type: AssetType,
    /// The group this is a member of.
    pub parent: Option<AssetId>,
    pub missing_since: Option<OffsetDateTime>,
}

#[derive(Clone, Debug)]
pub struct AssetRow {
    pub id: AssetId,
    pub name: String,
    pub asset_type: AssetType,
    pub technology: Option<Technology>,
    pub namespace: Option<String>,
    pub labels: Value,
    pub details: Value,
    pub parent: Option<AssetId>,
    pub source: SourceId,
    pub source_name: String,
    pub source_kind: SourceKind,
    pub team: Option<TeamId>,
    pub team_reason: Option<String>,
    pub team_rule: Option<RuleId>,
    /// The person who chose the owner.
    pub team_set_by: Option<String>,
    pub first_seen_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    pub missing_since: Option<OffsetDateTime>,
}

#[derive(Clone, Debug)]
pub struct MemberRow {
    pub id: AssetId,
    pub name: String,
    pub search_name: String,
    pub hosts: Vec<String>,
    pub first_seen_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    pub missing_since: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, Default)]
pub struct MemberFilter {
    /// Every word is in the name or in the name of the host.
    pub words: Vec<String>,
    /// Only members that are missing, or only the ones that are there. `None` means both.
    pub missing: Option<bool>,
}

/// Where a page of members starts.
#[derive(Clone, Debug)]
pub enum MemberPage {
    First,
    After(String, AssetId),
    Before(String, AssetId),
}

/// A `LIKE` pattern that finds the text anywhere. `%` and `_` mean themselves.
pub(crate) fn anywhere(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for letter in text.chars() {
        if matches!(letter, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(letter);
    }
    pattern.push('%');
    pattern
}

impl Store {
    /// Finds assets whose name holds every word. `exact` is the whole text in its search form.
    pub async fn search(&self, words: &[String], exact: &str, limit: i64) -> Result<Vec<Found>> {
        let patterns: Vec<String> = words.iter().map(|word| anywhere(word)).collect();
        let word = |number: usize| patterns.get(number).cloned().unwrap_or_else(|| "%".to_owned());
        let more: Vec<String> = patterns.iter().skip(INDEXED_WORDS).cloned().collect();
        let mut tx = self.begin().await?;
        // Which index helps depends on the words, so every search gets its own plan. Only here: forcing
        // it everywhere would also plan every check of a foreign key again.
        sqlx::query!("SET LOCAL plan_cache_mode = force_custom_plan").execute(&mut *tx).await?;
        let rows = sqlx::query!(
            r#"SELECT id, name, type AS type_id, raw_type, parent_id, missing_since
               FROM assets
               WHERE search_name LIKE $1 AND search_name LIKE $2 AND search_name LIKE $3 AND search_name LIKE $4
                 AND search_name LIKE ALL($5)
               ORDER BY search_name = $6 DESC, parent_id IS NULL DESC, length(name), name, id
               LIMIT $7"#,
            word(0),
            word(1),
            word(2),
            word(3),
            &more,
            exact,
            limit
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| Found {
                id: row.id.into(),
                asset_type: AssetType::from_columns(&row.type_id, &row.raw_type),
                name: row.name,
                parent: row.parent_id.map(Into::into),
                missing_since: row.missing_since,
            })
            .collect())
    }

    pub async fn asset(&self, id: AssetId) -> Result<AssetRow> {
        let row = sqlx::query!(
            r#"SELECT a.id AS "id!", a.name AS "name!", a.type AS "type_id!", a.raw_type AS "raw_type!",
                      a.technology AS "technology?", a.namespace AS "namespace?", a.labels AS "labels!",
                      a.details AS "details!", a.parent_id AS "parent_id?", a.source_id AS "source_id!",
                      s.name AS "source_name!", s.kind AS "source_kind!", a.team_id AS "team_id?",
                      a.team_reason AS "team_reason?", a.team_rule_id AS "team_rule_id?", u.display_name AS "set_by?",
                      a.first_seen_at AS "first_seen_at!", a.last_seen_at AS "last_seen_at!",
                      a.missing_since AS "missing_since?"
               FROM assets a
               JOIN sources s ON s.id = a.source_id
               LEFT JOIN manual_owners m ON m.asset_id = coalesce(a.parent_id, a.id)
               LEFT JOIN users u ON u.id = m.set_by
               WHERE a.id = $1"#,
            id.0
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(StoreError::NotFound)?;
        Ok(AssetRow {
            id: row.id.into(),
            asset_type: AssetType::from_columns(&row.type_id, &row.raw_type),
            name: row.name,
            technology: row.technology.as_deref().and_then(Technology::from_id),
            namespace: row.namespace,
            labels: row.labels,
            details: row.details,
            parent: row.parent_id.map(Into::into),
            source: row.source_id.into(),
            source_name: row.source_name,
            source_kind: SourceKind::from_id(&row.source_kind)?,
            team: row.team_id.map(Into::into),
            team_reason: row.team_reason,
            team_rule: row.team_rule_id.map(Into::into),
            team_set_by: row.set_by,
            first_seen_at: row.first_seen_at,
            last_seen_at: row.last_seen_at,
            missing_since: row.missing_since,
        })
    }

    /// One page of members, sorted by name.
    pub async fn members(
        &self,
        group: AssetId,
        filter: &MemberFilter,
        page: &MemberPage,
        limit: i64,
    ) -> Result<Vec<MemberRow>> {
        let patterns: Vec<String> = filter.words.iter().map(|word| anywhere(word)).collect();
        let (backwards, name, id) = match page {
            MemberPage::First => (false, None, None),
            MemberPage::After(name, id) => (false, Some(name.as_str()), Some(id.0)),
            MemberPage::Before(name, id) => (true, Some(name.as_str()), Some(id.0)),
        };
        let mut rows = if backwards {
            sqlx::query_as!(
                MemberColumns,
                r#"SELECT m.id AS "id!", m.name AS "name!", m.search_name AS "search_name!",
                          m.first_seen_at AS "first_seen_at!", m.last_seen_at AS "last_seen_at!",
                          m.missing_since AS "missing_since?",
                          coalesce(h.names, '{}') AS "hosts!", m.details->>'node' AS "node?"
                   FROM assets m
                   LEFT JOIN LATERAL (
                       SELECT array_agg(host.name ORDER BY host.name) AS names, string_agg(host.search_name, ' ') AS search
                       FROM edges e JOIN assets host ON host.id = e.to_id
                       WHERE e.from_id = m.id AND e.kind = 'runs_on' AND (e.missing_since IS NULL OR m.missing_since IS NOT NULL)
                   ) h ON true
                   WHERE m.parent_id = $1
                     AND ($2::boolean IS NULL OR (m.missing_since IS NOT NULL) = $2)
                     AND (m.search_name LIKE ALL($3)
                          OR coalesce(h.search, translate(lower(m.details->>'node'), '-_./', '    ')) LIKE ALL($3))
                     AND (m.search_name, m.id) < ($4::text, $5::uuid)
                   ORDER BY m.search_name DESC, m.id DESC LIMIT $6"#,
                group.0,
                filter.missing,
                &patterns,
                name,
                id,
                limit
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query_as!(
                MemberColumns,
                r#"SELECT m.id AS "id!", m.name AS "name!", m.search_name AS "search_name!",
                          m.first_seen_at AS "first_seen_at!", m.last_seen_at AS "last_seen_at!",
                          m.missing_since AS "missing_since?",
                          coalesce(h.names, '{}') AS "hosts!", m.details->>'node' AS "node?"
                   FROM assets m
                   LEFT JOIN LATERAL (
                       SELECT array_agg(host.name ORDER BY host.name) AS names, string_agg(host.search_name, ' ') AS search
                       FROM edges e JOIN assets host ON host.id = e.to_id
                       WHERE e.from_id = m.id AND e.kind = 'runs_on' AND (e.missing_since IS NULL OR m.missing_since IS NOT NULL)
                   ) h ON true
                   WHERE m.parent_id = $1
                     AND ($2::boolean IS NULL OR (m.missing_since IS NOT NULL) = $2)
                     AND (m.search_name LIKE ALL($3)
                          OR coalesce(h.search, translate(lower(m.details->>'node'), '-_./', '    ')) LIKE ALL($3))
                     AND ($4::text IS NULL OR (m.search_name, m.id) > ($4::text, $5::uuid))
                   ORDER BY m.search_name, m.id LIMIT $6"#,
                group.0,
                filter.missing,
                &patterns,
                name,
                id,
                limit
            )
            .fetch_all(&self.pool)
            .await?
        };
        if backwards {
            rows.reverse();
        }
        Ok(rows.into_iter().map(MemberColumns::into_row).collect())
    }

    /// How many members fit the filter, and how many of them come before the given one.
    pub async fn count_members(
        &self,
        group: AssetId,
        filter: &MemberFilter,
        first: Option<(&str, AssetId)>,
    ) -> Result<(i64, i64)> {
        let patterns: Vec<String> = filter.words.iter().map(|word| anywhere(word)).collect();
        let row = sqlx::query!(
            r#"SELECT count(*) AS "total!",
                      count(*) FILTER (WHERE (m.search_name, m.id) < ($4::text, $5::uuid)) AS "before!"
               FROM assets m
               LEFT JOIN LATERAL (
                   SELECT string_agg(host.search_name, ' ') AS search
                   FROM edges e JOIN assets host ON host.id = e.to_id
                   WHERE cardinality($3::text[]) > 0 AND e.from_id = m.id AND e.kind = 'runs_on'
                     AND (e.missing_since IS NULL OR m.missing_since IS NOT NULL)
               ) h ON true
               WHERE m.parent_id = $1
                 AND ($2::boolean IS NULL OR (m.missing_since IS NOT NULL) = $2)
                 AND (m.search_name LIKE ALL($3)
                          OR coalesce(h.search, translate(lower(m.details->>'node'), '-_./', '    ')) LIKE ALL($3))"#,
            group.0,
            filter.missing,
            &patterns,
            first.map(|(name, _)| name),
            first.map(|(_, id)| id.0)
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((row.total, row.before))
    }

    /// Groups with exactly one of these IDs, outside one source. For references in a CSV file.
    pub async fn look_up(&self, texts: &[String], outside: SourceId) -> Result<Vec<(String, AssetId)>> {
        Ok(sqlx::query!(
            "SELECT external_id, id FROM assets
             WHERE source_id <> $2 AND parent_id IS NULL AND missing_since IS NULL AND external_id = ANY($1)
             LIMIT 200000",
            texts,
            outside.0
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| (row.external_id, row.id.into()))
        .collect())
    }

    /// Removes a group that is missing. One that is still there would only come back with the next sync.
    pub async fn remove_missing(&self, id: AssetId, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let row = sqlx::query!(
            "DELETE FROM assets WHERE id = $1 AND parent_id IS NULL AND missing_since IS NOT NULL RETURNING name, type AS type_id",
            id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let before = json!({ "asset": row.name, "type": row.type_id });
        audit(&mut tx, actor, "asset_removed", &id.to_string(), Some(before), None, now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// Removes every group that has been missing since before this moment, and says how many that were. What people have
    /// said about them is gone with them.
    pub async fn remove_all_missing(&self, before: OffsetDateTime, actor: Actor, now: OffsetDateTime) -> Result<u64> {
        let mut tx = self.begin().await?;
        let done = sqlx::query!("DELETE FROM assets WHERE parent_id IS NULL AND missing_since < $1", before)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if done > 0 {
            audit(&mut tx, actor, "missing_removed", "", None, Some(json!({ "groups": done })), now).await?;
            raise_version(&mut tx).await?;
        }
        tx.commit().await?;
        Ok(done)
    }
}

struct MemberColumns {
    id: Uuid,
    name: String,
    search_name: String,
    first_seen_at: OffsetDateTime,
    last_seen_at: OffsetDateTime,
    missing_since: Option<OffsetDateTime>,
    hosts: Vec<String>,
    node: Option<String>,
}

impl MemberColumns {
    fn into_row(self) -> MemberRow {
        // A source can name the host of an asset without listing the host itself.
        let hosts = if self.hosts.is_empty() { self.node.into_iter().collect() } else { self.hosts };
        MemberRow {
            id: self.id.into(),
            name: self.name,
            search_name: self.search_name,
            hosts,
            first_seen_at: self.first_seen_at,
            last_seen_at: self.last_seen_at,
            missing_since: self.missing_since,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::anywhere;

    #[test]
    fn a_pattern_means_its_letters() {
        assert_eq!(anywhere("50%_a\\"), "%50\\%\\_a\\\\%");
    }
}
