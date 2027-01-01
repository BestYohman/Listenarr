//! Follows what the clients do, and writes down how far each download is.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::json;
use time::OffsetDateTime;

use super::{Download, forget, news, status, with_status, write};
use crate::{
    Shared, blocklist,
    clients::{
        self, Client,
        work::{self, Item, Listing, State, Which},
    },
    dates,
    error::Result,
    mappings, notify,
    settings::{Settings, Upgrades},
};

/// A download that is new may not be in the list of its client yet.
const ORPHAN_AFTER: Duration = Duration::from_secs(5 * 60);
/// A torrent needs a while to find others.
pub const STARTING: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
struct Turn {
    next: Option<Instant>,
    failures: u32,
    problem: Option<String>,
}

/// What the clients said last. It is only for the pages.
#[derive(Default)]
pub struct Monitor {
    turns: Mutex<HashMap<String, Turn>>,
    items: Mutex<HashMap<String, Item>>,
}

impl Monitor {
    pub fn item(&self, download: &str) -> Option<Item> {
        self.items.lock().unwrap().get(download).cloned()
    }

    /// Clients that did not answer the last time, by their number.
    pub fn problems(&self) -> HashMap<String, String> {
        let turns = self.turns.lock().unwrap();
        turns
            .iter()
            .filter_map(|(id, turn)| Some((id.clone(), turn.problem.clone()?)))
            .collect()
    }

    fn is_due(&self, client: &str) -> bool {
        self.turns
            .lock()
            .unwrap()
            .get(client)
            .and_then(|turn| turn.next)
            .is_none_or(|next| next <= Instant::now())
    }

    fn note(&self, client: &str, every: Duration, problem: Option<String>) {
        let mut turns = self.turns.lock().unwrap();
        let turn = turns.entry(client.to_owned()).or_default();
        turn.failures = if problem.is_some() {
            turn.failures + 1
        } else {
            0
        };
        let wait = match turn.failures {
            0 => every,
            failures => Duration::from_secs(30 * 2u64.pow((failures - 1).min(5)))
                .min(Duration::from_secs(900)),
        };
        // A bit early, as the next turn must not miss it by a moment.
        turn.next = Some(Instant::now() + wait.saturating_sub(Duration::from_secs(1)));
        turn.problem = problem;
    }
}

#[cfg(test)]
impl Monitor {
    /// Asks all of them the next time.
    pub fn hurry(&self) {
        self.turns.lock().unwrap().clear();
    }
}

/// How often clients are asked.
pub fn interval(settings: &Settings) -> Duration {
    Duration::from_secs(
        u64::try_from(settings.polling_interval_seconds)
            .unwrap_or(30)
            .clamp(5, 3600),
    )
}

pub async fn run(app: &Shared) -> Result<()> {
    let settings = Settings::load(&app.db).await?;
    let downloads = with_status(
        &app.db,
        &[status::QUEUED, status::DOWNLOADING, status::PAUSED],
    )
    .await?;
    let mut is_changed = false;
    app.monitor
        .items
        .lock()
        .unwrap()
        .retain(|id, _| downloads.iter().any(|download| download.id == *id));
    for client in clients::all(&app.db)
        .await?
        .iter()
        .filter(|client| client.is_enabled)
    {
        let own: Vec<&Download> = downloads
            .iter()
            .filter(|download| download.client == client.id)
            .collect();
        if own.is_empty() || !app.monitor.is_due(&client.id) {
            continue;
        }
        let ids: Vec<String> = own
            .iter()
            .filter_map(|download| download.in_client())
            .collect();
        match work::list(client, Which::Only(&ids)).await {
            Ok(listing) => {
                app.monitor.note(&client.id, interval(&settings), None);
                is_changed |= take_over(app, &settings, client, &own, listing).await?;
            }
            Err(error) => {
                tracing::warn!("{}", error.message());
                app.monitor.note(
                    &client.id,
                    interval(&settings),
                    Some(error.message().to_owned()),
                );
                is_changed = true;
            }
        }
    }
    if is_changed {
        app.changed();
    }
    Ok(())
}

async fn take_over(
    app: &Shared,
    settings: &Settings,
    client: &Client,
    downloads: &[&Download],
    listing: Listing,
) -> Result<bool> {
    let limits = Upgrades::load(app);
    let mut is_changed = false;
    for download in downloads {
        let item = download.in_client().and_then(|id| {
            listing
                .items
                .iter()
                .find(|item| item.id.eq_ignore_ascii_case(&id))
        });
        let Some(item) = item else {
            let is_old = dates::since(&download.started).is_some_and(|age| age >= ORPHAN_AFTER);
            if is_old && listing.is_complete {
                tracing::info!(
                    "\"{}\" is no longer in {}, so it is forgotten",
                    download.title,
                    client.name
                );
                write(
                    app,
                    download,
                    "Removed",
                    "Succeeded",
                    Some(&format!("It is no longer in {}.", client.name)),
                    None,
                )
                .await?;
                forget(&app.db, &download.id).await?;
                is_changed = true;
            }
            continue;
        };
        app.monitor
            .items
            .lock()
            .unwrap()
            .insert(download.id.clone(), item.clone());
        let mut new = (*download).clone();
        update(&mut new, item, &limits, OffsetDateTime::now_utc());
        for (remote, is_content) in [(&item.folder, false), (&item.content, true)] {
            if let Some(remote) = remote {
                let here = mappings::here(&app.db, &client.id, remote)
                    .await?
                    .to_string_lossy()
                    .into_owned();
                if is_content {
                    new.set("ClientContentPath", here)
                } else {
                    new.path = here
                }
            }
        }
        if !new
            .save(&mut *app.db.acquire().await?, download.status)
            .await?
        {
            continue;
        }
        is_changed = true;
        if new.status == download.status {
            continue;
        }
        match new.status {
            status::FAILED => failed(app, settings, client, &new).await?,
            status::COMPLETED => {
                let data = json!({ "Path": new.fact("ClientContentPath") });
                write(
                    app,
                    &new,
                    "DownloadCompleted",
                    "Succeeded",
                    None,
                    Some(data),
                )
                .await?;
                app.imports.notify_one();
            }
            _ => {}
        }
    }
    Ok(is_changed)
}

/// Brings a download up to what its client says.
#[allow(clippy::cast_precision_loss)]
fn update(download: &mut Download, item: &Item, limits: &Upgrades, now: OffsetDateTime) {
    download.problem.clone_from(&item.problem);
    download.progress = item.progress;
    if item.size > 0 {
        download.size = item.size;
        download.done = item.done.min(item.size);
    }
    download.set("Stalled", item.is_stalled);
    download.set("CanBeRemoved", true);
    download.set("ClientState", format!("{:?}", item.state).to_lowercase());
    download.status = match item.state {
        State::Queued => status::QUEUED,
        State::Downloading => status::DOWNLOADING,
        State::Paused => status::PAUSED,
        State::Completed => status::COMPLETED,
        State::Failed => status::FAILED,
    };
    if let Some(reason) = give_up(download, item, limits, now) {
        download.problem = Some(reason);
        download.status = status::FAILED;
    }
    match download.status {
        status::FAILED => {
            let reason = download
                .problem
                .get_or_insert_with(|| "The client marked it as failed.".to_owned())
                .clone();
            download.set("ClientFailureReason", reason);
        }
        status::COMPLETED => {
            download.progress = 100.0;
            download.completed = Some(dates::now());
        }
        _ => {}
    }
}

fn hours(count: i64) -> String {
    if count == 1 {
        "1 hour".to_owned()
    } else {
        format!("{count} hours")
    }
}

/// Whether nobody has shared anything of a torrent for so long that another release is better.
fn give_up(
    download: &mut Download,
    item: &Item,
    limits: &Upgrades,
    now: OffsetDateTime,
) -> Option<String> {
    const SINCE: &str = "StalledWithNothingSinceUtc";
    const AT: &str = "StalledAtProgress";
    let has_nothing = item.done <= 0 && item.progress <= 0.0;
    let is_stuck = item.is_stalled
        && item.state == State::Downloading
        && (has_nothing || item.seeders.unwrap_or(0) == 0);
    if !is_stuck {
        download.facts.remove(SINCE);
        download.facts.remove(AT);
        return None;
    }
    let since = download.fact(SINCE).as_deref().and_then(dates::read);
    let at = download.fact(AT).and_then(|at| at.parse::<f64>().ok());
    let (Some(since), false) = (since, at.is_some_and(|at| item.progress > at + 0.05)) else {
        download.set(SINCE, crate::json::utc_date(&dates::stored(now)));
        download.set(AT, item.progress.to_string());
        return None;
    };
    let most = if has_nothing {
        limits.stalled_give_up_hours
    } else {
        limits.stalled_partial_give_up_hours
    };
    if most <= 0 || now - since < time::Duration::hours(most) {
        return None;
    }
    Some(if has_nothing {
        format!(
            "Nobody shared any of this torrent in {}, so Listenarr gave up on it and will look for another release.",
            hours(most)
        )
    } else {
        format!(
            "Nobody shared the rest of this torrent in {} ({:.1}% had downloaded), so Listenarr gave up on it and will look for another release.",
            hours(most),
            item.progress
        )
    })
}

/// A download that will come to nothing: it is written down, blocked and taken out of the client.
pub async fn failed(
    app: &Shared,
    settings: &Settings,
    client: &Client,
    download: &Download,
) -> Result<()> {
    let reason = download
        .problem
        .as_deref()
        .unwrap_or("The download failed.");
    tracing::warn!("\"{}\" failed: {reason}", download.title);
    write(
        app,
        download,
        "DownloadFailed",
        "Failed",
        Some(reason),
        None,
    )
    .await?;
    notify::tell(
        app,
        "Failed",
        news(
            app,
            download.book,
            &download.title,
            format!("{}\n{reason}", download.title),
        )
        .await?,
    );
    if !settings.failed_download_handling_enabled {
        return Ok(());
    }
    if let (Some(book), Some(identity)) = (download.book, download.identity()) {
        let size = download
            .expected_size
            .or(Some(download.size).filter(|size| *size > 0));
        blocklist::block(&app.db, book, &identity, &download.title, size, reason).await?;
    }
    if let Some(id) = download.in_client() {
        // What is left of it is of no use to anybody.
        if let Err(error) = work::remove(client, &id, false).await {
            tracing::warn!(
                "The failed download \"{}\" stays in {}: {}",
                download.title,
                client.name,
                error.message()
            );
        }
    }
    if let (true, Some(book)) = (settings.failed_download_auto_search, download.book) {
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(error) = crate::search::automatic::after_failure(&app, book).await {
                tracing::warn!("The search for another release failed: {}", error.message());
            }
        });
    }
    Ok(())
}

/// Whether a download counts when only a few may run at once. One that nobody shares does not.
pub fn is_moving(download: &Download) -> bool {
    dates::since(&download.started).is_some_and(|age| age < STARTING)
        || download.fact("Stalled").as_deref() != Some("true")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(progress: f64, seeders: i64) -> Item {
        #[allow(clippy::cast_possible_truncation)]
        let done = progress as i64;
        Item {
            state: State::Downloading,
            progress,
            size: 100,
            done,
            seeders: Some(seeders),
            is_stalled: true,
            ..Item::default()
        }
    }

    #[test]
    fn gives_up_only_after_a_long_time() {
        let limits = Upgrades {
            stalled_give_up_hours: 6,
            stalled_partial_give_up_hours: 24,
            ..Upgrades::default()
        };
        let start = OffsetDateTime::now_utc();
        let at = |hours: i64| start + time::Duration::hours(hours);
        let mut download = Download {
            status: status::DOWNLOADING,
            ..Download::default()
        };
        for hour in 0..6 {
            update(&mut download, &item(0.0, 3), &limits, at(hour));
            assert_eq!(download.status, status::DOWNLOADING);
        }
        update(&mut download, &item(0.0, 3), &limits, at(6));
        assert_eq!(download.status, status::FAILED);
        assert!(download.problem.unwrap().contains("in 6 hours"));
        // Progress starts the clock again, and seeders that are there may still come back.
        let mut download = Download {
            status: status::DOWNLOADING,
            ..Download::default()
        };
        update(&mut download, &item(10.0, 0), &limits, at(0));
        update(&mut download, &item(20.0, 0), &limits, at(20));
        update(&mut download, &item(20.0, 0), &limits, at(43));
        assert_eq!(download.status, status::DOWNLOADING);
        update(&mut download, &item(20.0, 1), &limits, at(50));
        assert_eq!(download.status, status::DOWNLOADING);
        update(&mut download, &item(20.0, 0), &limits, at(51));
        update(&mut download, &item(20.0, 0), &limits, at(75));
        assert_eq!(download.status, status::FAILED);
        assert!(download.problem.unwrap().contains("20.0% had downloaded"));
        // Switched off.
        let never = Upgrades {
            stalled_give_up_hours: 0,
            ..limits
        };
        let mut download = Download {
            status: status::DOWNLOADING,
            ..Download::default()
        };
        update(&mut download, &item(0.0, 0), &never, at(0));
        update(&mut download, &item(0.0, 0), &never, at(500));
        assert_eq!(download.status, status::DOWNLOADING);
    }
}
