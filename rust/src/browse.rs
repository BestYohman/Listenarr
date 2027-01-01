//! Looking for a folder on this computer.

use std::path::{Path, PathBuf};

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Shared,
    error::{Error, Result},
    folders, paths, text,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Ask {
    path: String,
}

#[cfg(windows)]
fn tops() -> Vec<PathBuf> {
    (b'A'..=b'Z')
        .map(|letter| PathBuf::from(format!("{}:\\", char::from(letter))))
        .filter(|drive| drive.is_dir())
        .collect()
}

#[cfg(not(windows))]
fn tops() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

fn list(path: &Path) -> std::io::Result<Vec<Value>> {
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(path)?
        .flatten()
        .filter(|item| item.path().is_dir())
        .map(|item| (item.file_name().to_string_lossy().into_owned(), item.path()))
        .filter(|(name, _)| !name.starts_with(['.', '$']))
        .collect();
    found.sort_by_cached_key(|(name, _)| text::sort_key(name));
    Ok(found
        .into_iter()
        .map(|(name, path)| json!({ "name": name, "path": path, "isDirectory": true }))
        .collect())
}

pub async fn browse(Query(ask): Query<Ask>) -> Result<Json<Value>> {
    if ask.path.trim().is_empty() {
        let items: Vec<Value> = tops()
            .iter()
            .map(
                |path| json!({ "name": path.to_string_lossy(), "path": path, "isDirectory": true }),
            )
            .collect();
        return Ok(Json(
            json!({ "currentPath": "", "parentPath": null, "items": items }),
        ));
    }
    let path = paths::typed_folder(&ask.path).map_err(Error::bad)?;
    let folder = path.clone();
    let items = tokio::task::spawn_blocking(move || list(&folder))
        .await?
        .map_err(|_| Error::bad("This folder cannot be opened."))?;
    let parent = path
        .parent()
        .map_or_else(|| Value::from(""), |parent| json!(parent));
    Ok(Json(
        json!({ "currentPath": path, "parentPath": parent, "items": items }),
    ))
}

pub async fn validate(Query(ask): Query<Ask>) -> Json<Value> {
    Json(match paths::typed_folder(&ask.path) {
        Ok(path) if path.is_dir() => json!({ "isValid": true, "message": "Path is valid" }),
        Ok(_) => json!({ "isValid": false, "message": "The folder does not exist." }),
        Err(problem) => json!({ "isValid": false, "message": problem }),
    })
}

/// How much room there is, for each library folder.
pub async fn storage(State(app): State<Shared>) -> Result<Json<Value>> {
    let drives: Vec<Value> = folders::all(&app.db)
        .await?
        .iter()
        .filter_map(|root| {
            let (free, total) = crate::disk::room(root.folder())?;
            Some(json!({
                "name": root.name,
                "path": root.path,
                "freeBytes": free,
                "totalBytes": total,
                "freeFormatted": text::size(i64::try_from(free).unwrap_or(i64::MAX)),
                "totalFormatted": text::size(i64::try_from(total).unwrap_or(i64::MAX)),
            }))
        })
        .collect();
    Ok(Json(json!({ "drives": drives })))
}
