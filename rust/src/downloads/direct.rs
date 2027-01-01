//! Files that Listenarr downloads itself, such as the ones of the Internet Archive.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::Ordering},
    time::Duration,
};

use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::{DIRECT, Download, Order, Refused, insert, one, started, status, with_status, write};
use crate::{
    Shared,
    error::{Error, Result},
    http,
    naming::safe,
    search::release::Part,
    settings::Settings,
};

const TRIES: u32 = 5;

/// The ones that run now, so that they can be stopped.
#[derive(Default)]
pub struct Running {
    tasks: Mutex<HashMap<String, tokio::task::AbortHandle>>,
    /// Those that have their turn. The others wait.
    busy: std::sync::atomic::AtomicUsize,
}

/// Gives the place back, however the download ends.
struct Turn<'a>(&'a Running);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Running {
    async fn turn(&self, db: &sqlx::SqlitePool) -> Turn<'_> {
        loop {
            let most = Settings::load(db)
                .await
                .map_or(3, |settings| settings.max_concurrent_downloads);
            let most = usize::try_from(most).unwrap_or(1).max(1);
            let taken = self
                .busy
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |busy| {
                    (busy < most).then_some(busy + 1)
                });
            if taken.is_ok() {
                return Turn(self);
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    pub fn is_busy(&self) -> bool {
        !self.tasks.lock().unwrap().is_empty()
    }
}

fn folder(app: &Shared, id: &str) -> PathBuf {
    app.config.in_config("downloads").join(id)
}

pub async fn start(app: &Shared, order: &Order) -> std::result::Result<String, Refused> {
    let release = &order.release;
    if release.parts.is_empty()
        || !release
            .parts
            .iter()
            .all(|part| part.url.starts_with("https://archive.org/download/"))
    {
        return Err(Refused::gone(
            "Listenarr does not download files from there.",
        ));
    }
    let download = insert(app, order, DIRECT, "", None).await?;
    let folder = folder(app, &download.id);
    let mut download = Download {
        path: folder.to_string_lossy().into_owned(),
        ..download
    };
    download.set("DirectDownloadParts", json!(release.parts));
    download.set("ClientContentPath", download.path.clone());
    sqlx::query("UPDATE Downloads SET Metadata = ?, DownloadPath = ? WHERE Id = ?")
        .bind(serde_json::Value::Object(download.facts.clone()).to_string())
        .bind(&download.path)
        .bind(&download.id)
        .execute(&app.db)
        .await
        .map_err(Error::from)?;
    started(app, order, &download, "Listenarr").await?;
    run(app, download.id.clone());
    Ok(download.id)
}

/// Goes on with what was running when Listenarr stopped.
pub async fn go_on(app: &Shared) -> Result<()> {
    for download in with_status(
        &app.db,
        &[status::QUEUED, status::DOWNLOADING, status::PAUSED],
    )
    .await?
    {
        if download.is_direct() {
            run(app, download.id);
        }
    }
    Ok(())
}

fn run(app: &Shared, id: String) {
    let task = {
        let (app, id) = (app.clone(), id.clone());
        tokio::spawn(async move {
            let result = {
                let _turn = app.direct.turn(&app.db).await;
                fetch_all(&app, &id).await
            };
            app.direct.tasks.lock().unwrap().remove(&id);
            if let Err(error) = finish(&app, &id, result).await {
                tracing::error!("A download could not be finished: {}", error.message());
            }
            app.changed();
        })
    };
    app.direct
        .tasks
        .lock()
        .unwrap()
        .insert(id, task.abort_handle());
}

pub async fn stop(app: &Shared, download: &Download) {
    let running = app.direct.tasks.lock().unwrap().remove(&download.id);
    if let Some(running) = running {
        running.abort();
    }
    let folder = folder(app, &download.id);
    // Only its own folder, whatever the database says.
    if folder.to_string_lossy() == download.path {
        let _ = tokio::fs::remove_dir_all(folder).await;
    }
}

async fn finish(app: &Shared, id: &str, result: Result<()>) -> Result<()> {
    let mut download = one(&app.db, id).await?;
    let was = download.status;
    match result {
        Ok(()) => {
            download.status = status::COMPLETED;
            download.progress = 100.0;
            download.done = download.size;
            download.completed = Some(crate::dates::now());
            if download.save(&mut *app.db.acquire().await?, was).await? {
                write(app, &download, "DownloadCompleted", "Succeeded", None, None).await?;
                app.imports.notify_one();
            }
        }
        Err(error) => {
            download.status = status::FAILED;
            download.problem = Some(error.message().to_owned());
            if download.save(&mut *app.db.acquire().await?, was).await? {
                let reason = error.message();
                write(
                    app,
                    &download,
                    "DownloadFailed",
                    "Failed",
                    Some(reason),
                    None,
                )
                .await?;
                if let (Some(book), Some(identity)) = (download.book, download.identity()) {
                    crate::blocklist::block(
                        &app.db,
                        book,
                        &identity,
                        &download.title,
                        download.expected_size,
                        reason,
                    )
                    .await?;
                }
                let _ = tokio::fs::remove_dir_all(folder(app, id)).await;
            }
        }
    }
    Ok(())
}

#[allow(clippy::cast_precision_loss)]
async fn fetch_all(app: &Shared, id: &str) -> Result<()> {
    let download = one(&app.db, id).await?;
    let parts: Vec<Part> = download
        .facts
        .get("DirectDownloadParts")
        .cloned()
        .and_then(|parts| serde_json::from_value(parts).ok())
        .unwrap_or_default();
    if parts.is_empty() {
        return Err(Error::bad(
            "Listenarr does not know any more which files belong to it.",
        ));
    }
    let folder = folder(app, id);
    tokio::fs::create_dir_all(&folder).await?;
    let all: i64 = parts.iter().map(|part| part.size).sum::<i64>().max(1);
    let mut done = 0;
    for part in &parts {
        let path = folder.join(safe(&part.name));
        let mut last = Error::bad("It could not be reached.");
        for attempt in 0..TRIES {
            match fetch_one(app, id, part, &path, done, all).await {
                Ok(()) => {
                    last = Error::bad("");
                    break;
                }
                Err(error) => {
                    tracing::warn!("{}: {}", part.name, error.message());
                    last = error;
                    tokio::time::sleep(Duration::from_secs(5 * 3u64.pow(attempt))).await;
                }
            }
        }
        if !last.message().is_empty() {
            return Err(last);
        }
        done += part.size;
    }
    Ok(())
}

/// Goes on where an earlier try stopped.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
async fn fetch_one(
    app: &Shared,
    id: &str,
    part: &Part,
    path: &Path,
    before: i64,
    all: i64,
) -> Result<()> {
    if tokio::fs::metadata(path)
        .await
        .is_ok_and(|known| part.size <= 0 || known.len() as i64 == part.size)
    {
        return Ok(());
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    let temporary = PathBuf::from(name);
    let mut have = tokio::fs::metadata(&temporary)
        .await
        .map_or(0, |known| known.len());
    let mut request = http::CLIENT
        .get(&part.url)
        .timeout(Duration::from_secs(6 * 3600));
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await?;
    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        tokio::fs::remove_file(&temporary).await?;
        return Err(Error::bad("It changed while it was downloaded."));
    }
    if !status.is_success() {
        return Err(Error::bad(http::explain_status(status)));
    }
    if status != reqwest::StatusCode::PARTIAL_CONTENT {
        have = 0;
    }
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(have > 0)
        .truncate(have == 0)
        .open(&temporary)
        .await?;
    let mut told = std::time::Instant::now();
    loop {
        let next = tokio::time::timeout(Duration::from_secs(60), response.chunk())
            .await
            .map_err(|_| Error::bad("It stopped sending."))??;
        let Some(bytes) = next else { break };
        file.write_all(&bytes).await?;
        have += bytes.len() as u64;
        if told.elapsed() > Duration::from_secs(5) {
            told = std::time::Instant::now();
            let done = before + have as i64;
            sqlx::query(
                "UPDATE Downloads SET Status = ?, DownloadedSize = ?, Progress = ? WHERE Id = ?",
            )
            .bind(status::DOWNLOADING)
            .bind(done)
            .bind(format!(
                "{:.2}",
                (done as f64 * 100.0 / all as f64).clamp(0.0, 99.9)
            ))
            .bind(id)
            .execute(&app.db)
            .await?;
            app.changed();
        }
    }
    file.sync_all().await?;
    drop(file);
    if part.size > 0 && have as i64 != part.size {
        return Err(Error::bad("It ended too early."));
    }
    tokio::fs::rename(&temporary, path).await?;
    Ok(())
}
