//! The database of the C# version.

use std::{path::Path, time::Duration};

use anyhow::Context;
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteRow},
};

/// The newest change to the layout of the database that this version knows.
const NEWEST_MIGRATION: &str = include_str!("newest_migration.txt");

pub async fn open(path: &Path) -> anyhow::Result<SqlitePool> {
    // Never created here: an empty database would look like a library that is gone.
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10))
        .row_buffer_size(500)
        .pragma("cache_size", "-4000");
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .idle_timeout(Duration::from_secs(60))
        .connect_with(options)
        .await
        .with_context(|| format!("Could not open the database {}", path.display()))?;
    let newest: Option<String> =
        sqlx::query_scalar("SELECT max(MigrationId) FROM __EFMigrationsHistory")
            .fetch_one(&pool)
            .await
            .context("This is not a Listenarr database")?;
    match newest.as_deref() {
        Some(id) if id < NEWEST_MIGRATION.trim() => {
            anyhow::bail!(
                "The database is from an older Listenarr. Start the current version once, then try again."
            )
        }
        Some(id) if id > NEWEST_MIGRATION.trim() => {
            tracing::warn!(
                "The database is from a newer Listenarr ({id}), so something may be missing here"
            );
        }
        _ => {}
    }
    Ok(pool)
}

/// Reads a column by name. The names are checked by the tests, which read every query there is.
pub fn get<'r, T>(row: &'r SqliteRow, column: &str) -> T
where
    T: sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite>,
{
    row.try_get_unchecked(column)
        .unwrap_or_else(|error| panic!("column {column}: {error}"))
}

/// Lists are kept as JSON. Old rows can hold a single bare word, or something broken.
pub fn list(text: Option<String>) -> Option<Vec<String>> {
    let text = text?;
    let trimmed = text.trim();
    Some(match serde_json::from_str(trimmed) {
        Ok(serde_json::Value::Array(items)) => items
            .into_iter()
            .map(|item| match item {
                serde_json::Value::String(item) => item,
                other => other.to_string(),
            })
            .collect(),
        Ok(serde_json::Value::String(item)) => vec![item],
        Ok(item @ (serde_json::Value::Number(_) | serde_json::Value::Bool(_))) => {
            vec![item.to_string()]
        }
        _ => vec![],
    })
}
