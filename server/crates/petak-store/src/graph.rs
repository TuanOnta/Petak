//! Loads everything the graph copy in memory needs.

use petak_core::{
    graph::{EdgeInput, FlowInput, GraphInput, GroupInput, HostingInput, SourceInput, TeamInput},
    snapshot::Wanted,
    types::{AssetType, EdgeKind, Technology},
};
use time::OffsetDateTime;

use crate::{Result, Store, StoreError};

/// Changes whenever the graph does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulse {
    pub version: i64,
    /// When the last sync of any source finished.
    pub synced_at: Option<OffsetDateTime>,
}

#[derive(Debug)]
pub struct Loaded {
    pub pulse: Pulse,
    pub input: GraphInput,
}

impl Store {
    pub async fn pulse(&self) -> Result<Pulse> {
        Ok(sqlx::query_as!(
            Pulse,
            r#"SELECT version, (SELECT max(finished_at) FROM sync_runs WHERE status IN ('complete', 'partial')) AS synced_at
               FROM graph_version"#
        )
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn load_graph(&self) -> Result<Loaded> {
        let mut tx = self.begin().await?;
        // Everything below sees the same moment.
        sqlx::query!("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY").execute(&mut *tx).await?;
        let pulse = sqlx::query_as!(
            Pulse,
            r#"SELECT version, (SELECT max(finished_at) FROM sync_runs WHERE status IN ('complete', 'partial')) AS synced_at
               FROM graph_version"#
        )
        .fetch_one(&mut *tx)
        .await?;

        let sources = sqlx::query!(r#"SELECT id, name, kind = 'kubernetes' AS "is_cluster!" FROM sources"#)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|row| SourceInput { id: row.id.into(), name: row.name, is_cluster: row.is_cluster })
            .collect();
        let teams = sqlx::query!("SELECT id, name, channel, link, city_slot FROM teams")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|row| TeamInput {
                id: row.id.into(),
                name: row.name,
                channel: row.channel,
                link: row.link,
                city_slot: row.city_slot.and_then(|slot| slot.try_into().ok()),
            })
            .collect();
        let flows = sqlx::query!("SELECT id, name, color FROM flows")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(|row| FlowInput { id: row.id.into(), name: row.name, color: row.color.try_into().unwrap_or_default() })
            .collect();

        let groups = sqlx::query!(
            r#"SELECT g.id AS "id!", g.source_id AS "source_id!", g.name AS "name!", g.type AS "type_id!", g.raw_type AS "raw_type!",
                      g.technology AS "technology?", g.namespace AS "namespace?", g.team_id AS "team_id?",
                      g.missing_since AS "missing_since?",
                      array_remove(ARRAY[g.labels->>'app', g.labels->>'app.kubernetes.io/name'], NULL) AS "apps!",
                      g.labels->>'app.kubernetes.io/part-of' AS part_of,
                      coalesce(m.live, 0) AS "members!", coalesce(m.gone, 0) AS "missing_members!",
                      k.asset_id IS NOT NULL AS "calls_known!", g.details->>'addresses' AS addresses,
                      g.details->>'wanted' AS wanted
               FROM assets g
               LEFT JOIN known_calls k ON k.asset_id = g.id
               LEFT JOIN (
                   SELECT parent_id,
                          count(*) FILTER (WHERE missing_since IS NULL) AS live,
                          count(*) FILTER (WHERE missing_since IS NOT NULL) AS gone
                   FROM assets WHERE parent_id IS NOT NULL GROUP BY parent_id
               ) m ON m.parent_id = g.id
               WHERE g.parent_id IS NULL"#
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| GroupInput {
            id: row.id.into(),
            source: row.source_id.into(),
            asset_type: AssetType::from_columns(&row.type_id, &row.raw_type),
            technology: row.technology.as_deref().and_then(Technology::from_id),
            name: row.name,
            namespace: row.namespace,
            team: row.team_id.map(Into::into),
            members: row.members.try_into().unwrap_or(u32::MAX),
            missing_members: row.missing_members.try_into().unwrap_or(u32::MAX),
            missing_since: row.missing_since,
            apps: row.apps,
            part_of: row.part_of,
            calls_known: row.calls_known,
            addresses: row.addresses.iter().flat_map(|all| all.split(", ")).map(str::to_owned).collect(),
            wanted: Wanted::read(row.wanted.as_deref()),
        })
        .collect();

        let edges = sqlx::query!(
            r#"SELECT e.id AS "id!", e.from_id AS "from_id!", e.to_id AS "to_id!", e.kind AS "kind!",
                      coalesce(f.flows, '{}') AS "flows!"
               FROM edges e
               JOIN assets a ON a.id = e.from_id AND a.parent_id IS NULL
               LEFT JOIN (SELECT edge_id, array_agg(flow_id) AS flows FROM flow_edges GROUP BY edge_id) f
                   ON f.edge_id = e.id
               WHERE e.missing_since IS NULL"#
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| {
            Ok(EdgeInput {
                id: row.id.into(),
                from: row.from_id.into(),
                to: row.to_id.into(),
                kind: EdgeKind::from_id(&row.kind)
                    .ok_or_else(|| StoreError::Unreadable(format!("a connection of the kind {}", row.kind)))?,
                flows: row.flows.into_iter().map(Into::into).collect(),
            })
        })
        .collect::<Result<_>>()?;

        let hostings = sqlx::query!(
            r#"SELECT parent_id AS "group_id!", hosts AS "hosts!", count(*) AS "members!"
               FROM (
                   SELECT a.parent_id, a.id, array_agg(DISTINCT e.to_id) AS hosts
                   FROM edges e
                   JOIN assets a ON a.id = e.from_id
                   WHERE e.kind = 'runs_on' AND e.missing_since IS NULL
                     AND a.parent_id IS NOT NULL AND a.missing_since IS NULL
                   GROUP BY a.parent_id, a.id
               ) placed
               GROUP BY parent_id, hosts"#
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| HostingInput {
            group: row.group_id.into(),
            hosts: row.hosts.into_iter().map(Into::into).collect(),
            members: row.members.try_into().unwrap_or(u32::MAX),
        })
        .collect();
        tx.commit().await?;
        Ok(Loaded { pulse, input: GraphInput { sources, teams, flows, groups, edges, hostings } })
    }
}
