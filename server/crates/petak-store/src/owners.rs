//! Teams, the rules that find owners, and what a person decided.

use std::collections::{BTreeMap, HashMap};

use petak_core::{
    city,
    ids::{AssetId, RuleId, SourceId, TeamId},
    owners::{self, Field, Reason, Rule, Subject},
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Actor, BATCH, Result, Store, StoreError, audit, raise_version};

#[derive(Clone, Debug)]
pub struct TeamRow {
    pub id: TeamId,
    pub name: String,
    pub channel: Option<String>,
    pub link: Option<String>,
    pub city_slot: Option<i32>,
}

/// How to reach a team: what people read, and where a click on it leads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reach<'a> {
    pub channel: Option<&'a str>,
    pub link: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub struct RuleRow {
    pub position: i32,
    pub rule: Rule,
}

/// A rule that has no ID yet, or a changed one that keeps its ID.
#[derive(Clone, Debug)]
pub struct NewRule {
    pub id: Option<RuleId>,
    pub enabled: bool,
    pub field: Field,
    pub patterns: Vec<String>,
    pub team: TeamId,
}

/// `team` is `None` to forget the person's choice and let the rules decide again.
#[derive(Clone, Copy, Debug)]
pub struct Assignment {
    pub asset: AssetId,
    pub team: Option<TeamId>,
}

/// A group with everything that decides its owner.
#[derive(Clone, Debug)]
pub struct SubjectRow {
    pub id: AssetId,
    pub subject: Subject,
    pub manual: Option<TeamId>,
    pub source: Option<TeamId>,
    team: Option<TeamId>,
    reason: Option<String>,
    rule: Option<RuleId>,
    first_seen_at: OffsetDateTime,
}

fn rule_json(rule: &NewRule) -> Value {
    json!({
        "enabled": rule.enabled, "field": rule.field.id(), "labelKey": label_key(&rule.field),
        "patterns": rule.patterns, "team": rule.team,
    })
}

fn label_key(field: &Field) -> Option<&str> {
    match field {
        Field::Label { key } => Some(key),
        Field::Namespace | Field::Name | Field::Type | Field::Source => None,
    }
}

async fn rules(db: &mut PgConnection) -> Result<Vec<RuleRow>> {
    sqlx::query!(
        "SELECT id, position, enabled, field, label_key, patterns, team_id FROM team_rules ORDER BY position LIMIT 5000"
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|row| {
        Ok(RuleRow {
            position: row.position,
            rule: Rule {
                id: row.id.into(),
                enabled: row.enabled,
                field: Field::from_columns(&row.field, row.label_key)
                    .ok_or_else(|| StoreError::Unreadable(format!("a rule about {}", row.field)))?,
                patterns: row.patterns,
                team: row.team_id.into(),
            },
        })
    })
    .collect()
}

/// Whose owner is worked out.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Scope<'a> {
    All,
    Source(SourceId),
    /// Only these groups. Nobody else can have changed.
    Groups(&'a [Uuid]),
}

impl<'a> Scope<'a> {
    const fn parts(self) -> (Option<Uuid>, Option<&'a [Uuid]>) {
        match self {
            Scope::All => (None, None),
            Scope::Source(source) => (Some(source.0), None),
            Scope::Groups(groups) => (None, Some(groups)),
        }
    }
}

async fn subjects(db: &mut PgConnection, scope: Scope<'_>) -> Result<Vec<SubjectRow>> {
    let (source, groups) = scope.parts();
    let rows = sqlx::query!(
        r#"SELECT a.id AS "id!", a.name AS "name!", a.type AS "type_id!", a.raw_type AS "raw_type!", a.namespace AS "namespace?",
                  a.labels AS "labels!", s.name AS "source!", a.source_team_id AS "source_team_id?", a.team_id AS "team_id?",
                  a.team_reason AS "team_reason?", a.team_rule_id AS "team_rule_id?", m.team_id AS "manual?",
                  a.first_seen_at AS "first_seen_at!",
                  CASE WHEN a.missing_since IS NOT NULL THEN 0 ELSE greatest(1, (
                      SELECT count(*) FROM assets c WHERE c.parent_id = a.id AND c.missing_since IS NULL
                  )) END AS "assets!"
           FROM assets a
           JOIN sources s ON s.id = a.source_id
           LEFT JOIN manual_owners m ON m.asset_id = a.id
           WHERE a.parent_id IS NULL AND ($1::uuid IS NULL OR a.source_id = $1)
             AND ($2::uuid[] IS NULL OR a.id = ANY($2))"#,
        source,
        groups
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| SubjectRow {
            id: row.id.into(),
            subject: Subject {
                name: row.name,
                type_id: row.type_id,
                raw_type: row.raw_type,
                source: row.source,
                namespace: row.namespace,
                labels: serde_json::from_value(row.labels).unwrap_or_default(),
                assets: row.assets.unsigned_abs(),
            },
            manual: row.manual.map(Into::into),
            source: row.source_team_id.map(Into::into),
            team: row.team_id.map(Into::into),
            reason: row.team_reason,
            rule: row.team_rule_id.map(Into::into),
            first_seen_at: row.first_seen_at,
        })
        .collect())
}

/// Works out who owns some groups, or all of them. This is the only place that writes `team_id`.
pub(crate) async fn work_out(
    tx: &mut PgConnection,
    scope: Scope<'_>,
    is_news: bool,
    now: OffsetDateTime,
) -> Result<()> {
    let (source, groups) = scope.parts();
    let rules: Vec<Rule> = rules(tx).await?.into_iter().map(|row| row.rule).collect();
    let mut changed = Vec::new();
    for row in subjects(tx, scope).await? {
        let decision = owners::decide(&row.subject, row.manual, row.source, &rules);
        let team = decision.map(|decision| decision.team);
        let (reason, rule) = match decision.map(|decision| decision.reason) {
            None => (None, None),
            Some(Reason::Manual) => (Some("manual"), None),
            Some(Reason::Source) => (Some("source"), None),
            Some(Reason::Rule(rule)) => (Some("rule"), Some(rule)),
        };
        if (team, reason, rule) != (row.team, row.reason.as_deref(), row.rule) {
            // That an asset is new is news by itself. Its first owner is not worth a second line.
            let news = is_news && row.team != team && row.first_seen_at != now;
            changed.push((row.id, row.team, team, reason, rule, news));
        }
    }
    for part in changed.chunks(BATCH) {
        let ids: Vec<_> = part.iter().map(|(id, ..)| id.0).collect();
        let teams: Vec<_> = part.iter().map(|(_, _, team, ..)| team.map(|team| team.0)).collect();
        let reasons: Vec<_> = part.iter().map(|(_, _, _, reason, ..)| reason.map(str::to_owned)).collect();
        let rules: Vec<_> = part.iter().map(|(.., rule, _)| rule.map(|rule| rule.0)).collect();
        sqlx::query!(
            "UPDATE assets a SET team_id = u.team_id, team_reason = u.reason, team_rule_id = u.rule_id
             FROM UNNEST($1::uuid[], $2::uuid[], $3::text[], $4::uuid[]) AS u(id, team_id, reason, rule_id)
             WHERE a.id = u.id",
            &ids,
            &teams as &[Option<Uuid>],
            &reasons as &[Option<String>],
            &rules as &[Option<Uuid>]
        )
        .execute(&mut *tx)
        .await?;
    }
    // Members have no owner of their own.
    sqlx::query!(
        "UPDATE assets m SET team_id = g.team_id, team_reason = CASE WHEN g.team_id IS NULL THEN NULL ELSE 'parent' END,
                             team_rule_id = NULL
         FROM assets g
         WHERE m.parent_id = g.id AND ($1::uuid IS NULL OR m.source_id = $1) AND ($2::uuid[] IS NULL OR g.id = ANY($2))
           AND (m.team_id IS DISTINCT FROM g.team_id OR m.team_reason IS DISTINCT FROM CASE WHEN g.team_id IS NULL THEN NULL ELSE 'parent' END)",
        source,
        groups
    )
    .execute(&mut *tx)
    .await?;
    if is_news {
        let names: HashMap<TeamId, String> = sqlx::query!("SELECT id, name FROM teams")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|row| (row.id.into(), row.name))
            .collect();
        let name = |team: Option<TeamId>| team.and_then(|team| names.get(&team));
        let moved: Vec<_> = changed.iter().filter(|(.., news)| *news).collect();
        for part in moved.chunks(BATCH) {
            let ids: Vec<_> = part.iter().map(|(id, ..)| id.0).collect();
            let details: Vec<Value> = part
                .iter()
                .map(|(_, before, after, ..)| json!({ "from": name(*before), "to": name(*after) }))
                .collect();
            sqlx::query!(
                "INSERT INTO changes (at, kind, asset_id, details)
                 SELECT $1, 'owner_changed', u.asset_id, u.details FROM UNNEST($2::uuid[], $3::jsonb[]) AS u(asset_id, details)",
                now,
                &ids,
                &details
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(())
}

impl Store {
    pub async fn teams(&self) -> Result<Vec<TeamRow>> {
        Ok(sqlx::query!("SELECT id, name, channel, link, city_slot FROM teams ORDER BY lower(name) LIMIT 5000")
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|row| TeamRow {
                id: row.id.into(),
                name: row.name,
                channel: row.channel,
                link: row.link,
                city_slot: row.city_slot,
            })
            .collect())
    }

    pub async fn create_team(&self, name: &str, reach: Reach<'_>, actor: Actor, now: OffsetDateTime) -> Result<TeamId> {
        let mut tx = self.begin().await?;
        let id = add_team(&mut tx, name, reach, actor, now).await?;
        raise_version(&mut tx).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn change_team(
        &self,
        id: TeamId,
        name: &str,
        reach: Reach<'_>,
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut tx = self.begin().await?;
        let before = sqlx::query!("SELECT name, channel, link FROM teams WHERE id = $1 FOR UPDATE", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        sqlx::query!(
            "UPDATE teams SET name = $2, channel = $3, link = $4 WHERE id = $1",
            id.0,
            name,
            reach.channel,
            reach.link
        )
        .execute(&mut *tx)
        .await?;
        let before = json!({ "name": before.name, "channel": before.channel, "link": before.link });
        let after = json!({ "name": name, "channel": reach.channel, "link": reach.link });
        audit(&mut tx, actor, "team_changed", &id.to_string(), Some(before), Some(after), now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// Its rules and manual owners go with it, so what it owned is worked out again.
    pub async fn delete_team(&self, id: TeamId, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let before = sqlx::query!("DELETE FROM teams WHERE id = $1 RETURNING name, channel", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        let before = json!({ "name": before.name, "channel": before.channel });
        audit(&mut tx, actor, "team_deleted", &id.to_string(), Some(before), None, now).await?;
        work_out(&mut tx, Scope::All, false, now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    pub async fn rules(&self) -> Result<Vec<RuleRow>> {
        rules(&mut *self.pool.acquire().await?).await
    }

    /// Every group with what decides its owner, to try rules without saving them.
    pub async fn subjects(&self) -> Result<Vec<SubjectRow>> {
        subjects(&mut *self.pool.acquire().await?, Scope::All).await
    }

    /// Replaces the whole list of rules, in this order. Teams in `new_teams` are created first, and a rule
    /// points to one of them with its name in lower case.
    pub async fn save_rules(
        &self,
        new_teams: &[String],
        rules_for: impl FnOnce(&HashMap<String, TeamId>) -> Result<Vec<NewRule>> + Send,
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut tx = self.begin().await?;
        // Two people saving at once would otherwise mix their lists.
        sqlx::query!("LOCK TABLE team_rules IN SHARE ROW EXCLUSIVE MODE").execute(&mut *tx).await?;
        for name in new_teams {
            let exists = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM teams WHERE lower(name) = lower($1)) AS "exists!""#,
                name
            )
            .fetch_one(&mut *tx)
            .await?;
            if !exists {
                add_team(&mut tx, name, Reach::default(), actor, now).await?;
            }
        }
        let teams = sqlx::query!(r#"SELECT id, lower(name) AS "name!" FROM teams"#)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|row| (row.name, row.id.into()))
            .collect();
        let new = rules_for(&teams)?;
        let as_new = |row: RuleRow| NewRule {
            id: Some(row.rule.id),
            enabled: row.rule.enabled,
            field: row.rule.field,
            patterns: row.rule.patterns,
            team: row.rule.team,
        };
        let before: Vec<NewRule> = rules(&mut tx).await?.into_iter().map(as_new).collect();
        let keep: Vec<_> = new.iter().filter_map(|rule| rule.id).map(|id| id.0).collect();
        sqlx::query!("DELETE FROM team_rules WHERE NOT id = ANY($1)", &keep).execute(&mut *tx).await?;
        for (rule, position) in new.iter().zip(1_i32..) {
            match rule.id {
                Some(id) => {
                    let done = sqlx::query!(
                        "UPDATE team_rules SET position = $2, enabled = $3, field = $4, label_key = $5, patterns = $6, team_id = $7
                         WHERE id = $1",
                        id.0,
                        position,
                        rule.enabled,
                        rule.field.id(),
                        label_key(&rule.field),
                        &rule.patterns,
                        rule.team.0
                    )
                    .execute(&mut *tx)
                    .await?;
                    if done.rows_affected() == 0 {
                        return Err(StoreError::NotFound);
                    }
                }
                None => {
                    sqlx::query!(
                        "INSERT INTO team_rules (position, enabled, field, label_key, patterns, team_id) VALUES ($1, $2, $3, $4, $5, $6)",
                        position,
                        rule.enabled,
                        rule.field.id(),
                        label_key(&rule.field),
                        &rule.patterns,
                        rule.team.0
                    )
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        let (before, after): (Vec<Value>, Vec<Value>) =
            (before.iter().map(rule_json).collect(), new.iter().map(rule_json).collect());
        if before != after {
            audit(&mut tx, actor, "rules_changed", "rules", Some(json!(before)), Some(json!(after)), now).await?;
        }
        work_out(&mut tx, Scope::All, false, now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// Saves what a person decided. All of it, or nothing. Says who owns each of these assets now.
    pub async fn assign(
        &self,
        assignments: &[Assignment],
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<Vec<(AssetId, Option<TeamId>)>> {
        let mut tx = self.begin().await?;
        let mut before: BTreeMap<AssetId, (String, Option<String>)> = BTreeMap::new();
        for assignment in assignments {
            // Members get their team from their group, so only a group can be given one.
            let row = sqlx::query!(
                r#"SELECT a.name AS "name!", t.name AS "team?" FROM assets a LEFT JOIN teams t ON t.id = a.team_id
                   WHERE a.id = $1 AND a.parent_id IS NULL"#,
                assignment.asset.0
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
            before.insert(assignment.asset, (row.name, row.team));
            match assignment.team {
                Some(team) => {
                    sqlx::query!(
                        "INSERT INTO manual_owners (asset_id, team_id, set_by, set_at) VALUES ($1, $2, $3, $4)
                         ON CONFLICT (asset_id) DO UPDATE SET team_id = EXCLUDED.team_id, set_by = EXCLUDED.set_by, set_at = EXCLUDED.set_at",
                        assignment.asset.0,
                        team.0,
                        actor.0.map(|user| user.0),
                        now
                    )
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query!("DELETE FROM manual_owners WHERE asset_id = $1", assignment.asset.0)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        let ids: Vec<Uuid> = before.keys().map(|asset| asset.0).collect();
        work_out(&mut tx, Scope::Groups(&ids), true, now).await?;
        let mut owners = Vec::with_capacity(ids.len());
        for (asset, (name, team)) in before {
            let row = sqlx::query!(
                r#"SELECT t.id AS "id?", t.name AS "name?" FROM assets a LEFT JOIN teams t ON t.id = a.team_id WHERE a.id = $1"#,
                asset.0
            )
            .fetch_one(&mut *tx)
            .await?;
            owners.push((asset, row.id.map(Into::into)));
            let before = json!({ "asset": name, "team": team });
            let after = json!({ "asset": name, "team": row.name });
            audit(&mut tx, actor, "owner_changed", &asset.to_string(), Some(before), Some(after), now).await?;
        }
        raise_version(&mut tx).await?;
        tx.commit().await?;
        Ok(owners)
    }
}

async fn add_team(
    tx: &mut PgConnection,
    name: &str,
    reach: Reach<'_>,
    actor: Actor,
    now: OffsetDateTime,
) -> Result<TeamId> {
    // One at a time, so that two new teams never want the same place in the city.
    sqlx::query!("LOCK TABLE teams IN SHARE ROW EXCLUSIVE MODE").execute(&mut *tx).await?;
    let taken = sqlx::query_scalar!(r#"SELECT city_slot AS "slot!" FROM teams WHERE city_slot IS NOT NULL"#)
        .fetch_all(&mut *tx)
        .await?;
    let slot = city::free_slot(taken.into_iter().filter_map(|slot| slot.try_into().ok()));
    let id = sqlx::query_scalar!(
        "INSERT INTO teams (name, channel, link, city_slot, created_at) VALUES ($1, $2, $3, $4, $5) RETURNING id",
        name,
        reach.channel,
        reach.link,
        i32::try_from(slot).ok(),
        now
    )
    .fetch_one(&mut *tx)
    .await?;
    let after = json!({ "name": name, "channel": reach.channel, "link": reach.link });
    audit(tx, actor, "team_created", &id.to_string(), None, Some(after), now).await?;
    Ok(id.into())
}
