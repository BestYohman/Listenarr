//! What is being downloaded now, for the page and for other programs.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{DIRECT, Download, forget, one, status, with_status, write};
use crate::{
    Shared, blocklist,
    clients::{
        self, Client,
        work::{self, Which},
    },
    db::get,
    error::{Error, Result},
    settings::Settings,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub id: String,
    pub audiobook_id: Option<i64>,
    pub book: Option<String>,
    pub title: String,
    pub status: &'static str,
    pub progress: f64,
    pub size: i64,
    pub downloaded: i64,
    pub download_speed: i64,
    pub eta: Option<i64>,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub quality: Option<String>,
    pub indexer: Option<String>,
    pub download_client: String,
    pub download_client_id: String,
    pub download_client_type: String,
    pub added_at: String,
    pub error_message: Option<String>,
    /// Somebody can say that it may take the place of the copy that is there.
    pub can_be_approved: bool,
    /// It is in the client, but not from Listenarr.
    pub is_external: bool,
}

fn name(status: i64) -> &'static str {
    match status {
        status::QUEUED => "queued",
        status::DOWNLOADING => "downloading",
        status::PAUSED => "paused",
        status::COMPLETED | status::READY => "completed",
        status::IMPORT_BLOCKED => "importblocked",
        status::PROCESSING | status::IMPORT_PENDING => "importing",
        status::MOVED => "imported",
        _ => "failed",
    }
}

fn line(
    app: &Shared,
    download: &Download,
    clients: &[Client],
    books: &HashMap<i64, String>,
) -> Line {
    let client = clients.iter().find(|client| client.id == download.client);
    let item = app.monitor.item(&download.id).unwrap_or_default();
    let messages = || {
        download
            .block_messages
            .iter()
            // The C# version ends with a hint that is of no use here.
            .rfind(|message| !message.starts_with("See the log of job "))
            .cloned()
            .or_else(|| download.block_reason.clone())
    };
    Line {
        id: download.id.clone(),
        audiobook_id: download.book,
        book: download.book.and_then(|book| books.get(&book).cloned()),
        title: download.title.clone(),
        status: name(download.status),
        progress: download.progress,
        size: download.size,
        downloaded: download.done,
        download_speed: item.speed,
        eta: item.seconds_left.filter(|_| item.speed > 0),
        seeders: item.seeders,
        leechers: item.leechers,
        quality: download.fact("Quality"),
        indexer: download.fact("Source"),
        download_client: if download.is_direct() {
            "Listenarr".to_owned()
        } else {
            client.map_or_else(|| "Gone".to_owned(), |client| client.name.clone())
        },
        download_client_id: download.client.clone(),
        download_client_type: if download.is_direct() {
            DIRECT.to_owned()
        } else {
            client.map(|client| client.kind.clone()).unwrap_or_default()
        },
        added_at: crate::json::utc_date(&download.started),
        error_message: if download.status == status::IMPORT_BLOCKED {
            messages()
        } else {
            download.problem.clone()
        },
        can_be_approved: download.status == status::IMPORT_BLOCKED
            && download.fact("ReplacementReview").is_some(),
        is_external: false,
    }
}

pub async fn lines(app: &Shared) -> Result<Vec<Line>> {
    let downloads = with_status(
        &app.db,
        &[
            status::QUEUED,
            status::DOWNLOADING,
            status::PAUSED,
            status::COMPLETED,
            status::PROCESSING,
            status::READY,
            status::IMPORT_BLOCKED,
            status::IMPORT_PENDING,
        ],
    )
    .await?;
    let clients = clients::all(&app.db).await?;
    let books: HashMap<i64, String> = sqlx::query(
        "SELECT Id, Title FROM Audiobooks WHERE Id IN (SELECT AudiobookId FROM Downloads WHERE Status NOT IN (4, 7, 10))",
    )
    .fetch_all(&app.db)
    .await?
    .iter()
    .map(|row| (get(row, "Id"), get::<Option<String>>(row, "Title").unwrap_or_default()))
    .collect();
    let mut lines: Vec<Line> = downloads
        .iter()
        .rev()
        .map(|download| line(app, download, &clients, &books))
        .collect();
    if Settings::load(&app.db)
        .await?
        .show_completed_external_downloads
    {
        lines.extend(external(app, &clients).await?);
    }
    Ok(lines)
}

/// Finished downloads in the clients that Listenarr did not start.
async fn external(app: &Shared, clients: &[Client]) -> Result<Vec<Line>> {
    let known: Vec<String> = sqlx::query("SELECT * FROM Downloads")
        .fetch_all(&app.db)
        .await?
        .iter()
        .filter_map(|row| Download::read(row).in_client().map(|id| id.to_lowercase()))
        .collect();
    let mut lines = Vec::new();
    for client in clients.iter().filter(|client| client.is_enabled) {
        // A client that does not answer has nothing to show.
        let Ok(Ok(listing)) = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            work::list(client, Which::All),
        )
        .await
        else {
            continue;
        };
        for item in listing.items {
            if item.state != work::State::Completed || known.contains(&item.id.to_lowercase()) {
                continue;
            }
            lines.push(Line {
                id: item.id,
                audiobook_id: None,
                book: None,
                title: item.title,
                status: "completed",
                progress: 100.0,
                size: item.size,
                downloaded: item.done,
                download_speed: 0,
                eta: None,
                seeders: item.seeders,
                leechers: item.leechers,
                quality: None,
                indexer: None,
                download_client: client.name.clone(),
                download_client_id: client.id.clone(),
                download_client_type: client.kind.clone(),
                added_at: item
                    .added
                    .map(|at| crate::json::utc_date(&crate::dates::stored(at)))
                    .unwrap_or_default(),
                error_message: None,
                can_be_approved: false,
                is_external: true,
            });
        }
    }
    Ok(lines)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HowToRemove {
    /// This release is not taken for this book again.
    pub block: bool,
    /// Keeps it running in the client.
    pub keep_in_client: bool,
    pub with_files: bool,
}

pub async fn remove(app: &Shared, id: &str, how: HowToRemove) -> Result<Download> {
    let download = one(&app.db, id).await?;
    if matches!(download.status, status::PROCESSING) {
        return Err(Error::conflict(
            "Its files are being imported right now. Try again in a moment.",
        ));
    }
    if download.is_direct() {
        super::direct::stop(app, &download).await;
    } else if let (false, Some(in_client)) = (how.keep_in_client, download.in_client())
        && let Some(client) = clients::one(&app.db, &download.client)
            .await?
            .filter(|client| client.is_enabled)
    {
        work::remove(&client, &in_client, how.with_files).await?;
    }
    if let (true, Some(book), Some(identity)) = (how.block, download.book, download.identity()) {
        blocklist::block(
            &app.db,
            book,
            &identity,
            &download.title,
            download.expected_size,
            "You removed it from the queue.",
        )
        .await?;
    }
    write(
        app,
        &download,
        "Removed",
        "Succeeded",
        Some(if how.block {
            "Removed from the queue and blocked."
        } else {
            "Removed from the queue."
        }),
        None,
    )
    .await?;
    forget(&app.db, &download.id).await?;
    app.changed();
    Ok(download)
}

/// Tries a blocked import again. `approve` also allows it to take the place of the copy that is there.
pub async fn import_again(app: &Shared, id: &str, approve: bool) -> Result<()> {
    let mut download = one(&app.db, id).await?;
    let was = download.status;
    if !matches!(
        was,
        status::IMPORT_BLOCKED
            | status::COMPLETED
            | status::IMPORT_PENDING
            | status::QUALITY_SKIPPED
            | status::FAILED
    ) {
        return Err(Error::conflict("There is nothing to import yet."));
    }
    if approve {
        let question = download
            .fact("ReplacementReview")
            .ok_or_else(|| Error::conflict("This download does not need your approval."))?;
        download.set("ReplacementApproved", question);
    }
    download.facts.remove("ReplacementReview");
    download.facts.remove("NextImportAt");
    download.status = status::IMPORT_PENDING;
    download.attempts = 0;
    download.block_reason = None;
    download.block_messages.clear();
    download.problem = None;
    let saved = download
        .save(&mut *app.db.acquire().await?, was)
        .await
        .map_err(|error| {
            if error.message().contains("UNIQUE") {
                Error::conflict("Another download of this book is running.")
            } else {
                error
            }
        })?;
    if !saved {
        return Err(Error::conflict(
            "The download changed meanwhile. Look again.",
        ));
    }
    app.imports.notify_one();
    app.changed();
    Ok(())
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Value>> {
    let problems = app.monitor.problems();
    let clients: Vec<Value> = clients::all(&app.db)
        .await?
        .iter()
        .filter(|client| client.is_enabled)
        .map(|client| {
            json!({ "id": client.id, "name": client.name, "isUnavailable": problems.contains_key(&client.id), "failureReason": problems.get(&client.id) })
        })
        .collect();
    Ok(Json(json!({
        "items": lines(&app).await?,
        "clients": clients,
        "generatedAt": crate::json::utc_date(&crate::dates::now()),
        "hasUnavailableClients": !problems.is_empty(),
    })))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoveQuery {
    force: bool,
    block: bool,
}

pub async fn delete(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Query(how): Query<RemoveQuery>,
) -> Result<Json<Value>> {
    let removed = remove(
        &app,
        &id,
        HowToRemove {
            block: how.block,
            keep_in_client: how.force,
            with_files: false,
        },
    )
    .await?;
    Ok(Json(
        json!({ "message": "Removed from the queue", "id": removed.id }),
    ))
}

pub async fn all(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    // Ones of a program that is switched off or gone are of no use to anybody.
    let clients: Vec<String> = clients::all(&app.db)
        .await?
        .into_iter()
        .filter(|client| client.is_enabled)
        .map(|client| client.id)
        .collect();
    let rows = sqlx::query("SELECT * FROM Downloads ORDER BY StartedAt DESC")
        .fetch_all(&app.db)
        .await?;
    let is_shown = |download: &Download| {
        download.is_direct()
            || matches!(
                download.status,
                status::IMPORT_BLOCKED | status::QUALITY_SKIPPED
            )
            || clients.contains(&download.client)
    };
    Ok(Json(
        rows.iter()
            .map(Download::read)
            .filter(is_shown)
            .map(|download| download.answer())
            .collect(),
    ))
}

pub async fn active(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        with_status(&app.db, &status::ACTIVE)
            .await?
            .iter()
            .map(Download::answer)
            .collect(),
    ))
}

pub async fn show(State(app): State<Shared>, Path(id): Path<String>) -> Result<Json<Value>> {
    Ok(Json(one(&app.db, &id).await?.answer()))
}

pub async fn forget_one(State(app): State<Shared>, Path(id): Path<String>) -> Result<Json<Value>> {
    let download = one(&app.db, &id).await?;
    forget(&app.db, &download.id).await?;
    app.changed();
    Ok(Json(
        json!({ "message": "Download deleted successfully", "id": download.id }),
    ))
}

async fn forget_with(app: &Shared, status: i64) -> Result<Json<Value>> {
    let gone = sqlx::query("DELETE FROM Downloads WHERE Status = ?")
        .bind(status)
        .execute(&app.db)
        .await?
        .rows_affected();
    app.changed();
    Ok(Json(
        json!({ "message": format!("{gone} removed"), "count": gone }),
    ))
}

pub async fn forget_done(State(app): State<Shared>) -> Result<Json<Value>> {
    forget_with(&app, status::MOVED).await
}

pub async fn forget_failed(State(app): State<Shared>) -> Result<Json<Value>> {
    forget_with(&app, status::FAILED).await
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Again {
    approve: bool,
}

pub async fn retry(
    State(app): State<Shared>,
    Path(id): Path<String>,
    Query(again): Query<Again>,
) -> Result<Json<Value>> {
    import_again(&app, &id, again.approve).await?;
    Ok(Json(
        json!({ "message": "The import is tried again", "id": id }),
    ))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Send {
    download_reference: String,
    audiobook_id: Option<i64>,
}

/// Starts the download of a release that a search showed.
pub async fn send(State(app): State<Shared>, Json(send): Json<Send>) -> Result<Json<Value>> {
    let book = send
        .audiobook_id
        .ok_or_else(|| Error::bad("Say which book it is for (audiobookId)."))?;
    let id = crate::pages::releases::send(&app, &send.download_reference, book).await?;
    Ok(Json(
        json!({ "downloadId": id, "message": "Sent to download client successfully" }),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchNow {
    audiobook_id: i64,
}

pub async fn search_now(
    State(app): State<Shared>,
    Json(search): Json<SearchNow>,
) -> Result<Json<Value>> {
    let outcome = crate::search::automatic::now(&app, search.audiobook_id).await?;
    let is_sent = matches!(outcome, crate::search::automatic::Outcome::Sent { .. });
    Ok(Json(
        json!({ "success": is_sent, "message": outcome.text() }),
    ))
}
