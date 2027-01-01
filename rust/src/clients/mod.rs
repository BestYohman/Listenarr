//! The programs that download: which ones there are, and how to reach them.

mod deluge;
mod nzbget;
mod qbittorrent;
mod sabnzbd;
mod transmission;
pub mod work;

pub use sabnzbd::is_named_after;

use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{SqlitePool, sqlite::SqliteRow};

use crate::{
    Shared,
    config::HIDDEN,
    dates,
    db::get,
    error::{Error, Result},
    indexers::is_secret,
    json::date,
    settings::new_id,
};

/// The name in the database, the one for people, and the port it usually has.
pub const KINDS: [(&str, &str, i64); 5] = [
    ("sabnzbd", "SABnzbd", 8080),
    ("nzbget", "NZBGet", 6789),
    ("qbittorrent", "qBittorrent", 8080),
    ("transmission", "Transmission", 9091),
    ("deluge", "Deluge", 8112),
];

/// What happens with a download in the client once its book is in the library.
pub const AFTERWARDS: [(&str, &str); 3] = [
    ("none", "Leave it there"),
    ("remove", "Remove it"),
    ("remove_and_delete", "Remove it and its files"),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Client {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    #[serde(skip_serializing)]
    pub password: String,
    #[serde(skip_serializing)]
    pub download_path: String,
    #[serde(rename = "useSSL")]
    pub use_ssl: bool,
    pub is_enabled: bool,
    pub remove_completed_downloads: String,
    pub settings: Map<String, Value>,
    pub created_at: String,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: String::new(),
            host: "localhost".to_owned(),
            port: 0,
            username: String::new(),
            password: String::new(),
            download_path: String::new(),
            use_ssl: false,
            is_enabled: true,
            remove_completed_downloads: "none".to_owned(),
            settings: Map::new(),
            created_at: String::new(),
        }
    }
}

impl Client {
    fn read(row: &SqliteRow) -> Self {
        Self {
            id: get(row, "Id"),
            name: get(row, "Name"),
            kind: get(row, "Type"),
            host: get(row, "Host"),
            port: get(row, "Port"),
            username: get(row, "Username"),
            password: get(row, "Password"),
            download_path: get(row, "DownloadPath"),
            use_ssl: get(row, "UseSSL"),
            is_enabled: get(row, "IsEnabled"),
            remove_completed_downloads: get(row, "RemoveCompletedDownloads"),
            settings: serde_json::from_str(get(row, "SettingsJson")).unwrap_or_default(),
            created_at: date(get(row, "CreatedAt")),
        }
    }

    pub fn is(&self, kind: &str) -> bool {
        self.kind.eq_ignore_ascii_case(kind)
    }

    pub fn is_torrent(&self) -> bool {
        self.is("qbittorrent") || self.is("transmission") || self.is("deluge")
    }

    pub fn setting(&self, name: &str) -> Option<String> {
        let value = self
            .settings
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))?
            .1;
        let text = match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Null => return None,
            other => other.to_string(),
        };
        (!text.is_empty()).then_some(text)
    }

    /// Where books are sorted in the client, so that only those are looked at.
    pub fn category(&self) -> Option<String> {
        self.setting("category")
    }

    /// Where the client answers, such as `http://localhost:8080/sabnzbd`.
    pub fn address(&self) -> String {
        let host = self.host.trim().trim_end_matches('/');
        let (scheme, host) = match host.split_once("://") {
            Some((scheme, host)) => (scheme, host),
            None => (if self.use_ssl { "https" } else { "http" }, host),
        };
        let (host, path) = host
            .split_once('/')
            .map_or((host, String::new()), |(host, path)| {
                (host, format!("/{path}"))
            });
        let base = self
            .setting("urlBase")
            .map(|base| format!("/{}", base.trim_matches('/')))
            .unwrap_or_default();
        let port = if self.port > 0 && !host.contains(':') {
            format!(":{}", self.port)
        } else {
            String::new()
        };
        format!(
            "{scheme}://{host}{port}{path}{}",
            if base == "/" { "" } else { &base }
        )
    }

    pub fn answer(&self) -> Value {
        let mut shown = self.clone();
        if !shown.username.trim().is_empty() {
            HIDDEN.clone_into(&mut shown.username);
        }
        for (name, value) in &mut shown.settings {
            if is_secret(name) {
                *value = HIDDEN.into();
            }
        }
        json!(shown)
    }

    /// Takes over what was left empty or came back hidden.
    fn restore(&mut self, saved: &Self) {
        for (new, saved) in [
            (&mut self.username, &saved.username),
            (&mut self.password, &saved.password),
            (&mut self.download_path, &saved.download_path),
        ] {
            if new.trim().is_empty() || new == HIDDEN {
                new.clone_from(saved);
            }
        }
        for (name, value) in &saved.settings {
            let new = self
                .settings
                .iter()
                .find(|(known, _)| known.eq_ignore_ascii_case(name));
            let is_missing = match new {
                None => is_secret(name),
                Some((_, new)) => {
                    new == HIDDEN
                        || is_secret(name) && new.as_str().is_some_and(|new| new.trim().is_empty())
                }
            };
            if is_missing {
                self.settings
                    .retain(|known, _| !known.eq_ignore_ascii_case(name));
                self.settings.insert(name.clone(), value.clone());
            }
        }
    }

    fn check(&mut self) -> Result<()> {
        self.kind = self.kind.trim().to_lowercase();
        let Some((_, name, port)) = KINDS.iter().find(|(kind, ..)| *kind == self.kind) else {
            return Err(Error::bad("Choose which program it is."));
        };
        if self.name.trim().is_empty() {
            (*name).clone_into(&mut self.name);
        }
        self.host = self.host.trim().to_owned();
        if self.host.is_empty() {
            return Err(Error::bad(
                "Say on which computer the program runs, such as localhost.",
            ));
        }
        if self.port == 0 {
            self.port = *port;
        }
        if !(1..=65_535).contains(&self.port) {
            return Err(Error::bad("A port is a number from 1 to 65535."));
        }
        if url::Url::parse(&self.address()).is_err() {
            return Err(Error::bad("The address of the program is not complete."));
        }
        if !AFTERWARDS
            .iter()
            .any(|(name, _)| *name == self.remove_completed_downloads)
        {
            self.remove_completed_downloads = "none".to_owned();
        }
        Ok(())
    }

    /// Filled up with what is saved, as it will be used.
    pub async fn complete(mut self, db: &SqlitePool) -> Result<Self> {
        if let Some(saved) = one(db, &self.id).await? {
            // Nobody gets to send a saved password to another computer.
            if !saved.host.eq_ignore_ascii_case(self.host.trim()) && self.password.trim().is_empty()
            {
                self.restore(&Self {
                    password: String::new(),
                    ..saved
                });
            } else {
                self.restore(&saved);
            }
        }
        self.check()?;
        Ok(self)
    }

    pub async fn save(self, db: &SqlitePool) -> Result<String> {
        let mut new = self;
        if let Some(saved) = one(db, &new.id).await? {
            new.restore(&saved);
        }
        new.check()?;
        if new.id.trim().is_empty() {
            new.id = new_id();
        }
        sqlx::query(
            "INSERT INTO DownloadClientConfigurations (Id, Name, Type, Host, Port, Username, Password, DownloadPath, UseSSL,
                IsEnabled, SettingsJson, CreatedAt, RemoveCompletedDownloads)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (Id) DO UPDATE SET Name = excluded.Name, Type = excluded.Type, Host = excluded.Host,
                Port = excluded.Port, Username = excluded.Username, Password = excluded.Password,
                DownloadPath = excluded.DownloadPath, UseSSL = excluded.UseSSL, IsEnabled = excluded.IsEnabled,
                SettingsJson = excluded.SettingsJson, RemoveCompletedDownloads = excluded.RemoveCompletedDownloads",
        )
        .bind(&new.id)
        .bind(&new.name)
        .bind(&new.kind)
        .bind(&new.host)
        .bind(new.port)
        .bind(&new.username)
        .bind(&new.password)
        .bind(&new.download_path)
        .bind(new.use_ssl)
        .bind(new.is_enabled)
        .bind(Value::Object(new.settings.clone()).to_string())
        .bind(dates::now())
        .bind(&new.remove_completed_downloads)
        .execute(db)
        .await?;
        Ok(new.id)
    }
}

pub async fn all(db: &SqlitePool) -> Result<Vec<Client>> {
    let rows = sqlx::query("SELECT * FROM DownloadClientConfigurations ORDER BY CreatedAt, Name")
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(Client::read).collect())
}

pub async fn one(db: &SqlitePool, id: &str) -> Result<Option<Client>> {
    let row = sqlx::query("SELECT * FROM DownloadClientConfigurations WHERE Id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row.as_ref().map(Client::read))
}

pub async fn remove(db: &SqlitePool, id: &str) -> Result<bool> {
    let removed = sqlx::query("DELETE FROM DownloadClientConfigurations WHERE Id = ?")
        .bind(id)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM RemotePathMappings WHERE DownloadClientId = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(removed.rows_affected() > 0)
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        all(&app.db).await?.iter().map(Client::answer).collect(),
    ))
}

pub async fn show(State(app): State<Shared>, Path(id): Path<String>) -> Result<Json<Value>> {
    one(&app.db, &id)
        .await?
        .map(|client| Json(client.answer()))
        .ok_or_else(|| Error::not_found("Download client not found"))
}

pub async fn save(State(app): State<Shared>, Json(client): Json<Client>) -> Result<Json<Value>> {
    Ok(Json(json!({ "id": client.save(&app.db).await? })))
}

pub async fn delete(State(app): State<Shared>, Path(id): Path<String>) -> Result<Json<bool>> {
    Ok(Json(remove(&app.db, &id).await?))
}

/// For a client that is not saved yet, or whose changes are not.
pub async fn test_typed(
    State(app): State<Shared>,
    Json(mut typed): Json<Client>,
) -> Result<Json<Value>> {
    if let Some(saved) = one(&app.db, &typed.id).await? {
        typed.restore(&saved);
    }
    let result = match typed.check() {
        Ok(()) => work::test(&typed).await,
        Err(error) => Err(error),
    };
    let message = result
        .as_ref()
        .map_or_else(|error| error.message().to_owned(), ToString::to_string);
    Ok(Json(
        json!({ "success": result.is_ok(), "message": message, "client": typed.answer() }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_addresses() {
        let client = |host: &str, port, ssl, base: Option<&str>| {
            let mut settings = Map::new();
            if let Some(base) = base {
                settings.insert("urlBase".into(), base.into());
            }
            Client {
                host: host.into(),
                port,
                use_ssl: ssl,
                settings,
                ..Client::default()
            }
            .address()
        };
        assert_eq!(
            client("localhost", 8080, false, None),
            "http://localhost:8080"
        );
        assert_eq!(
            client("nas", 8080, true, Some("/sabnzbd/")),
            "https://nas:8080/sabnzbd"
        );
        assert_eq!(
            client("https://nas/sab/", 443, false, None),
            "https://nas:443/sab"
        );
        assert_eq!(client("nas:99", 8080, false, Some("/")), "http://nas:99");
    }
}
