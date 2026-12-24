//! PostgreSQL: migrations and every SQL query.

mod assets;
mod bots;
mod calls;
mod edges;
mod graph;
mod home;
mod notes;
mod owners;
mod people;
mod sources;
mod sync;

use petak_core::ids::UserId;
use serde_json::Value;
use sqlx::{
    PgConnection, PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use time::OffsetDateTime;

pub use assets::{AssetRow, Found, MemberFilter, MemberPage, MemberRow};
pub use bots::BotRow;
pub use calls::ClueRow;
pub use edges::{EdgeRow, FlowRow, NewEdge, NewFlow};
pub use graph::{Loaded, Pulse};
pub use home::{ChangeFilter, ChangeRow};
pub use notes::NoteRow;
pub use owners::{Assignment, NewRule, Reach, RuleRow, SubjectRow, TeamRow};
pub use people::{AuditRow, Session, UserRow};
pub use sources::{SourceKind, SourceRow, SyncRunRow, SyncStatus};
pub use sync::Outcome;

/// Rows in one statement.
const BATCH: usize = 5_000;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database could not answer")]
    Database(#[source] sqlx::Error),
    #[error("the database could not be brought up to date")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("the database holds something this version cannot read: {0}")]
    Unreadable(String),
    #[error("not found")]
    NotFound,
    /// Someone else already uses this name or place.
    #[error("already taken")]
    Taken,
    /// Another sync of the same source is running.
    #[error("busy")]
    Busy,
}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        let kind =
            error.as_database_error().map(|error| (error.is_unique_violation(), error.is_foreign_key_violation()));
        match kind {
            Some((true, _)) => StoreError::Taken,
            // Something was removed between looking it up and pointing to it.
            Some((_, true)) => StoreError::NotFound,
            Some((false, false)) | None => StoreError::Database(error),
        }
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;
type Tx = Transaction<'static, Postgres>;

/// Who makes a change, for the audit log. `None` is the command line.
#[derive(Clone, Copy, Debug, Default)]
pub struct Actor(pub Option<UserId>);

#[derive(Clone, Debug)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    pub async fn connect(url: &str) -> Result<Self> {
        let options: PgConnectOptions = url.parse()?;
        let options = options.application_name("petak");
        Ok(Self { pool: PgPoolOptions::new().max_connections(16).connect_with(options).await? })
    }

    /// Brings the tables up to date. Safe to run from several servers at once.
    pub async fn migrate(&self) -> Result<()> {
        Ok(sqlx::migrate!().run(&self.pool).await?)
    }

    async fn begin(&self) -> Result<Tx> {
        Ok(self.pool.begin().await?)
    }
}

/// Every change that alters the graph calls this in its own transaction.
async fn raise_version(db: &mut PgConnection) -> Result<()> {
    sqlx::query!("UPDATE graph_version SET version = version + 1").execute(db).await?;
    Ok(())
}

/// Records what a person did, in the same transaction as the change.
async fn audit(
    db: &mut PgConnection,
    actor: Actor,
    action: &str,
    target: &str,
    before: Option<Value>,
    after: Option<Value>,
    now: OffsetDateTime,
) -> Result<()> {
    sqlx::query!(
        "INSERT INTO audit_log (at, user_id, action, target, before, after) VALUES ($1, $2, $3, $4, $5, $6)",
        now,
        actor.0.map(|user| user.0),
        action,
        target,
        before,
        after,
    )
    .execute(db)
    .await?;
    Ok(())
}
