//! Programs that may ask what is affected, and nothing else.

use petak_core::ids::BotId;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use crate::{Actor, Result, Store, StoreError, audit};

/// Nobody needs to know more exactly when a bot last asked, and a busy one must not write all the time.
const STAMP: Duration = Duration::minutes(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotRow {
    pub id: BotId,
    pub name: String,
    /// Who added it. `None` when that person was removed.
    pub by: Option<String>,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
}

impl Store {
    pub async fn bots(&self) -> Result<Vec<BotRow>> {
        Ok(sqlx::query_as!(
            BotRow,
            r#"SELECT b.id AS "id: uuid::Uuid", b.name, u.display_name AS "by?", b.created_at, b.last_used_at
               FROM bots b LEFT JOIN users u ON u.id = b.created_by ORDER BY lower(b.name) LIMIT 500"#
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn create_bot(&self, name: &str, token_hash: &str, actor: Actor, now: OffsetDateTime) -> Result<BotId> {
        let mut tx = self.begin().await?;
        let id = sqlx::query_scalar!(
            "INSERT INTO bots (name, token_hash, created_by, created_at) VALUES ($1, $2, $3, $4) RETURNING id",
            name,
            token_hash,
            actor.0.map(|user| user.0),
            now
        )
        .fetch_one(&mut *tx)
        .await?;
        audit(&mut tx, actor, "bot_created", &id.to_string(), None, Some(json!({ "name": name })), now).await?;
        tx.commit().await?;
        Ok(id.into())
    }

    /// Its token stops working at once.
    pub async fn remove_bot(&self, id: BotId, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let name = sqlx::query_scalar!("DELETE FROM bots WHERE id = $1 RETURNING name", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        audit(&mut tx, actor, "bot_removed", &id.to_string(), Some(json!({ "name": name })), None, now).await?;
        Ok(tx.commit().await?)
    }

    /// Whether this is the token of a bot, and notes that it was used.
    pub async fn is_bot(&self, token_hash: &str, now: OffsetDateTime) -> Result<bool> {
        let row = sqlx::query!("SELECT id, last_used_at FROM bots WHERE token_hash = $1", token_hash)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else { return Ok(false) };
        if row.last_used_at.is_none_or(|last| now - last > STAMP) {
            sqlx::query!("UPDATE bots SET last_used_at = $2 WHERE id = $1", row.id, now).execute(&self.pool).await?;
        }
        Ok(true)
    }
}
