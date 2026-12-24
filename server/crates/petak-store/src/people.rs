//! Accounts, sessions, and the audit log.

use petak_core::ids::UserId;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::{Actor, Result, Store, StoreError, audit};

#[derive(Clone, Debug)]
pub struct UserRow {
    pub id: UserId,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub disabled_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

/// The person behind a session cookie.
#[derive(Clone, Debug)]
pub struct Session {
    pub user: UserId,
    pub email: String,
    pub display_name: String,
    pub role: String,
}

#[derive(Clone, Debug)]
pub struct AuditRow {
    pub id: i64,
    pub at: OffsetDateTime,
    pub who: Option<String>,
    pub action: String,
    pub target: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

impl Store {
    pub async fn has_users(&self) -> Result<bool> {
        Ok(sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM users) AS "any!""#).fetch_one(&self.pool).await?)
    }

    pub async fn users(&self) -> Result<Vec<UserRow>> {
        Ok(sqlx::query_as!(
            UserRow,
            r#"SELECT id AS "id: uuid::Uuid", email, display_name, role, disabled_at, created_at
               FROM users ORDER BY lower(display_name), id LIMIT 5000"#
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn create_user(
        &self,
        email: &str,
        display_name: &str,
        role: &str,
        password_hash: &str,
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<UserId> {
        let mut tx = self.begin().await?;
        let id = sqlx::query_scalar!(
            "INSERT INTO users (email, display_name, role, password_hash, created_at) VALUES ($1, $2, $3, $4, $5) RETURNING id",
            email,
            display_name,
            role,
            password_hash,
            now
        )
        .fetch_one(&mut *tx)
        .await?;
        let after = json!({ "email": email, "name": display_name, "role": role });
        audit(&mut tx, actor, "user_created", &id.to_string(), None, Some(after), now).await?;
        tx.commit().await?;
        Ok(id.into())
    }

    /// Changes a person. `Taken` when this would leave no admin who can sign in.
    pub async fn change_user(
        &self,
        id: UserId,
        display_name: &str,
        role: &str,
        disabled: bool,
        actor: Actor,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut tx = self.begin().await?;
        // Two admins must not be able to remove each other at the same moment.
        sqlx::query!("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE").execute(&mut *tx).await?;
        let before = sqlx::query!("SELECT display_name, role, disabled_at FROM users WHERE id = $1", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        sqlx::query!(
            "UPDATE users SET display_name = $2, role = $3,
                              disabled_at = CASE WHEN $4 THEN coalesce(disabled_at, $5) END
             WHERE id = $1",
            id.0,
            display_name,
            role,
            disabled,
            now
        )
        .execute(&mut *tx)
        .await?;
        let admins = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM users WHERE role = 'admin' AND disabled_at IS NULL) AS "any!""#
        )
        .fetch_one(&mut *tx)
        .await?;
        if !admins {
            return Err(StoreError::Taken);
        }
        if disabled {
            sqlx::query!("DELETE FROM sessions WHERE user_id = $1", id.0).execute(&mut *tx).await?;
        }
        let before =
            json!({ "name": before.display_name, "role": before.role, "disabled": before.disabled_at.is_some() });
        let after = json!({ "name": display_name, "role": role, "disabled": disabled });
        audit(&mut tx, actor, "user_changed", &id.to_string(), Some(before), Some(after), now).await?;
        Ok(tx.commit().await?)
    }

    /// Ends every session of this person, so a stolen one stops working.
    pub async fn set_password(&self, id: UserId, password_hash: &str, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let done = sqlx::query!("UPDATE users SET password_hash = $2 WHERE id = $1", id.0, password_hash)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        sqlx::query!("DELETE FROM sessions WHERE user_id = $1", id.0).execute(&mut *tx).await?;
        audit(&mut tx, actor, "password_changed", &id.to_string(), None, None, now).await?;
        Ok(tx.commit().await?)
    }

    /// The account and its password hash, when the account can sign in.
    pub async fn account(&self, email: &str) -> Result<Option<(UserId, String)>> {
        let row = sqlx::query!(
            r#"SELECT id, password_hash AS "password_hash!" FROM users
               WHERE lower(email) = lower($1) AND disabled_at IS NULL AND password_hash IS NOT NULL"#,
            email
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| (row.id.into(), row.password_hash)))
    }

    /// How many wrong passwords there were since the last right one, and when the last one was.
    pub async fn wrong_passwords(&self, email: &str, since: OffsetDateTime) -> Result<(i64, Option<OffsetDateTime>)> {
        let row = sqlx::query!(
            r#"SELECT count(*) AS "failed!", max(at) AS last FROM audit_log
               WHERE target = $1 AND action IN ('sign_in_failed', 'password_refused') AND at > $2
                 AND at > coalesce((SELECT max(at) FROM audit_log WHERE target = $1 AND action = 'signed_in'), '-infinity')"#,
            email,
            since
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((row.failed, row.last))
    }

    /// `actor` is the person who is signed in and gave it. Nobody is known when it was given to sign in.
    pub async fn record_wrong_password(&self, email: &str, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let action = if actor.0.is_some() { "password_refused" } else { "sign_in_failed" };
        let mut db = self.pool.acquire().await?;
        audit(&mut db, actor, action, email, None, None, now).await
    }

    /// Someone took a list out of petak.
    pub async fn record_export(&self, list: &str, rows: usize, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut db = self.pool.acquire().await?;
        audit(&mut db, actor, "exported", list, None, Some(json!({ "rows": rows })), now).await
    }

    pub async fn start_session(
        &self,
        user: UserId,
        email: &str,
        token_hash: &str,
        now: OffsetDateTime,
        ends: OffsetDateTime,
    ) -> Result<()> {
        let mut tx = self.begin().await?;
        sqlx::query!(
            "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES ($1, $2, $3, $4)",
            token_hash,
            user.0,
            now,
            ends
        )
        .execute(&mut *tx)
        .await?;
        audit(&mut tx, Actor(Some(user)), "signed_in", email, None, None, now).await?;
        Ok(tx.commit().await?)
    }

    pub async fn session(&self, token_hash: &str, now: OffsetDateTime) -> Result<Option<Session>> {
        Ok(sqlx::query!(
            "SELECT u.id, u.email, u.display_name, u.role FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > $2 AND u.disabled_at IS NULL",
            token_hash,
            now
        )
        .fetch_optional(&self.pool)
        .await?
        .map(|row| Session {
            user: row.id.into(),
            email: row.email,
            display_name: row.display_name,
            role: row.role,
        }))
    }

    pub async fn end_session(&self, token_hash: &str, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let row = sqlx::query!(
            "DELETE FROM sessions s USING users u WHERE s.token_hash = $1 AND u.id = s.user_id RETURNING u.id, lower(u.email) AS \"email!\"",
            token_hash
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = row {
            audit(&mut tx, Actor(Some(row.id.into())), "signed_out", &row.email, None, None, now).await?;
        }
        Ok(tx.commit().await?)
    }

    /// The history of what people did, newest first, before the given entry.
    pub async fn audit_log(&self, before: Option<i64>, limit: i64) -> Result<(Vec<AuditRow>, i64)> {
        let rows = sqlx::query_as!(
            AuditRow,
            r#"SELECT l.id AS "id!", l.at AS "at!", u.display_name AS "who?", l.action AS "action!", l.target AS "target!",
                      l.before AS "before?", l.after AS "after?"
               FROM audit_log l LEFT JOIN users u ON u.id = l.user_id
               WHERE $1::bigint IS NULL OR l.id < $1
               ORDER BY l.id DESC LIMIT $2"#,
            before,
            limit
        )
        .fetch_all(&self.pool)
        .await?;
        let total = sqlx::query_scalar!(r#"SELECT count(*) AS "total!" FROM audit_log"#).fetch_one(&self.pool).await?;
        Ok((rows, total))
    }
}
