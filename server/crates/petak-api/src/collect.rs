//! Sends what a cluster looks like to the petak server.

use std::{io::Write, path::PathBuf, time::Duration};

use anyhow::{Context, bail};
use clap::Args;
use flate2::{Compression, write::GzEncoder};
use petak_collector::watch::{self, Cluster};
use petak_core::snapshot::Snapshot;
use reqwest::{Client, StatusCode, header};
use tokio::time::{Instant, sleep, sleep_until, timeout_at};

/// Never more often than this, however much changes.
const OFTEN: Duration = Duration::from_secs(60);
/// Even when nothing changes.
const AT_LEAST: Duration = Duration::from_secs(600);
const FIRST_WAIT: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(300);

#[derive(Args, Debug)]
pub struct CollectArgs {
    /// Where petak runs, such as https://petak.example
    #[arg(long, env = "PETAK_SERVER")]
    server: String,
    /// A file that holds the token of the source. PETAK_TOKEN works too
    #[arg(long, env = "PETAK_TOKEN_FILE")]
    token_file: Option<PathBuf>,
    /// Outside a cluster: the kubeconfig file to use
    #[arg(long)]
    kubeconfig: Option<PathBuf>,
    /// Outside a cluster: the name of the context to read. petak never uses the selected one by itself
    #[arg(long)]
    context: Option<String>,
    /// Send one snapshot and stop
    #[arg(long)]
    once: bool,
}

/// Where the token of the source is.
enum Token {
    /// Read again for every snapshot. A new token arrives in the same file, and Kubernetes does not start the
    /// collector again for that.
    File(PathBuf),
    Text(String),
}

impl Token {
    fn of(args: &CollectArgs) -> anyhow::Result<Self> {
        let token = match &args.token_file {
            Some(file) => Token::File(file.clone()),
            None => Token::Text(
                std::env::var("PETAK_TOKEN").context("set PETAK_TOKEN or --token-file to the token of the source")?,
            ),
        };
        // A mistake shows up now, and not after the cluster was read.
        token.read()?;
        Ok(token)
    }

    fn read(&self) -> anyhow::Result<String> {
        let text = match self {
            Token::File(file) => {
                std::fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?
            }
            Token::Text(text) => text.clone(),
        };
        let text = text.trim().to_owned();
        if text.is_empty() {
            bail!("the token is empty");
        }
        Ok(text)
    }
}

struct Sender {
    client: Client,
    address: String,
    token: Token,
}

enum Sent {
    Yes,
    /// It may work later.
    No(String),
}

impl Sender {
    fn new(server: &str, token: Token) -> anyhow::Result<Self> {
        let server = server.trim_end_matches('/');
        if server.starts_with("http://") {
            tracing::warn!("the connection to petak is not encrypted, so others on the way can read the token");
        } else if !server.starts_with("https://") {
            bail!("write the server as an address, such as https://petak.example");
        }
        let client = Client::builder().timeout(Duration::from_secs(300)).build()?;
        Ok(Self { client, address: format!("{server}/api/ingest/snapshot"), token })
    }

    async fn send(&self, snapshot: &Snapshot) -> anyhow::Result<Sent> {
        let token = match self.token.read() {
            Ok(token) => token,
            Err(error) => return Ok(Sent::No(format!("{error:#}"))),
        };
        let mut packed = GzEncoder::new(Vec::new(), Compression::default());
        packed.write_all(&serde_json::to_vec(snapshot)?)?;
        let answer = self
            .client
            .post(&self.address)
            .bearer_auth(token)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CONTENT_ENCODING, "gzip")
            .body(packed.finish()?)
            .send()
            .await;
        Ok(match answer {
            Err(error) => Sent::No(format!("petak could not be reached: {error}")),
            Ok(answer) if answer.status() == StatusCode::OK => Sent::Yes,
            Ok(answer) => match answer.status() {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Sent::No("petak refused the token".to_owned()),
                status => Sent::No(format!("petak answered {status}")),
            },
        })
    }
}

/// Reads a cluster for as long as the program runs.
pub async fn run(args: CollectArgs) -> anyhow::Result<()> {
    let sender = Sender::new(&args.server, Token::of(&args)?)?;
    let client = match (&args.kubeconfig, &args.context) {
        (Some(file), Some(context)) => watch::outside(file, context).await?,
        (Some(_), None) | (None, Some(_)) => {
            bail!("name both --kubeconfig and --context, so that petak reads exactly the cluster you mean")
        }
        (None, None) => watch::inside()?,
    };
    let cluster = Cluster::follow(client).await?;
    tracing::info!("reading the cluster for the first time");
    cluster.listed().await;
    let mut changes = cluster.changes();
    loop {
        changes.mark_unchanged();
        let sent = deliver(&sender, &cluster, args.once).await?;
        if args.once {
            return Ok(());
        }
        sleep_until(sent + OFTEN).await;
        // Whatever changed in the meantime is sent now. Otherwise wait for the next change.
        let _ = timeout_at(sent + AT_LEAST, changes.changed()).await;
        if !cluster.is_running() {
            bail!("reading the cluster has stopped");
        }
    }
}

/// Tries until it works. Every try sends the newest snapshot, never an old one.
async fn deliver(sender: &Sender, cluster: &Cluster, once: bool) -> anyhow::Result<Instant> {
    let mut wait = FIRST_WAIT;
    loop {
        // What was read before the cluster went silent is old. Sending it would say that everything is still there.
        let sent = match cluster.answers().await {
            Err(error) => Sent::No(format!("the cluster does not answer: {:#}", anyhow::Error::from(error))),
            Ok(()) => {
                let snapshot = cluster.snapshot();
                let sent = sender.send(&snapshot).await?;
                if matches!(sent, Sent::Yes) {
                    tracing::info!(assets = snapshot.assets.len(), complete = snapshot.complete, "sent a snapshot");
                }
                sent
            }
        };
        match sent {
            Sent::Yes => return Ok(Instant::now()),
            Sent::No(reason) if once => bail!(reason),
            Sent::No(reason) => {
                tracing::warn!(reason, seconds = wait.as_secs(), "could not send, trying again");
                sleep(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{Router, extract::State, http::HeaderMap, routing::post};

    use super::*;

    type Seen = Arc<Mutex<Vec<String>>>;

    async fn listen(State(seen): State<Seen>, headers: HeaderMap) {
        let token = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()).unwrap_or_default();
        seen.lock().unwrap().push(token.to_owned());
    }

    #[tokio::test]
    async fn a_new_token_in_the_same_file_is_used_at_once() {
        // Another test may have been first.
        #[expect(deprecated, reason = "the same choice as in the program")]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let seen = Seen::default();
        let router = Router::new().route("/api/ingest/snapshot", post(listen)).with_state(Arc::clone(&seen));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await });

        let file = std::env::temp_dir().join(format!("petak-token-{}", std::process::id()));
        std::fs::write(&file, "one\n").unwrap();
        let sender = Sender::new(&address, Token::File(file.clone())).unwrap();
        assert!(matches!(sender.send(&Snapshot::default()).await.unwrap(), Sent::Yes));
        std::fs::write(&file, "two\n").unwrap();
        assert!(matches!(sender.send(&Snapshot::default()).await.unwrap(), Sent::Yes));
        // Kubernetes swaps the file, so it can be gone for a moment. That is no reason to stop.
        std::fs::remove_file(&file).unwrap();
        assert!(matches!(sender.send(&Snapshot::default()).await.unwrap(), Sent::No(_)));
        assert_eq!(*seen.lock().unwrap(), ["Bearer one", "Bearer two"]);
    }
}
