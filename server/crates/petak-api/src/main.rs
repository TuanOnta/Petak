//! The `petak` command.

use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use petak_api::{
    app::{App, Settings, now},
    ask::{self, ImpactArgs},
    auth::{self, Role},
    collect::{self, CollectArgs},
    import::{self, ImportArgs},
    routes::checked_email,
    seed, server, shop,
};
use petak_store::{Actor, Store, StoreError};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "petak", version, about = "See what you run, who owns it, and what is affected when it fails.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the API and the web app
    Serve(ServeArgs),
    /// Read a Kubernetes cluster and send what it looks like to `petak serve`
    Collect(CollectArgs),
    /// Load a CSV file
    Import {
        #[command(flatten)]
        database: Database,
        #[command(flatten)]
        args: ImportArgs,
    },
    /// Say who is affected when something fails, whom to call, and what changed before that
    Impact {
        #[command(flatten)]
        database: Database,
        #[command(flatten)]
        args: ImpactArgs,
    },
    /// Load demo or generated data into an empty database
    Seed {
        #[command(flatten)]
        database: Database,
        what: Seed,
        /// How many assets to generate. Only for `big`
        #[arg(long, default_value_t = 200_000)]
        assets: u32,
    },
    /// Manage admin accounts from the command line
    Admin {
        #[command(flatten)]
        database: Database,
        #[command(subcommand)]
        command: AdminCommand,
    },
    /// Ask a running server whether it is well. For the health check of a container
    #[command(hide = true)]
    Health {
        #[arg(long, env = "PETAK_LISTEN", default_value = "127.0.0.1:8080")]
        listen: SocketAddr,
    },
    /// Print the description of the API
    #[command(hide = true)]
    Openapi,
}

#[derive(Args)]
struct Database {
    /// The address of the PostgreSQL database
    #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
    database_url: String,
}

impl Database {
    /// Only to read. A question must not change the tables under a server that is running.
    async fn connect(&self) -> anyhow::Result<Store> {
        Store::connect(&self.database_url).await.context("cannot connect to the database")
    }

    async fn open(&self) -> anyhow::Result<Store> {
        let store = self.connect().await?;
        store.migrate().await.context("cannot bring the database up to date")?;
        Ok(store)
    }
}

#[derive(Args)]
struct ServeArgs {
    #[command(flatten)]
    database: Database,
    /// The address and port to listen on
    #[arg(long, env = "PETAK_LISTEN", default_value = "127.0.0.1:8080")]
    listen: SocketAddr,
    /// The folder with the web app
    #[arg(long, env = "PETAK_WEB_DIR")]
    web: Option<PathBuf>,
    /// How people and collectors reach this server, such as https://petak.example
    #[arg(long, env = "PETAK_PUBLIC_URL")]
    public_url: Option<String>,
    /// The container image that the collector file uses
    #[arg(long, env = "PETAK_COLLECTOR_IMAGE", default_value = concat!("petak:", env!("CARGO_PKG_VERSION")))]
    collector_image: String,
}

#[derive(Clone, Copy, ValueEnum)]
enum Seed {
    /// A small invented company
    Demo,
    /// A small invented cluster, as a collector sends it. Nobody has said yet what its applications call
    Shop,
    /// A very large invented company
    Big,
}

#[derive(Subcommand)]
enum AdminCommand {
    /// Create an admin. The password is asked for, or read from PETAK_ADMIN_PASSWORD
    Create {
        #[arg(long)]
        email: String,
        #[arg(long)]
        name: String,
    },
    /// Give an account a new password
    Password {
        #[arg(long)]
        email: String,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let level = EnvFilter::try_from_env("PETAK_LOG").unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    tracing_subscriber::fmt().with_env_filter(level).with_writer(std::io::stderr).init();
    match Cli::parse().command {
        Command::Serve(args) => serve(args).await,
        Command::Collect(args) => {
            start_encryption()?;
            collect::run(args).await
        }
        Command::Import { database, args } => import::run(&database.open().await?, args).await,
        Command::Impact { database, args } => {
            println!("{}", ask::impact(&database.connect().await?, &args).await?);
            Ok(())
        }
        Command::Seed { database, what, assets } => {
            let store = database.open().await?;
            match what {
                Seed::Demo => seed::demo(&store).await,
                Seed::Shop => shop::load(&store).await,
                Seed::Big => seed::big(&store, assets).await.map(|_| ()),
            }
        }
        Command::Admin { database, command } => admin(&database.open().await?, command).await,
        Command::Health { listen } => health(listen.port()).await,
        Command::Openapi => {
            print!("{}", server::openapi()?);
            Ok(())
        }
    }
}

#[expect(deprecated, reason = "ring builds everywhere without extra tools, and the cluster client uses it too")]
fn start_encryption() -> anyhow::Result<()> {
    rustls::crypto::ring::default_provider().install_default().map_err(|_| anyhow::anyhow!("cannot start encryption"))
}

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    let store = args.database.open().await?;
    store.close_interrupted_syncs(now()).await?;
    if !store.has_users().await? {
        tracing::warn!("nobody can sign in yet. Run `petak admin create` first");
    }
    if let Some(folder) = &args.web
        && !folder.join("index.html").is_file()
    {
        bail!("there is no web app in {}", folder.display());
    }
    let settings = Settings {
        public_url: args.public_url.map(|url| url.trim_end_matches('/').to_owned()),
        collector_image: args.collector_image,
    };
    let app = App::start(store, settings).await?;
    tokio::spawn(app.clone().keep_fresh());
    let listener = TcpListener::bind(args.listen).await.with_context(|| format!("cannot listen on {}", args.listen))?;
    tracing::info!("petak listens on http://{}", listener.local_addr()?);
    axum::serve(listener, server::router(app, args.web.as_deref())).with_graceful_shutdown(stopped()).await?;
    Ok(())
}

async fn health(port: u16) -> anyhow::Result<()> {
    start_encryption()?;
    let answer = reqwest::get(format!("http://127.0.0.1:{port}/api/health")).await?;
    if !answer.status().is_success() {
        bail!("the server answers {}", answer.status());
    }
    Ok(())
}

/// Waits until someone asks the server to stop.
async fn stopped() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}

fn password() -> anyhow::Result<String> {
    let password = match std::env::var("PETAK_ADMIN_PASSWORD") {
        Ok(password) => password,
        Err(_) => {
            let first = rpassword::prompt_password("Password: ")?;
            if rpassword::prompt_password("Again: ")? != first {
                bail!("the two passwords are not the same");
            }
            first
        }
    };
    match auth::password_problem(&password) {
        Some(problem) => bail!(problem),
        None => Ok(password),
    }
}

async fn admin(store: &Store, command: AdminCommand) -> anyhow::Result<()> {
    let hash =
        async |password| auth::hash_password(password).await.map_err(|_| anyhow::anyhow!("cannot hash the password"));
    match command {
        AdminCommand::Create { email, name } => {
            let email = checked_email(&email).context("this is not an email address")?;
            let name = petak_api::dto::cleaned(&name, 80).context("write a name of up to 80 characters")?;
            let hash = hash(password()?).await?;
            match store.create_user(&email, &name, Role::Admin.id(), &hash, Actor(None), now()).await {
                Err(StoreError::Taken) => bail!("{email} already has an account"),
                done => done?,
            };
            println!("{email} can sign in now");
        }
        AdminCommand::Password { email } => {
            let email = checked_email(&email).context("this is not an email address")?;
            let users = store.users().await?;
            let user =
                users.iter().find(|user| user.email.to_lowercase() == email).context("nobody uses this email")?;
            store.set_password(user.id, &hash(password()?).await?, Actor(None), now()).await?;
            println!("{email} has a new password");
        }
    }
    Ok(())
}
