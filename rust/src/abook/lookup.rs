//! Looking up one book after the other, at the times that `schedule` chooses.

use time::UtcOffset;

use super::{
    Errand, Kind, Step, client::Entry, find, finder, lists::First, pause, release, with_details,
};
use crate::{
    Shared,
    clients::{self, Client},
    dates::Moment,
    db::get,
    downloads::{self, Order, Refused},
    error::{Error, Result},
    indexers::Indexer,
    matching,
    search::{
        self, Who, choose,
        release::{Kind as Way, Release},
        wanted::{self, Wanted},
    },
};

/// Something is still going on with these, or somebody has to decide about them.
const UNFINISHED: &str = "0, 1, 2, 3, 5, 6, 8, 9";
const MOST_PAGES: usize = 2;

pub fn here() -> UtcOffset {
    UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC)
}

/// Runs every minute. Most of the time it is not yet time.
pub async fn run(app: &Shared) -> Result<()> {
    let Some(indexer) = super::indexer(&app.db).await?.filter(|indexer| {
        indexer
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
    }) else {
        app.abook.schedule.stop();
        return Ok(());
    };
    if !app.abook.schedule.is_due(Moment::now(), here())
        || !app.abook.budget.has_room_for_a_book(Moment::now())
        || finder::reason_to_wait(app).is_some()
    {
        return Ok(());
    }
    let Some((book, first)) = next_book(app).await? else {
        return Ok(());
    };
    fetch(app, &indexer, book, first).await;
    Ok(())
}

/// The next of the list, or the newest book that no indexer has and that was not looked up for 30 days.
async fn next_book(app: &Shared) -> Result<Option<(i64, Option<First>)>> {
    let missing: Vec<(i64, bool, bool)> = sqlx::query(&format!(
        "SELECT Id, LastSearchTime IS NOT NULL AS IsSearched,
            EXISTS (SELECT 1 FROM Downloads WHERE AudiobookId = Audiobooks.Id AND Status IN ({UNFINISHED})) AS IsBusy
         FROM Audiobooks WHERE Monitored AND QualityProfileId IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM AudiobookFiles WHERE AudiobookId = Audiobooks.Id) ORDER BY Id DESC"
    ))
    .fetch_all(&app.db)
    .await?
    .iter()
    .map(|row| (get(row, "Id"), get(row, "IsSearched"), get(row, "IsBusy")))
    .collect();
    for first in app.abook.first.items() {
        match missing.iter().find(|(id, ..)| *id == first.audiobook_id) {
            None => app.abook.first.remove(&first),
            Some((id, _, false)) => return Ok(Some((*id, Some(first)))),
            Some(_) => {}
        }
    }
    let now = Moment::now();
    let next = missing.iter().find(|(id, is_searched, is_busy)| {
        *is_searched && !is_busy && !app.abook.budget.was_looked_up(*id, now)
    });
    Ok(next.map(|(id, ..)| (*id, None)))
}

async fn fetch(app: &Shared, indexer: &Indexer, book: i64, first: Option<First>) {
    let errand = Errand {
        is_automatic: true,
        nzbking_first: first.is_some(),
    };
    app.abook.budget.mark(book, true, Moment::now());
    let mut title = format!("Book {book}");
    let result = async {
        if let Some(first) = &first {
            // It failed before, and now it is asked for again.
            sqlx::query("DELETE FROM BlockedReleases WHERE AudiobookId = ? AND Title = ?")
                .bind(first.audiobook_id)
                .bind(&first.title)
                .execute(&app.db)
                .await
                .map_err(|error| Refused::later(Error::from(error).message()))?;
        }
        let wanted = wanted::load(&app.db, book)
            .await
            .map_err(|error| Refused::later(error.message()))?;
        title.clone_from(&wanted.title);
        look_up(app, errand, indexer, &wanted).await
    }
    .await;
    match result {
        Ok(text) => app.abook.schedule.report(&title, text),
        Err(refused) if refused.is_gone => app.abook.schedule.report(&title, refused.text),
        Err(refused) => {
            app.abook.budget.mark(book, false, Moment::now());
            if let Some(first) = &first {
                app.abook.first.move_to_end(first);
            }
            app.abook
                .schedule
                .report(&title, format!("Later. {}", refused.text));
            return;
        }
    }
    if let Some(first) = &first {
        app.abook.first.remove(first);
    }
}

async fn look_up(
    app: &Shared,
    errand: Errand,
    indexer: &Indexer,
    wanted: &Wanted,
) -> std::result::Result<String, Refused> {
    let query = matching::clean_query(&wanted.query());
    if query.is_empty() {
        return Ok("The book has no title to search for.".into());
    }
    let found: Vec<(Entry, Release)> = find(app, errand, indexer, &query)
        .await
        .map_err(|trouble| Refused {
            text: trouble.text,
            is_gone: trouble.kind == Kind::ReleaseGone,
        })?
        .into_iter()
        .filter_map(|entry| release(&entry, indexer).map(|release| (entry, release)))
        .collect();
    let later = |error: Error| Refused::later(error.message());
    let blocked = search::blocked(app, wanted.id).await.map_err(later)?;
    let indexers = search::by_id(app).await.map_err(later)?;
    let mut left = choose::usable(
        wanted,
        found.iter().map(|(_, release)| release.clone()).collect(),
        &blocked,
    );
    for _ in 0..MOST_PAGES {
        let all = choose::candidates(wanted, left.clone(), &indexers);
        let Some(likeliest) = choose::best(wanted, &all) else {
            break;
        };
        let id = likeliest.release.id.clone();
        left.retain(|release| release.id != id);
        let Some((entry, known)) = found.iter().find(|(_, release)| release.id == id) else {
            break;
        };
        // The page says more about it, and may show that it is not the one after all.
        let detailed = release(&with_details(app, errand, indexer, entry).await, indexer)
            .unwrap_or_else(|| known.clone());
        let all = choose::candidates(wanted, vec![detailed], &indexers);
        if let Some(best) = choose::best(wanted, &all) {
            return download(app, errand, wanted, best).await;
        }
    }
    Ok(match found.len() {
        0 => "Not on abook.link.".into(),
        count => format!(
            "abook.link has {}, but none that fits this book.",
            crate::text::count(count, "release", "releases")
        ),
    })
}

async fn download(
    app: &Shared,
    errand: Errand,
    wanted: &Wanted,
    best: &choose::Candidate,
) -> std::result::Result<String, Refused> {
    let clients: Vec<Client> = clients::all(&app.db)
        .await
        .map_err(|error| Refused::later(error.message()))?;
    let client = choose::client(&clients, Way::Usenet).ok_or_else(|| {
        Refused::later("Books from abook.link need SABnzbd or NZBGet, and neither is set up.")
    })?;
    // An unlock is not used while nothing could download the book.
    clients::work::test(client).await.map_err(|error| {
        Refused::later(format!(
            "{} does not answer: {}",
            client.name,
            error.message()
        ))
    })?;
    pause(app, errand, Step::Unlock).await;
    let order = Order {
        release: best.release.clone(),
        book: wanted.id,
        points: best.score.points,
        who: Who::Nobody,
        errand,
    };
    downloads::send(app, order).await?;
    Ok(format!("Sent to {}.", client.name))
}
