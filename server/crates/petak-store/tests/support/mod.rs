//! A real PostgreSQL in a container. Tests of one program share it, and every test has its own database.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

use std::{
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};

use petak_core::snapshot::{End, Evidence, Snapshot, SnapshotAsset, SnapshotEdge};
use petak_core::types::EdgeKind;
use petak_store::Store;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use testcontainers::{Container, GenericImage, ImageExt, core::WaitFor, runners::SyncRunner};

struct Server {
    container: Option<Container<GenericImage>>,
    port: u16,
}

impl Server {
    fn start() -> Self {
        let container = GenericImage::new("postgres", "18")
            .with_wait_for(WaitFor::message_on_stderr("listening on IPv4 address \"0.0.0.0\", port 5432"))
            .with_env_var("POSTGRES_PASSWORD", "petak")
            // Nothing here has to survive, so it does not wait for the disk.
            .with_cmd(["postgres", "-c", "fsync=off", "-c", "max_connections=400"])
            .start()
            .expect("Docker must run for these tests");
        let port = container.get_host_port_ipv4(5432).expect("a port");
        Self { container: Some(container), port }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Removing a container blocks, which is not allowed on the thread of a test.
        if let Some(container) = self.container.take() {
            let _ = thread::spawn(move || drop(container)).join();
        }
    }
}

fn server() -> Arc<Server> {
    static SHARED: Mutex<Weak<Server>> = Mutex::new(Weak::new());
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(server) = shared.upgrade() {
        return server;
    }
    let server = Arc::new(thread::spawn(Server::start).join().expect("a database"));
    *shared = Arc::downgrade(&server);
    server
}

#[derive(Clone)]
pub struct Database {
    pub store: Store,
    pub url: String,
    _server: Arc<Server>,
}

impl Database {
    pub async fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let server = tokio::task::spawn_blocking(server).await.expect("a database");
        let base = format!("postgres://postgres:petak@127.0.0.1:{}", server.port);
        let name = format!("test_{}", NUMBER.fetch_add(1, Ordering::Relaxed));
        let mut admin = None;
        for _ in 0..50 {
            match PgConnection::connect(&format!("{base}/postgres")).await {
                Ok(connection) => {
                    admin = Some(connection);
                    break;
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
            }
        }
        let mut admin = admin.expect("PostgreSQL answers");
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await
            .expect("a new database");
        let url = format!("{base}/{name}");
        let store = Store::connect(&url).await.expect("a connection");
        store.migrate().await.expect("migrations");
        Self { store, url, _server: server }
    }

    /// For questions that the store has no function for.
    pub async fn pool(&self) -> PgPool {
        PgPool::connect(&self.url).await.expect("a connection")
    }

    pub async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(AssertSqlSafe(sql.to_owned())).fetch_one(&self.pool().await).await.expect("a number")
    }
}

pub fn group(id: &str, namespace: &str) -> SnapshotAsset {
    SnapshotAsset {
        external_id: id.to_owned(),
        asset_type: "service".to_owned(),
        name: id.to_owned(),
        namespace: Some(namespace.to_owned()),
        ..SnapshotAsset::default()
    }
}

pub fn member(id: &str, of: &str) -> SnapshotAsset {
    SnapshotAsset { parent: Some(of.to_owned()), asset_type: "pod".to_owned(), ..group(id, "apps") }
}

pub fn edge(from: &str, to: &str, kind: EdgeKind) -> SnapshotEdge {
    SnapshotEdge { from: End::Here(from.to_owned()), to: End::Here(to.to_owned()), kind, evidence: Evidence::default() }
}

pub fn snapshot(assets: Vec<SnapshotAsset>, edges: Vec<SnapshotEdge>) -> Snapshot {
    Snapshot { complete: true, assets, edges, ..Snapshot::default() }
}
