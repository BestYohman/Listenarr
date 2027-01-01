//! Where the folders of a download client are on this computer.

use std::path::{Path, PathBuf};

use axum::{
    Json,
    extract::{Path as Address, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqlitePool, sqlite::SqliteRow};

use crate::{
    Shared, dates,
    db::get,
    error::{Error, Result},
    json::date,
    paths,
};

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mapping {
    pub id: i64,
    pub download_client_id: String,
    pub name: Option<String>,
    pub remote_path: String,
    pub local_path: String,
    pub created_at: String,
    pub updated_at: String,
}

/// The client can run on another system, so its paths may have the other kind of slash.
fn clean_remote(path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let (path, slash) = if path.starts_with("\\\\") {
        (path.replace('/', "\\"), '\\')
    } else {
        (path.replace('\\', "/"), '/')
    };
    if path.ends_with(slash) {
        path
    } else {
        format!("{path}{slash}")
    }
}

impl Mapping {
    fn read(row: &SqliteRow) -> Self {
        Self {
            id: get(row, "Id"),
            download_client_id: get(row, "DownloadClientId"),
            name: get(row, "Name"),
            remote_path: get(row, "RemotePath"),
            local_path: get(row, "LocalPath"),
            created_at: date(get(row, "CreatedAt")),
            updated_at: date(get(row, "UpdatedAt")),
        }
    }

    fn check(&mut self) -> Result<()> {
        if self.download_client_id.trim().is_empty() {
            return Err(Error::bad("Choose which download client this is for."));
        }
        self.remote_path = clean_remote(&self.remote_path);
        if self.remote_path.is_empty() {
            return Err(Error::bad("Say how the download client calls the folder."));
        }
        let local = paths::typed_folder(&self.local_path).map_err(Error::bad)?;
        self.local_path = format!("{}{}", local.display(), std::path::MAIN_SEPARATOR);
        Ok(())
    }

    /// The path on this computer, when it is in the folder of this mapping.
    fn translate(&self, remote: &str) -> Option<PathBuf> {
        let wanted = clean_remote(remote);
        let folder = clean_remote(&self.remote_path);
        let is_windows = folder.starts_with("\\\\") || folder.get(1..2) == Some(":");
        let start = wanted.get(..folder.len())?;
        let is_in = if is_windows {
            start.to_lowercase() == folder.to_lowercase()
        } else {
            start == folder
        };
        is_in.then(|| {
            wanted[folder.len()..]
                .split(['/', '\\'])
                .filter(|part| !part.is_empty() && *part != "..")
                .fold(PathBuf::from(&self.local_path), |path, part| {
                    path.join(part)
                })
        })
    }

    pub async fn save(mut self, db: &SqlitePool) -> Result<i64> {
        self.check()?;
        let now = dates::now();
        if self.id == 0 {
            return Ok(sqlx::query(
                "INSERT INTO RemotePathMappings (DownloadClientId, Name, RemotePath, LocalPath, CreatedAt, UpdatedAt)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&self.download_client_id)
            .bind(&self.name)
            .bind(&self.remote_path)
            .bind(&self.local_path)
            .bind(&now)
            .bind(&now)
            .execute(db)
            .await?
            .last_insert_rowid());
        }
        let changed = sqlx::query(
            "UPDATE RemotePathMappings SET DownloadClientId = ?, Name = ?, RemotePath = ?, LocalPath = ?, UpdatedAt = ?
             WHERE Id = ?",
        )
        .bind(&self.download_client_id)
        .bind(&self.name)
        .bind(&self.remote_path)
        .bind(&self.local_path)
        .bind(&now)
        .bind(self.id)
        .execute(db)
        .await?;
        if changed.rows_affected() == 0 {
            Err(Error::not_found("Remote path mapping not found"))
        } else {
            Ok(self.id)
        }
    }
}

pub async fn all(db: &SqlitePool) -> Result<Vec<Mapping>> {
    let rows =
        sqlx::query("SELECT * FROM RemotePathMappings ORDER BY DownloadClientId, RemotePath")
            .fetch_all(db)
            .await?;
    Ok(rows.iter().map(Mapping::read).collect())
}

/// A path that a client gave, as this computer knows it. The longest mapping wins.
pub async fn here(db: &SqlitePool, client: &str, remote: &str) -> Result<PathBuf> {
    let mut own: Vec<Mapping> = all(db)
        .await?
        .into_iter()
        .filter(|mapping| mapping.download_client_id == client)
        .collect();
    own.sort_by_key(|mapping| std::cmp::Reverse(mapping.remote_path.len()));
    Ok(own
        .iter()
        .find_map(|mapping| mapping.translate(remote))
        .unwrap_or_else(|| Path::new(remote.trim()).to_path_buf()))
}

pub async fn remove(db: &SqlitePool, id: i64) -> Result<()> {
    let removed = sqlx::query("DELETE FROM RemotePathMappings WHERE Id = ?")
        .bind(id)
        .execute(db)
        .await?;
    if removed.rows_affected() == 0 {
        Err(Error::not_found("Remote path mapping not found"))
    } else {
        Ok(())
    }
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Mapping>>> {
    Ok(Json(all(&app.db).await?))
}

pub async fn of_client(
    State(app): State<Shared>,
    Address(client): Address<String>,
) -> Result<Json<Vec<Mapping>>> {
    Ok(Json(
        all(&app.db)
            .await?
            .into_iter()
            .filter(|mapping| mapping.download_client_id == client)
            .collect(),
    ))
}

async fn one(db: &SqlitePool, id: i64) -> Result<Mapping> {
    all(db)
        .await?
        .into_iter()
        .find(|mapping| mapping.id == id)
        .ok_or_else(|| Error::not_found("Remote path mapping not found"))
}

pub async fn show(State(app): State<Shared>, Address(id): Address<i64>) -> Result<Json<Mapping>> {
    Ok(Json(one(&app.db, id).await?))
}

pub async fn create(
    State(app): State<Shared>,
    Json(mapping): Json<Mapping>,
) -> Result<(StatusCode, Json<Mapping>)> {
    let id = Mapping { id: 0, ..mapping }.save(&app.db).await?;
    Ok((StatusCode::CREATED, Json(one(&app.db, id).await?)))
}

pub async fn update(
    State(app): State<Shared>,
    Address(id): Address<i64>,
    Json(mapping): Json<Mapping>,
) -> Result<Json<Mapping>> {
    Mapping { id, ..mapping }.save(&app.db).await?;
    Ok(Json(one(&app.db, id).await?))
}

pub async fn delete(State(app): State<Shared>, Address(id): Address<i64>) -> Result<StatusCode> {
    remove(&app.db, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Translate {
    download_client_id: String,
    remote_path: String,
}

pub async fn translate(
    State(app): State<Shared>,
    Json(ask): Json<Translate>,
) -> Result<Json<Value>> {
    let local = here(&app.db, &ask.download_client_id, &ask.remote_path).await?;
    Ok(Json(json!({
        "downloadClientId": ask.download_client_id,
        "remotePath": ask.remote_path,
        "localPath": local,
        "translated": local != Path::new(ask.remote_path.trim()),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_paths() {
        let mapping = |remote: &str| Mapping {
            remote_path: clean_remote(remote),
            local_path: "/mnt/x/".into(),
            ..Mapping::default()
        };
        assert_eq!(
            mapping("/downloads").translate("/downloads/a/b"),
            Some("/mnt/x/a/b".into())
        );
        assert_eq!(mapping("/downloads").translate("/downloads 2/a"), None);
        assert_eq!(
            mapping("/downloads").translate("/downloads"),
            Some("/mnt/x/".into())
        );
        assert_eq!(
            mapping("D:\\Down").translate("d:\\down\\é\\b"),
            Some("/mnt/x/é/b".into())
        );
        assert_eq!(
            mapping("/downloads").translate("/downloads/../etc"),
            Some("/mnt/x/etc".into())
        );
    }
}
