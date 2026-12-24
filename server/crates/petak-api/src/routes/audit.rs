//! The history of what people did.

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
};
use petak_store::AuditRow;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};

use crate::{app::App, auth::Admin, dto::page_size, error::Answer};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AuditQuery {
    pub cursor: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditItem {
    pub id: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// `None` for the command line, for a failed sign-in, and for someone who was removed.
    pub who: Option<String>,
    /// Such as `owner_changed`.
    pub action: String,
    /// What happened, in plain words.
    pub text: String,
    #[schema(value_type = Option<Object>)]
    pub before: Option<Value>,
    #[schema(value_type = Option<Object>)]
    pub after: Option<Value>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuditList {
    /// Newest first.
    pub items: Vec<AuditItem>,
    pub next: Option<String>,
    pub total: u64,
}

fn words(row: &AuditRow) -> String {
    let read = |value: &Option<Value>, key: &str| {
        value.as_ref().and_then(|value| value.get(key)).and_then(Value::as_str).map(str::to_owned)
    };
    let before = |key: &str| read(&row.before, key).unwrap_or_else(|| "nothing".to_owned());
    let after = |key: &str| read(&row.after, key).unwrap_or_else(|| "nothing".to_owned());
    match row.action.as_str() {
        "signed_in" => format!("{} signed in", row.target),
        "signed_out" => format!("{} signed out", row.target),
        "sign_in_failed" => format!("Signing in as {} failed", row.target),
        "password_refused" => format!("Gave a wrong password for {}", row.target),
        "password_changed" => "Changed a password".to_owned(),
        "user_created" => format!("Added {} as {}", after("email"), after("role")),
        "user_changed" => {
            let disabled = |value: &Option<Value>| {
                value.as_ref().and_then(|value| value.get("disabled")).and_then(Value::as_bool).unwrap_or_default()
            };
            match (disabled(&row.before), disabled(&row.after)) {
                (false, true) => format!("Disabled {}", after("name")),
                (true, false) => format!("Enabled {} again", after("name")),
                (true, true) | (false, false) => format!("Changed {}, now {}", after("name"), after("role")),
            }
        }
        "team_created" => format!("Created the team {}", after("name")),
        "team_changed" => format!("Changed the team {}", after("name")),
        "team_deleted" => format!("Deleted the team {}", before("name")),
        "rules_changed" => "Changed the team rules".to_owned(),
        "owner_changed" => {
            let team = |value: &Option<Value>| read(value, "team").unwrap_or_else(|| "no owner".to_owned());
            format!("Changed the owner of {} from {} to {}", after("asset"), team(&row.before), team(&row.after))
        }
        "note_changed" => match after("text").as_str() {
            "nothing" if after("link") == "nothing" => format!("Removed the note about {}", after("asset")),
            _ => format!("Changed the note about {}", after("asset")),
        },
        "calls_known" => {
            let known = row.after.as_ref().and_then(|after| after.get("known")).and_then(Value::as_bool);
            let asset = after("asset");
            if known == Some(true) {
                format!("Said that petak knows everything {asset} calls")
            } else {
                format!("Took back that petak knows everything {asset} calls")
            }
        }
        "bot_created" => format!("Added the bot {}", after("name")),
        "bot_removed" => format!("Removed the bot {}", before("name")),
        "exported" => {
            let rows =
                row.after.as_ref().and_then(|after| after.get("rows")).and_then(Value::as_u64).unwrap_or_default();
            format!("Downloaded the list {} with {} rows", row.target, petak_core::text::thousands(rows))
        }
        "asset_removed" => format!("Removed {}, which was missing", before("asset")),
        "missing_removed" => {
            let groups =
                row.after.as_ref().and_then(|after| after.get("groups")).and_then(Value::as_u64).unwrap_or_default();
            format!("Removed {} that had been missing for more than 7 days", petak_core::text::count(groups, "group"))
        }
        "source_created" => format!("Added the source {}", after("name")),
        "source_renamed" => format!("Renamed the source {} to {}", before("name"), after("name")),
        "source_deleted" => format!("Deleted the source {}", before("name")),
        "source_token_replaced" => "Replaced the token of a source".to_owned(),
        "small_sync_accepted" => "Accepted a sync with far fewer assets".to_owned(),
        "connection_added" => format!("Added the connection from {} to {}", after("from"), after("to")),
        "connection_removed" => format!("Removed the connection from {} to {}", before("from"), before("to")),
        "flow_created" => format!("Created the flow {}", after("name")),
        "flow_changed" => format!("Changed the flow {}", after("name")),
        "flow_deleted" => format!("Deleted the flow {}", before("name")),
        other => other.replace('_', " "),
    }
}

/// What people changed, newest first
#[utoipa::path(get, path = "/api/audit", tag = "People", params(AuditQuery), responses((status = 200, body = AuditList)))]
pub async fn list(
    _: Admin,
    State(app): State<App>,
    query: Result<Query<AuditQuery>, QueryRejection>,
) -> Answer<AuditList> {
    let Query(query) = query?;
    let limit = page_size(query.limit);
    let (mut rows, total) = app.store().audit_log(query.cursor, limit as i64 + 1).await?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok(Json(AuditList {
        next: rows.last().filter(|_| more).map(|row| row.id.to_string()),
        total: total.unsigned_abs(),
        items: rows
            .into_iter()
            .map(|row| AuditItem {
                id: row.id,
                at: row.at,
                text: words(&row),
                who: row.who,
                action: row.action,
                before: row.before,
                after: row.after,
            })
            .collect(),
    }))
}
