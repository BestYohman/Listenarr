//! A new library, for who had no Listenarr before. Its database has the form of the C# version.

use anyhow::{Context, bail};
use serde_json::json;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions, sqlite::SqliteJournalMode};

use crate::{
    config::{Options, write_whole},
    profiles::Draft,
};

/// Only when it was asked for. An empty library in the wrong folder would look like a lost one.
pub async fn start(options: &Options) -> anyhow::Result<()> {
    let config = options.root.join("config");
    let database = config.join("database").join("listenarr.db");
    if config.join("config.json").exists() || database.exists() {
        bail!(
            "There is a library at {} already. Start it without --new.",
            config.display()
        );
    }
    std::fs::create_dir_all(config.join("database"))
        .with_context(|| format!("{} could not be made", config.display()))?;
    // Under another name until it is complete.
    let unfinished = config.join("database").join("new.db");
    let _ = std::fs::remove_file(&unfinished);
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&unfinished)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Delete),
    )
    .await?;
    sqlx::raw_sql(include_str!("schema.sql"))
        .execute(&mut db)
        .await?;
    db.close().await?;
    std::fs::rename(&unfinished, &database)?;
    let settings = json!({
        "ApiKey": crate::config::new_key(),
        // Only this computer can open it until there is a name and a password.
        "AuthenticationRequired": "false",
        "AllowNetworkAccessWithoutLogin": false,
        "InstanceName": "Listenarr",
    });
    write_whole(
        &config.join("config.json"),
        &serde_json::to_string_pretty(&settings)?,
    )
}

/// The library as it was before this version did anything with it, made once.
pub async fn keep_copy(app: &crate::App) -> anyhow::Result<()> {
    let copy = app
        .config
        .database()
        .with_file_name("listenarr.before-rust.db");
    if copy.exists() {
        return Ok(());
    }
    // Under another name until it is complete.
    let unfinished = copy.with_extension("part");
    let _ = std::fs::remove_file(&unfinished);
    sqlx::query("VACUUM INTO ?")
        .bind(unfinished.to_string_lossy())
        .execute(&app.db)
        .await
        .context("No copy of the database could be made, so nothing was started")?;
    std::fs::rename(&unfinished, &copy)?;
    tracing::info!("The library as it was is kept in {}", copy.display());
    Ok(())
}

/// What a library cannot be without.
pub async fn fill(db: &sqlx::SqlitePool) -> crate::error::Result<()> {
    let any = Draft {
        name: "Any".to_owned(),
        is_default: true,
        ..Draft::default()
    };
    any.save(db).await?;
    Ok(())
}
