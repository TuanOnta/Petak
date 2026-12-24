//! Connections that people add, and flows.

use petak_core::{
    ids::{AssetId, EdgeId, FlowId, UserId},
    snapshot::Evidence,
    sync::EdgeChange,
    types::EdgeKind,
};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;

use crate::{Actor, Result, Store, StoreError, audit, raise_version, sync::write_edge_changes};

#[derive(Clone, Debug)]
pub struct EdgeRow {
    pub id: EdgeId,
    pub from: AssetId,
    pub to: AssetId,
    pub kind: EdgeKind,
    pub evidence: Evidence,
    /// Added by a person, so a person can remove it.
    pub manual: bool,
    pub source_name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FlowRow {
    pub id: FlowId,
    pub name: String,
    pub color: i16,
    pub edges: Vec<EdgeId>,
}

#[derive(Clone, Debug)]
pub struct NewFlow {
    pub name: String,
    pub color: i16,
    pub edges: Vec<EdgeId>,
}

fn kind(text: &str) -> Result<EdgeKind> {
    EdgeKind::from_id(text).ok_or_else(|| StoreError::Unreadable(format!("a connection of the kind {text}")))
}

/// A connection that a person adds.
#[derive(Clone, Debug)]
pub struct NewEdge {
    pub from: AssetId,
    pub to: AssetId,
    pub kind: EdgeKind,
    pub evidence: Evidence,
}

impl Store {
    /// How we know about these edges.
    pub async fn edges(&self, ids: &[EdgeId]) -> Result<Vec<EdgeRow>> {
        let ids: Vec<_> = ids.iter().map(|id| id.0).collect();
        sqlx::query!(
            r#"SELECT e.id AS "id!", e.from_id AS "from_id!", e.to_id AS "to_id!", e.kind AS "kind!",
                      e.evidence AS "evidence!", e.source_id IS NULL AS "manual!", s.name AS "source_name?"
               FROM edges e LEFT JOIN sources s ON s.id = e.source_id
               WHERE e.id = ANY($1)"#,
            &ids
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| {
            Ok(EdgeRow {
                id: row.id.into(),
                from: row.from_id.into(),
                to: row.to_id.into(),
                kind: kind(&row.kind)?,
                evidence: serde_json::from_value(row.evidence).unwrap_or_default(),
                manual: row.manual,
                source_name: row.source_name,
            })
        })
        .collect()
    }

    /// Adds connections between groups. Either all of them are added, or none is. The same one twice is `Taken`.
    pub async fn add_edges(&self, edges: &[NewEdge], actor: Actor, now: OffsetDateTime) -> Result<Vec<EdgeId>> {
        let mut tx = self.begin().await?;
        let mut added = Vec::with_capacity(edges.len());
        for NewEdge { from, to, kind, evidence } in edges {
            let names = names(&mut tx, *from, *to).await?;
            let id = sqlx::query_scalar!(
                "INSERT INTO edges (from_id, to_id, kind, evidence, last_seen_at) VALUES ($1, $2, $3, $4, $5) RETURNING id",
                from.0,
                to.0,
                kind.id(),
                json!(evidence),
                now
            )
            .fetch_one(&mut *tx)
            .await?;
            let after = json!({ "from": names.0, "to": names.1, "kind": kind.id() });
            audit(&mut tx, actor, "connection_added", &id.to_string(), None, Some(after), now).await?;
            added.push(id.into());
        }
        let changes: Vec<EdgeChange> = edges
            .iter()
            .map(|edge| EdgeChange { from: edge.from, to: edge.to, kind: edge.kind, added: true })
            .collect();
        write_edge_changes(&mut tx, &changes, now).await?;
        raise_version(&mut tx).await?;
        tx.commit().await?;
        Ok(added)
    }

    /// Removes a connection that a person added. The others belong to their source.
    pub async fn remove_edge(&self, id: EdgeId, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let row =
            sqlx::query!("DELETE FROM edges WHERE id = $1 AND source_id IS NULL RETURNING from_id, to_id, kind", id.0)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(StoreError::NotFound)?;
        let (from, to, edge_kind) = (row.from_id.into(), row.to_id.into(), kind(&row.kind)?);
        let names = names(&mut tx, from, to).await?;
        write_edge_changes(&mut tx, &[EdgeChange { from, to, kind: edge_kind, added: false }], now).await?;
        let before = json!({ "from": names.0, "to": names.1, "kind": edge_kind.id() });
        audit(&mut tx, actor, "connection_removed", &id.to_string(), Some(before), None, now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    pub async fn flows(&self) -> Result<Vec<FlowRow>> {
        Ok(sqlx::query!(
            r#"SELECT f.id AS "id!", f.name AS "name!", f.color AS "color!",
                      array_remove(array_agg(e.edge_id ORDER BY e.edge_id), NULL) AS "edges!"
               FROM flows f LEFT JOIN flow_edges e ON e.flow_id = f.id
               GROUP BY f.id ORDER BY lower(f.name) LIMIT 1000"#
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| FlowRow {
            id: row.id.into(),
            name: row.name,
            color: row.color,
            edges: row.edges.into_iter().map(Into::into).collect(),
        })
        .collect())
    }

    pub async fn create_flow(&self, flow: &NewFlow, actor: Actor, now: OffsetDateTime) -> Result<FlowId> {
        let mut tx = self.begin().await?;
        let id =
            sqlx::query_scalar!("INSERT INTO flows (name, color) VALUES ($1, $2) RETURNING id", flow.name, flow.color)
                .fetch_one(&mut *tx)
                .await?
                .into();
        set_flow_edges(&mut tx, id, &flow.edges).await?;
        let after = json!({ "name": flow.name, "color": flow.color, "connections": flow.edges.len() });
        audit(&mut tx, actor, "flow_created", &id.to_string(), None, Some(after), now).await?;
        raise_version(&mut tx).await?;
        tx.commit().await?;
        Ok(id)
    }

    pub async fn change_flow(&self, id: FlowId, flow: &NewFlow, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let before = sqlx::query!(
            r#"SELECT name, color, (SELECT count(*) FROM flow_edges WHERE flow_id = $1) AS "edges!" FROM flows WHERE id = $1 FOR UPDATE"#,
            id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        sqlx::query!("UPDATE flows SET name = $2, color = $3 WHERE id = $1", id.0, flow.name, flow.color)
            .execute(&mut *tx)
            .await?;
        set_flow_edges(&mut tx, id, &flow.edges).await?;
        let before = json!({ "name": before.name, "color": before.color, "connections": before.edges });
        let after = json!({ "name": flow.name, "color": flow.color, "connections": flow.edges.len() });
        audit(&mut tx, actor, "flow_changed", &id.to_string(), Some(before), Some(after), now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    pub async fn delete_flow(&self, id: FlowId, actor: Actor, now: OffsetDateTime) -> Result<()> {
        let mut tx = self.begin().await?;
        let row = sqlx::query!("DELETE FROM flows WHERE id = $1 RETURNING name, color", id.0)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        let before = json!({ "name": row.name, "color": row.color });
        audit(&mut tx, actor, "flow_deleted", &id.to_string(), Some(before), None, now).await?;
        raise_version(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    pub async fn user_name(&self, id: UserId) -> Result<String> {
        sqlx::query_scalar!("SELECT display_name FROM users WHERE id = $1", id.0)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(StoreError::NotFound)
    }
}

async fn names(tx: &mut PgConnection, from: AssetId, to: AssetId) -> Result<(String, String)> {
    let row = sqlx::query!(
        r#"SELECT f.name AS "from_name!", t.name AS "to_name!" FROM assets f, assets t
           WHERE f.id = $1 AND t.id = $2 AND f.parent_id IS NULL AND t.parent_id IS NULL"#,
        from.0,
        to.0
    )
    .fetch_optional(tx)
    .await?
    .ok_or(StoreError::NotFound)?;
    Ok((row.from_name, row.to_name))
}

async fn set_flow_edges(tx: &mut PgConnection, id: FlowId, edges: &[EdgeId]) -> Result<()> {
    let edges: Vec<_> = edges.iter().map(|edge| edge.0).collect();
    sqlx::query!("DELETE FROM flow_edges WHERE flow_id = $1 AND NOT edge_id = ANY($2)", id.0, &edges)
        .execute(&mut *tx)
        .await?;
    sqlx::query!(
        "INSERT INTO flow_edges (flow_id, edge_id) SELECT $1, u.edge FROM UNNEST($2::uuid[]) AS u(edge) ON CONFLICT DO NOTHING",
        id.0,
        &edges
    )
    .execute(tx)
    .await?;
    Ok(())
}
