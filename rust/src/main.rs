//! Listenarr in Rust. It opens the files of the C# version and shows the same library.
//!
//! This stage only reads: the one thing it writes is who is signed in.

mod auth;
mod blocklist;
mod config;
mod db;
mod error;
mod history;
mod icons;
mod images;
mod json;
mod library;
mod memory;
mod pages;
mod profiles;
mod quality;
mod routes;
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
    let app = Arc::new(App {
        config,
        db,
        attempts: auth::Attempts::default(),
        started: Instant::now(),
    });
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
