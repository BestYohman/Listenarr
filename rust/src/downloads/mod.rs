//! Downloads: how one starts, and what is known about it.

pub mod cleanup;
pub mod direct;
pub mod monitor;
pub mod queue;
pub mod torrent;

use serde_json::{Map, Value, json};
use sqlx::{SqliteConnection, SqlitePool, sqlite::SqliteRow};

pub use crate::search::wanted::status;
use crate::{
    Shared,
    abook::{self, Errand, nzb::Nzb},
    blocklist, clients,
    clients::work::{self, Parcel},
    dates,
    db::{get, list},
    error::{Error, Result},
    history::{self, Event},
    http,
    notify::{self, News},
    search::{
        Who, choose,
        release::{Kind, Release},
    },
};

/// The client of the files that Listenarr downloads itself. The C# version has the same name for it.
pub const DIRECT: &str = "DDL";

/// Why a download did not start.
#[derive(Clone, Debug)]
pub struct Refused {
    pub text: String,
    /// It will never work, so this release is not tried again for the book.
    pub is_gone: bool,
}

impl Refused {
    pub fn later(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_gone: false,
        }
    }

    pub fn gone(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_gone: true,
        }
    }
}

impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        Self::later(error.message())
    }
}

impl From<Refused> for Error {
    fn from(refused: Refused) -> Self {
        Self::bad(refused.text)
    }
}

pub struct Order {
    pub release: Release,
    pub book: i64,
    pub points: i64,
    pub who: Who,
    pub errand: Errand,
}

#[derive(Clone, Debug, Default)]
pub struct Download {
    pub id: String,
    pub book: Option<i64>,
    pub title: String,
    pub author: String,
    pub url: String,
    pub status: i64,
    pub progress: f64,
    pub size: i64,
    pub done: i64,
    pub path: String,
    pub started: String,
    pub completed: Option<String>,
    pub problem: Option<String>,
    pub client: String,
    pub facts: Map<String, Value>,
    pub expected_size: Option<i64>,
    pub language: Option<String>,
    pub attempts: i64,
    pub block_reason: Option<String>,
    pub block_messages: Vec<String>,
}

impl Download {
    pub fn read(row: &SqliteRow) -> Self {
        // Progress is text, as C# keeps exact numbers that way.
        let progress: Option<String> = get(row, "Progress");
        Self {
            id: get(row, "Id"),
            book: get(row, "AudiobookId"),
            title: get(row, "Title"),
            author: get(row, "Artist"),
            url: get(row, "OriginalUrl"),
            status: get(row, "Status"),
            progress: progress.and_then(|text| text.parse().ok()).unwrap_or(0.0),
            size: get(row, "TotalSize"),
            done: get(row, "DownloadedSize"),
            path: get(row, "DownloadPath"),
            started: get(row, "StartedAt"),
            completed: get(row, "CompletedAt"),
            problem: get(row, "ErrorMessage"),
            client: get(row, "DownloadClientId"),
            facts: serde_json::from_str(get(row, "Metadata")).unwrap_or_default(),
            expected_size: get(row, "ExpectedFileSize"),
            language: get(row, "Language"),
            attempts: get(row, "ImportAttempts"),
            block_reason: get(row, "ImportBlockReason"),
            block_messages: list(get(row, "ImportBlockMessages")).unwrap_or_default(),
        }
    }

    pub fn fact(&self, name: &str) -> Option<String> {
        match self.facts.get(name)? {
            Value::String(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    pub fn set(&mut self, name: &str, value: impl Into<Value>) {
        self.facts.insert(name.to_owned(), value.into());
    }

    /// Its number in the client.
    pub fn in_client(&self) -> Option<String> {
        self.fact("ClientDownloadId")
            .or_else(|| self.fact("TorrentHash"))
    }

    pub fn is_direct(&self) -> bool {
        self.client.eq_ignore_ascii_case(DIRECT)
    }

    pub fn identity(&self) -> Option<String> {
        self.fact("ReleaseIdentity").or_else(|| {
            let size = self
                .expected_size
                .or(Some(self.size).filter(|size| *size > 0));
            crate::search::release::identity(
                self.fact("TorrentHash").as_deref(),
                Some(self.url.as_str()).filter(|url| !url.is_empty()),
                Some(&self.title),
                size,
            )
        })
    }

    pub fn status_name(&self) -> &'static str {
        usize::try_from(self.status)
            .ok()
            .and_then(|status| status::NAMES.get(status))
            .copied()
            .unwrap_or("Queued")
    }

    /// Only when nobody else changed how far it is meanwhile.
    pub async fn save(&self, db: &mut SqliteConnection, was: i64) -> Result<bool> {
        // One book never has two downloads at once. The database sees to that.
        let is_active = [0, 1, 2, 3, 5, 6, 9].contains(&self.status);
        let messages =
            (!self.block_messages.is_empty()).then(|| json!(self.block_messages).to_string());
        let changed = sqlx::query(
            "UPDATE Downloads SET Status = ?, Progress = ?, TotalSize = ?, DownloadedSize = ?, DownloadPath = ?, CompletedAt = ?,
                ErrorMessage = ?, Metadata = ?, ImportAttempts = ?, ImportBlockReason = ?, ImportBlockMessages = ?,
                ActiveAudiobookDeduplicationKey = ? WHERE Id = ? AND Status = ?",
        )
        .bind(self.status)
        .bind(format!("{:.4}", self.progress.clamp(0.0, 100.0)))
        .bind(self.size)
        .bind(self.done)
        .bind(&self.path)
        .bind(&self.completed)
        .bind(&self.problem)
        .bind(Value::Object(self.facts.clone()).to_string())
        .bind(self.attempts)
        .bind(&self.block_reason)
        .bind(messages)
        .bind(self.book.filter(|_| is_active))
        .bind(&self.id)
        .bind(was)
        .execute(db)
        .await?;
        Ok(changed.rows_affected() == 1)
    }

    pub fn answer(&self) -> Value {
        let utc = |text: &str| crate::json::utc_date(text);
        json!({
            "id": self.id,
            "audiobookId": self.book,
            "title": self.title,
            "artist": self.author,
            "status": self.status_name(),
            "progress": self.progress,
            "totalSize": self.size,
            "downloadedSize": self.done,
            "downloadPath": self.path,
            "startedAt": utc(&self.started),
            "completedAt": self.completed.as_deref().map(utc),
            "errorMessage": self.problem,
            "downloadClientId": self.client,
            "importBlockReason": self.block_reason,
            "importBlockMessages": self.block_messages,
        })
    }
}

pub async fn one(db: &SqlitePool, id: &str) -> Result<Download> {
    let row = sqlx::query("SELECT * FROM Downloads WHERE Id = ?")
        .bind(id.to_lowercase())
        .fetch_optional(db)
        .await?;
    row.as_ref()
        .map(Download::read)
        .ok_or_else(|| Error::not_found("Download not found"))
}

pub async fn with_status(db: &SqlitePool, statuses: &[i64]) -> Result<Vec<Download>> {
    let statuses = statuses
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let rows = sqlx::query(&format!(
        "SELECT * FROM Downloads WHERE Status IN ({statuses}) ORDER BY StartedAt"
    ))
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(Download::read).collect())
}

pub async fn forget(db: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM Downloads WHERE Id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

async fn book_title(db: &SqlitePool, book: Option<i64>) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar::<_, Option<String>>("SELECT Title FROM Audiobooks WHERE Id = ?")
            .bind(book)
            .fetch_optional(db)
            .await?
            .flatten(),
    )
}

/// Writes down what happened with a download.
pub async fn write(
    app: &Shared,
    download: &Download,
    event: &str,
    outcome: &str,
    message: Option<&str>,
    data: Option<Value>,
) -> Result<()> {
    let is_problem = outcome == "Failed";
    let event = Event {
        book: download.book,
        book_title: book_title(&app.db, download.book)
            .await?
            .or_else(|| Some(download.title.clone())),
        source_title: Some(download.title.clone()),
        event,
        message: message.map(str::to_owned),
        source: "Download",
        data,
        outcome,
        download: Some(download.id.clone()),
        client: Some(download.client.clone()),
        correlation: Some(download.id.to_uppercase()),
        error: message.filter(|_| is_problem).map(str::to_owned),
        ..Event::default()
    };
    history::add(&mut *app.db.acquire().await?, &event).await
}

pub async fn news(app: &Shared, book: Option<i64>, title: &str, more: String) -> Result<News> {
    let row = sqlx::query("SELECT * FROM Audiobooks WHERE Id = ?")
        .bind(book)
        .fetch_optional(&app.db)
        .await?;
    Ok(row.as_ref().map_or_else(
        || News {
            title: title.to_owned(),
            more: more.clone(),
            ..News::default()
        },
        |row| News {
            title: get::<Option<String>>(row, "Title").unwrap_or_else(|| title.to_owned()),
            author: list(get(row, "Authors")).unwrap_or_default().join(", "),
            narrator: list(get(row, "Narrators")).unwrap_or_default().join(", "),
            publisher: get::<Option<String>>(row, "Publisher").unwrap_or_default(),
            year: get::<Option<String>>(row, "PublishYear").unwrap_or_default(),
            image: get(row, "ImageUrl"),
            more: more.clone(),
        },
    ))
}

async fn nzb(app: &Shared, order: &Order) -> std::result::Result<String, Refused> {
    let release = &order.release;
    if release.implementation == "AbookLink" {
        return abook::fetch(app, order.errand, release).await;
    }
    let url = release
        .url
        .as_deref()
        .ok_or_else(|| Refused::gone("This release has no NZB file."))?;
    let response = http::CLIENT
        .get(url)
        .send()
        .await
        .map_err(|error| Refused::later(http::explain(&error)))?;
    let status = response.status();
    if !status.is_success() {
        let text = format!(
            "The NZB file could not be fetched. {}",
            http::explain_status(status)
        );
        return Err(if matches!(status.as_u16(), 404 | 410) {
            Refused::gone(text)
        } else {
            Refused::later(text)
        });
    }
    let bytes = http::read(response, 200 << 20).await?;
    if let Some(nzb) = Nzb::read(&bytes) {
        return Ok(nzb.text);
    }
    // Usually an error of the indexer, such as that it was asked too often today.
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).into_owned();
    let said = crate::search::torznab::open(&text).and_then(|document| {
        document
            .root_element()
            .attribute("description")
            .map(str::to_owned)
    });
    Err(Refused::later(format!(
        "{}: {}",
        release.indexer_name,
        said.map_or_else(
            || "It did not give an NZB file.".to_owned(),
            |said| http::hide_keys(&said)
        )
    )))
}

/// Sends a release to the program that downloads it. Returns the number of the download.
pub async fn send(app: &Shared, order: Order) -> std::result::Result<String, Refused> {
    let release = &order.release;
    if is_busy(&app.db, order.book).await? {
        return Err(Refused::later("This book is being downloaded already."));
    }
    let clients = clients::all(&app.db).await?;
    let client = choose::client(&clients, release.kind);
    if client.is_none() && release.kind != Kind::Direct {
        return Err(Refused::later(if release.kind == Kind::Torrent {
            "No program for torrents is set up, such as qBittorrent. Add one in Settings, Download Clients."
        } else {
            "No program for Usenet is set up, such as SABnzbd. Add one in Settings, Download Clients."
        }));
    }
    let result = match client {
        Some(client) => give(app, &order, client).await,
        None => direct::start(app, &order).await,
    };
    match result {
        Ok(id) => {
            tracing::info!(
                "Sent \"{}\" to {}",
                release.title,
                client.map_or("Listenarr itself", |client| &client.name)
            );
            app.changed();
            Ok(id)
        }
        Err(refused) => {
            tracing::warn!(
                "\"{}\" could not be downloaded: {}",
                release.title,
                refused.text
            );
            if let (true, Some(identity)) = (refused.is_gone, release.identity()) {
                blocklist::block(
                    &app.db,
                    order.book,
                    &identity,
                    &release.title,
                    Some(release.size),
                    &refused.text,
                )
                .await?;
                app.changed();
            }
            Err(refused)
        }
    }
}

async fn is_busy(db: &SqlitePool, book: i64) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM Downloads WHERE AudiobookId = ? AND Status IN (0, 1, 2, 3, 5, 6, 9))")
        .bind(book)
        .fetch_one(db)
        .await?)
}

/// Writes the download down before it starts, so that it can never run without Listenarr knowing.
pub async fn insert(
    app: &Shared,
    order: &Order,
    client: &str,
    path: &str,
    hash: Option<&str>,
) -> Result<Download> {
    let release = &order.release;
    let mut download = Download {
        id: crate::settings::new_id(),
        book: Some(order.book),
        title: release.title.clone(),
        author: release.author.clone().unwrap_or_default(),
        // The address can have a key in it, and the page of the release says as much.
        url: release
            .page
            .clone()
            .unwrap_or_else(|| format!("{}#{}", release.indexer_name, release.id)),
        size: release.size,
        path: path.to_owned(),
        started: dates::now(),
        client: client.to_owned(),
        expected_size: Some(release.size),
        language: release.language.clone(),
        ..Download::default()
    };
    download.set("Source", release.indexer_name.clone());
    download.set("Seeders", release.seeders.unwrap_or(0));
    download.set("Quality", release.quality.clone().unwrap_or_default());
    download.set("Language", release.language.clone().unwrap_or_default());
    download.set("DownloadType", release.kind.name());
    if let Some(identity) = release.identity() {
        download.set("ReleaseIdentity", identity);
    }
    if let Some(hash) = hash {
        download.set("TorrentHash", hash);
        download.set("ClientDownloadId", hash);
    }
    let result = sqlx::query(
        "INSERT INTO Downloads (Id, AudiobookId, Title, Artist, Album, OriginalUrl, Status, Progress, TotalSize, DownloadedSize,
            DownloadPath, FinalPath, StartedAt, DownloadClientId, Metadata, ExpectedFileSize, Language, ActiveAudiobookDeduplicationKey)
         VALUES (?, ?, ?, ?, '', ?, 0, '0.0', ?, 0, ?, '', ?, ?, ?, ?, ?, ?)",
    )
    .bind(&download.id)
    .bind(download.book)
    .bind(&download.title)
    .bind(&download.author)
    .bind(&download.url)
    .bind(download.size)
    .bind(&download.path)
    .bind(&download.started)
    .bind(&download.client)
    .bind(Value::Object(download.facts.clone()).to_string())
    .bind(download.expected_size)
    .bind(&download.language)
    .bind(download.book)
    .execute(&app.db)
    .await;
    match result {
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
            Err(Error::conflict("This book is being downloaded already."))
        }
        other => other.map(|_| download).map_err(Into::into),
    }
}

async fn give(
    app: &Shared,
    order: &Order,
    client: &clients::Client,
) -> std::result::Result<String, Refused> {
    let release = &order.release;
    let title = release.title.clone();
    let parcel = match release.kind {
        Kind::Usenet => Parcel::Nzb {
            text: nzb(app, order).await?,
            title,
        },
        _ => {
            let torrent = torrent::fetch(app, release).await?;
            Parcel::Torrent {
                hash: torrent.hash,
                file: torrent.file,
                magnet: torrent.magnet,
                title,
            }
        }
    };
    let hash = match &parcel {
        Parcel::Torrent { hash, .. } => Some(hash.clone()),
        Parcel::Nzb { .. } => None,
    };
    let mut download = insert(
        app,
        order,
        &client.id,
        &client.download_path,
        hash.as_deref(),
    )
    .await?;
    match work::add(client, &parcel).await {
        Ok(id) => {
            download.set("ClientDownloadId", id);
            let facts = Value::Object(download.facts.clone()).to_string();
            sqlx::query("UPDATE Downloads SET Metadata = ? WHERE Id = ?")
                .bind(facts)
                .bind(&download.id)
                .execute(&app.db)
                .await
                .map_err(Error::from)?;
        }
        Err(error) => {
            write(
                app,
                &download,
                "DownloadFailed",
                "Failed",
                Some(error.message()),
                None,
            )
            .await?;
            forget(&app.db, &download.id).await?;
            // Nobody looks at it, so the same release would be tried again and again.
            let has_it = error.message().contains("already") && order.who == Who::Nobody;
            return Err(Refused {
                text: error.message().to_owned(),
                is_gone: has_it,
            });
        }
    }
    started(app, order, &download, &client.name).await?;
    Ok(download.id)
}

pub async fn started(app: &Shared, order: &Order, download: &Download, client: &str) -> Result<()> {
    let release = &order.release;
    let data = json!({ "Indexer": release.indexer_name, "Quality": release.quality, "Size": release.size, "Score": order.points });
    write(app, download, "Grabbed", "Succeeded", None, Some(data)).await?;
    let more = format!(
        "{} from {}, with {client}",
        release.title, release.indexer_name
    );
    notify::tell(
        app,
        "book-downloading",
        news(app, download.book, &download.title, more).await?,
    );
    Ok(())
}
