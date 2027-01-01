//! Listenarr in Rust. It opens the files of the C# version and works with the same library.

mod abook;
mod auth;
mod blocklist;
mod browse;
mod catalog;
mod clients;
mod config;
mod dates;
mod db;
mod discord;
mod downloads;
mod disk;
mod edit;
mod error;
mod files;
mod folders;
mod forms;
mod health;
mod history;
mod http;
mod icons;
mod images;
mod import;
mod indexers;
mod jobs;
mod json;
mod library;
mod live;
mod logs;
mod mappings;
mod matching;
mod memory;
mod naming;
mod notify;
mod organize;
mod pages;
mod paths;
mod profiles;
mod prowlarr;
mod quality;
mod routes;
mod scan;
mod search;
mod secrets;
mod settings;
mod system;
#[cfg(test)]
mod tests;
mod text;
mod watched;

use std::{net::SocketAddr, sync::Arc, time::Instant};

use anyhow::Context;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use crate::config::Config;

/// What every request can use.
pub struct App {
    pub config: Config,
    pub db: sqlx::SqlitePool,
    pub attempts: auth::Attempts,
    pub started: Instant,
    /// Show everything and change nothing.
    pub look: bool,
    /// Only one thing at a time changes the files of the library.
    pub files_turn: tokio::sync::Mutex<()>,
    pub discord: discord::Bot,
    pub abook: abook::Abook,
    pub catalog: catalog::Catalog,
    pub lists: catalog::booklist::Lists,
    pub rests: search::Rests,
    pub shown: search::Shown,
    pub monitor: downloads::monitor::Monitor,
    pub direct: downloads::direct::Running,
    /// Rings when a download has finished, so that the import does not wait for its turn.
    pub imports: tokio::sync::Notify,
    pub cleanups: tokio::sync::Notify,
    pub jobs: jobs::Jobs,
    pub watches: watched::Watches,
    pub scans: scan::Scans,
    news: tokio::sync::broadcast::Sender<()>,
}

impl App {
    pub fn new(config: Config, db: sqlx::SqlitePool, look: bool) -> Self {
        Self {
            abook: abook::Abook::new(&config),
            catalog: catalog::Catalog::default(),
            lists: catalog::booklist::Lists::default(),
            rests: search::Rests::default(),
            shown: search::Shown::default(),
            monitor: downloads::monitor::Monitor::default(),
            direct: downloads::direct::Running::default(),
            imports: tokio::sync::Notify::new(),
            cleanups: tokio::sync::Notify::new(),
            jobs: jobs::Jobs::default(),
            watches: watched::Watches::default(),
            scans: scan::Scans::default(),
            config,
            db,
            attempts: auth::Attempts::default(),
            started: Instant::now(),
            look,
            files_turn: tokio::sync::Mutex::default(),
            discord: discord::Bot::default(),
            news: tokio::sync::broadcast::channel(16).0,
        }
    }

    /// Tells the open pages that something is different now.
    pub fn changed(&self) {
        // Nobody listening is fine.
        let _ = self.news.send(());
    }

    pub fn listen(&self) -> tokio::sync::broadcast::Receiver<()> {
        self.news.subscribe()
    }
}

pub type Shared = Arc<App>;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let what = EnvFilter::try_from_env("LISTENARR_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::registry().with(what).with(tracing_subscriber::fmt::layer()).with(logs::Keeper).init();
    let options = config::Options::from_args(std::env::args().skip(1))?;
    let config = Config::load(&options)?;
    if !options.look {
        logs::keep_in(config.in_config("logs"));
    }
    let address = SocketAddr::new(config.listen_on(), options.port);
    let db = db::open(&config.database()).await?;
    let app = Arc::new(App::new(config, db, options.look));
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .with_context(|| format!("Could not open port {}", options.port))?;
    tracing::info!(
        "Listenarr (Rust) is ready on http://localhost:{}",
        options.port
    );
    if !options.look {
        // What was going on when it stopped the last time comes first.
        if let Err(error) = import::journal::recover(&app).await {
            tracing::error!("An interrupted import could not be finished: {}", error.message());
        }
        if let Err(error) = organize::recover(&app).await {
            tracing::error!("An interrupted move could not be finished: {}", error.message());
        }
        if let Err(error) = downloads::direct::go_on(&app).await {
            tracing::error!("Downloads could not go on: {}", error.message());
        }
        jobs::start(&app);
    }
    axum::serve(
        listener,
        routes::router(app).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}
