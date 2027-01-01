//! Searching for wanted books and better copies, one after the other, without anybody asking.

use std::time::Duration;

use super::{
    Who, choose,
    wanted::{self, Wanted},
};
use crate::{
    Shared,
    abook::Errand,
    clients, dates,
    downloads::{self, Order, monitor, status},
    error::{Error, Result},
    settings::{Settings, Upgrades},
};

/// What came of looking for a book.
#[derive(Debug)]
pub enum Outcome {
    Sent { title: String },
    Nothing(String),
}

impl Outcome {
    pub fn text(&self) -> String {
        match self {
            Self::Sent { title } => format!("Downloading \"{title}\"."),
            Self::Nothing(reason) => reason.clone(),
        }
    }
}

/// How often all books are gone through.
pub fn interval(settings: &Settings) -> Duration {
    Duration::from_secs(
        3600 * u64::try_from(settings.automatic_search_interval_hours)
            .unwrap_or(1)
            .clamp(1, 168),
    )
}

/// Goes once through the monitored books that were not searched for a while.
pub async fn run(app: &Shared) -> Result<()> {
    let settings = Settings::load(&app.db).await?;
    let cooldown = Duration::from_secs(
        3600 * u64::try_from(settings.automatic_search_cooldown_hours)
            .unwrap_or(24)
            .clamp(1, 720),
    );
    let delay = Duration::from_secs(
        u64::try_from(settings.automatic_search_book_delay_seconds)
            .unwrap_or(5)
            .min(300),
    );
    let books: Vec<i64> = sqlx::query_scalar(
        "SELECT Id FROM Audiobooks WHERE Monitored AND QualityProfileId IS NOT NULL AND (LastSearchTime IS NULL OR LastSearchTime < ?)
         ORDER BY LastSearchTime IS NOT NULL, LastSearchTime, Id",
    )
    .bind(dates::ago(cooldown))
    .fetch_all(&app.db)
    .await?;
    if books.is_empty() {
        return Ok(());
    }
    tracing::info!(
        "Looking for {}",
        crate::text::count(books.len(), "book", "books")
    );
    let (mut searched, mut sent, mut waiting) = (0, 0, 0);
    for book in books {
        if must_wait(app, book).await? {
            waiting += 1;
            continue;
        }
        // Somebody can have changed it since the list was made.
        let Ok(wanted) = wanted::load(&app.db, book).await else {
            continue;
        };
        if !wanted.monitored || why_not(&wanted).is_some() {
            continue;
        }
        if searched > 0 {
            tokio::time::sleep(delay).await;
        }
        match one(app, &wanted, Who::Nobody).await {
            Ok(outcome) => {
                sent += usize::from(matches!(outcome, Outcome::Sent { .. }));
                tracing::debug!("{}: {}", wanted.title, outcome.text());
                mark(app, book).await?;
            }
            // It was not really searched for, so it stays at the front.
            Err(error) => tracing::warn!("Book {book} ({}): {}", wanted.title, error.message()),
        }
        searched += 1;
    }
    if searched > 0 {
        tracing::info!(
            "Searched for {searched}, sent {sent} to the download clients, and left {waiting} for later"
        );
    }
    Ok(())
}

async fn mark(app: &Shared, book: i64) -> Result<()> {
    sqlx::query("UPDATE Audiobooks SET LastSearchTime = ? WHERE Id = ?")
        .bind(dates::now())
        .bind(book)
        .execute(&app.db)
        .await?;
    Ok(())
}

/// Only so many downloads run at once, where that is wanted. Ones that do not move do not count.
async fn must_wait(app: &Shared, book: i64) -> Result<bool> {
    let limits = Upgrades::load(app);
    let has_files: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM AudiobookFiles WHERE AudiobookId = ?)")
            .bind(book)
            .fetch_one(&app.db)
            .await?;
    let most = if has_files {
        limits.max_active_downloads
    } else {
        limits.max_active_missing_downloads
    };
    if most <= 0 {
        return Ok(false);
    }
    let running = downloads::with_status(
        &app.db,
        &[
            status::QUEUED,
            status::DOWNLOADING,
            status::COMPLETED,
            status::PROCESSING,
            status::IMPORT_PENDING,
        ],
    )
    .await?;
    let count = running
        .iter()
        .filter(|download| download.problem.is_none() && monitor::is_moving(download))
        .filter(|download| {
            dates::since(&download.started).is_some_and(|age| age < Duration::from_secs(48 * 3600))
        })
        .count();
    Ok(i64::try_from(count).unwrap_or(i64::MAX) >= most)
}

/// Why a book is not searched for at all.
fn why_not(wanted: &Wanted) -> Option<String> {
    if wanted.profile.is_none() {
        return Some("The book has no quality profile.".into());
    }
    if wanted.is_busy() {
        return Some("This book is being downloaded already.".into());
    }
    if wanted.is_good_enough() {
        return Some("The copy that is there is as good as its quality profile wants.".into());
    }
    wanted.reason_not_to_upgrade().map(str::to_owned)
}

pub async fn one(app: &Shared, wanted: &Wanted, who: Who) -> Result<Outcome> {
    if let Some(reason) = why_not(wanted) {
        return Ok(Outcome::Nothing(reason));
    }
    // The same rules whoever asks: only what is surely the right book is taken.
    let search = super::for_book(app, wanted, Who::Nobody).await?;
    let Some(best) = choose::best(wanted, &search.candidates) else {
        let problems = if search.problems.is_empty() {
            String::new()
        } else {
            format!(" {}", search.problems.join(" "))
        };
        return Ok(Outcome::Nothing(match search.candidates.len() {
            0 => format!("No release was found.{problems}"),
            _ if !wanted.files.is_empty() => format!("No better copy was found.{problems}"),
            count => format!(
                "{}, but none is surely this book in a quality you allow. \"Choose a release\" shows them.{problems}",
                crate::text::count(count, "release was found", "releases were found")
            ),
        }));
    };
    if choose::client(&clients::all(&app.db).await?, best.release.kind).is_none()
        && best.release.kind != super::release::Kind::Direct
    {
        return Err(Error::bad("No program is set up that could download it."));
    }
    let title = best.release.title.clone();
    let order = Order {
        release: best.release.clone(),
        book: wanted.id,
        points: best.score.points,
        who,
        errand: Errand::default(),
    };
    downloads::send(app, order).await?;
    Ok(Outcome::Sent { title })
}

/// For the button of a book. The search counts like one of the sweep.
pub async fn now(app: &Shared, book: i64) -> Result<Outcome> {
    let wanted = wanted::load(&app.db, book).await?;
    let outcome = one(app, &wanted, Who::Person).await?;
    mark(app, book).await?;
    app.changed();
    Ok(outcome)
}

pub async fn after_failure(app: &Shared, book: i64) -> Result<()> {
    let wanted = wanted::load(&app.db, book).await?;
    if wanted.monitored {
        let outcome = one(app, &wanted, Who::Nobody).await?;
        tracing::info!(
            "{}, after a download failed: {}",
            wanted.title,
            outcome.text()
        );
        mark(app, book).await?;
    }
    Ok(())
}

/// Several books that somebody chose, one after the other.
pub fn several(app: &Shared, books: Vec<i64>) {
    let app = app.clone();
    tokio::spawn(async move {
        let delay = Settings::load(&app.db).await.map_or(5, |settings| {
            settings.automatic_search_book_delay_seconds.clamp(1, 300)
        });
        for (place, book) in books.into_iter().enumerate() {
            if place > 0 {
                tokio::time::sleep(Duration::from_secs(u64::try_from(delay).unwrap_or(5))).await;
            }
            match now(&app, book).await {
                Ok(outcome) => tracing::info!("Book {book}: {}", outcome.text()),
                Err(error) => tracing::warn!("Book {book}: {}", error.message()),
            }
        }
    });
}
