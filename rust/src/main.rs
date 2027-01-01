//! Listenarr in Rust. It opens the files of the C# version and works with the same library.

mod abook;
mod auth;
mod blocklist;
mod browse;
mod clients;
mod config;
mod dates;
mod db;
mod discord;
mod disk;
mod edit;
mod error;
mod files;
mod folders;
mod forms;
mod history;
mod http;
mod icons;
mod images;
mod indexers;
mod json;
mod library;
mod live;
mod mappings;
mod matching;
mod memory;
mod naming;
mod notify;
mod pages;
mod paths;
mod profiles;
mod prowlarr;
mod quality;
mod routes;
mod search;
mod secrets;
mod settings;
mod system;
#[cfg(test)]
mod tests;
mod text;

use std::{net::SocketAddr, sync::Arc, time::Instant};

use anyhow::Context;
use tracing_subscriber::EnvFilter;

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
    news: tokio::sync::broadcast::Sender<()>,
}

impl App {
    pub fn new(config: Config, db: sqlx::SqlitePool, look: bool) -> Self {
        Self {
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
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("LISTENARR_LOG").unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let options = config::Options::from_args(std::env::args().skip(1))?;
    let config = Config::load(&options)?;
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
