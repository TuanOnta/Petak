//! What people write down about an asset.

use petak_core::ids::AssetId;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::{Actor, Result, Store, StoreError, audit};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRow {
    pub text: String,
    pub link: Option<String>,
    /// Who wrote it. `None` when that person was removed.
    pub by: Option<String>,
    pub at: OffsetDateTime,
}

impl Store {
    pub async fn note(&self, asset: AssetId) -> Result<Option<NoteRow>> {
        Ok(sqlx::query_as!(
            NoteRow,
            r#"SELECT n.text, n.link, u.display_name AS "by?", n.set_at AS at
               FROM notes n LEFT JOIN users u ON u.id = n.set_by WHERE n.asset_id = $1"#,
            asset.0
        )
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Writes a note about a group. An empty one takes it away.
    pub async fn set_note(
        &self,
        asset: AssetId,
        text: &str,
        link: Option<&str>,
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut tx = self.begin().await?;
        let before = sqlx::query!(
            r#"SELECT a.name AS "name!", n.text AS "text?", n.link AS "link?"
               FROM assets a LEFT JOIN notes n ON n.asset_id = a.id WHERE a.id = $1 AND a.parent_id IS NULL FOR UPDATE OF a"#,
            asset.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let is_empty = text.is_empty() && link.is_none();
        if is_empty {
            sqlx::query!("DELETE FROM notes WHERE asset_id = $1", asset.0).execute(&mut *tx).await?;
        } else {
            sqlx::query!(
                "INSERT INTO notes (asset_id, text, link, set_by, set_at) VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (asset_id) DO UPDATE SET text = EXCLUDED.text, link = EXCLUDED.link,
                     set_by = EXCLUDED.set_by, set_at = EXCLUDED.set_at",
                asset.0,
                text,
                link,
                actor.0.map(|user| user.0),
                now
            )
            .execute(&mut *tx)
            .await?;
        }
        let shown = |text: Option<&str>, link: Option<&str>| -> Value {
            json!({ "asset": before.name, "text": text, "link": link })
        };
        let after = if is_empty { shown(None, None) } else { shown(Some(text), link) };
        let old = shown(before.text.as_deref(), before.link.as_deref());
        if old != after {
            audit(&mut tx, actor, "note_changed", &asset.to_string(), Some(old), Some(after), now).await?;
        }
        Ok(tx.commit().await?)
    }
}
