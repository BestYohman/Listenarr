//! Searching the indexers, and choosing what to download.

pub mod archive;
pub mod automatic;
pub mod choose;
pub mod mam;
pub mod release;
pub mod score;
pub mod torznab;
pub mod wanted;
pub mod words;

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use futures_util::future::join_all;

use self::{choose::Candidate, release::Release, wanted::Wanted};
use crate::{
    App, abook,
    db::get,
    error::{Error, Result},
    indexers::{self, Indexer},
    matching,
    settings::Settings,
};

/// What is wrong with an indexer.
#[derive(Clone, Debug)]
pub struct Problem {
    pub text: String,
    /// It asks to be left alone, for this long if it says so.
    pub rest: Option<Option<Duration>>,
}

impl Problem {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            rest: None,
        }
    }
}

/// Indexers that asked to be left alone: until when, and how long that was. Each time it takes twice as long.
#[derive(Default)]
pub struct Rests(Mutex<HashMap<i64, (Instant, Duration)>>);

impl Rests {
    const FIRST: Duration = Duration::from_secs(15 * 60);
    const LONGEST: Duration = Duration::from_secs(3 * 3600);

    fn left(&self, indexer: i64) -> Option<Duration> {
        let rests = self.0.lock().unwrap();
        rests
            .get(&indexer)?
            .0
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
    }

    fn rest(&self, indexer: i64, asked: Option<Duration>) -> Duration {
        let mut rests = self.0.lock().unwrap();
        let grown = rests
            .get(&indexer)
            .map_or(Self::FIRST, |(_, last)| (*last * 2).min(Self::LONGEST));
        let length = grown.max(
            asked
                .unwrap_or_default()
                .min(Duration::from_secs(24 * 3600)),
        );
        rests.insert(indexer, (Instant::now() + length, length));
        length
    }

    /// The ones that rest now, by their names.
    pub fn all(&self, indexers: &[Indexer]) -> Vec<(String, Duration)> {
        indexers
            .iter()
            .filter_map(|indexer| Some((indexer.name.clone(), self.left(indexer.id)?)))
            .collect()
    }

    fn answered(&self, indexer: i64) {
        self.0.lock().unwrap().remove(&indexer);
    }
}

pub fn in_words(time: Duration) -> String {
    let minutes = time.as_secs().div_ceil(60);
    match minutes {
        0 | 1 => "in a minute".to_owned(),
        2..120 => format!("in {minutes} minutes"),
        _ => format!("in {} hours", minutes.div_ceil(60)),
    }
}

/// Releases that were shown, by a number that stands for them on the page. Their addresses can have keys in them.
#[derive(Default)]
pub struct Shown(Mutex<Vec<(String, Instant, Release)>>);

impl Shown {
    pub fn keep(&self, releases: impl IntoIterator<Item = Release>) -> Vec<String> {
        let mut shown = self.0.lock().unwrap();
        shown.retain(|(_, at, _)| at.elapsed() < Duration::from_secs(3600));
        let more = shown.len().saturating_sub(3000);
        shown.drain(..more);
        releases
            .into_iter()
            .map(|release| {
                let id = crate::settings::new_id();
                shown.push((id.clone(), Instant::now(), release));
                id
            })
            .collect()
    }

    pub fn get(&self, id: &str) -> Result<Release> {
        let shown = self.0.lock().unwrap();
        let found = shown.iter().find(|(known, ..)| known == id);
        found
            .map(|(.., release)| release.clone())
            .ok_or_else(|| Error::bad("This list is too old. Search again."))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// Nobody is waiting for the answer.
    Nobody,
    Person,
}

#[derive(Debug, Default)]
pub struct Found {
    pub releases: Vec<Release>,
    pub problems: Vec<String>,
}

pub async fn test(app: &App, indexer: &Indexer) -> Result<String> {
    let result = match indexer.implementation.as_str() {
        "MyAnonamouse" => mam::search(app, indexer, "test", 5)
            .await
            .map(|_| "It works.".to_owned()),
        "InternetArchive" => archive::test(indexer).await,
        "AbookLink" => match abook::client::find_problem(app, indexer.api_key.as_deref()).await {
            Some(problem) => Err(Problem::new(problem)),
            None => Ok("It works. Listenarr can look books up and unlock them.".to_owned()),
        },
        "Newznab" | "Torznab" => torznab::test(indexer).await,
        other => Err(Problem::new(format!(
            "Listenarr does not know how to search \"{other}\"."
        ))),
    };
    result.map_err(|problem| Error::bad(problem.text))
}

async fn search_one(
    app: &App,
    indexer: &Indexer,
    query: &str,
    settings: &Settings,
) -> std::result::Result<Vec<Release>, Problem> {
    if let Some(left) = app.rests.left(indexer.id) {
        return Err(Problem::new(format!(
            "It asked Listenarr to slow down. It is searched again {}.",
            in_words(left)
        )));
    }
    let result = match indexer.implementation.as_str() {
        "Newznab" | "Torznab" => torznab::search(indexer, query).await,
        "MyAnonamouse" => mam::search(app, indexer, query, 100).await,
        "InternetArchive" => archive::search(indexer, query, settings.extract_archives).await,
        "AbookLink" => abook::search(app, indexer, query).await,
        other => Err(Problem::new(format!(
            "Listenarr does not know how to search \"{other}\"."
        ))),
    };
    match &result {
        Ok(_) => app.rests.answered(indexer.id),
        Err(Problem {
            text,
            rest: Some(asked),
        }) => {
            let length = app.rests.rest(indexer.id, *asked);
            return Err(Problem::new(format!(
                "{text} It is searched again {}.",
                in_words(length)
            )));
        }
        Err(_) => {}
    }
    result
}

/// Asks every indexer at the same time. One that fails does not stop the others.
pub async fn everywhere(app: &App, query: &str, who: Who) -> Result<Found> {
    let query = matching::clean_query(query);
    if query.is_empty() {
        return Err(Error::bad("This book has no title to search for."));
    }
    let settings = Settings::load(&app.db).await?;
    let indexers: Vec<Indexer> = indexers::all(&app.db)
        .await?
        .into_iter()
        .filter(|indexer| indexer.is_enabled)
        .filter(|indexer| match who {
            Who::Person => indexer.enable_interactive_search,
            // abook.link has limits of its own, so it is searched apart from the others.
            Who::Nobody => indexer.enable_automatic_search && !indexer.is("AbookLink"),
        })
        .collect();
    if indexers.is_empty() {
        return if who == Who::Person {
            Err(Error::bad(
                "No indexer is set up for searching. Add one in Settings.",
            ))
        } else {
            Ok(Found::default())
        };
    }
    let answers = join_all(
        indexers
            .iter()
            .map(|indexer| search_one(app, indexer, &query, &settings)),
    )
    .await;
    let mut found = Found::default();
    for (indexer, answer) in indexers.iter().zip(answers) {
        match answer {
            Ok(releases) => found.releases.extend(releases),
            Err(problem) => {
                tracing::warn!("{}: {}", indexer.name, problem.text);
                found
                    .problems
                    .push(format!("{}: {}", indexer.name, problem.text));
            }
        }
    }
    if who == Who::Nobody && found.problems.len() == indexers.len() {
        return Err(Error::bad(format!(
            "No indexer could be searched. {}",
            found.problems.join(" ")
        )));
    }
    found
        .releases
        .sort_by_key(|release| std::cmp::Reverse((release.seeders, release.published)));
    Ok(found)
}

pub async fn blocked(app: &App, book: i64) -> Result<HashSet<String>> {
    let rows = sqlx::query("SELECT ReleaseIdentifier FROM BlockedReleases WHERE AudiobookId = ?")
        .bind(book)
        .fetch_all(&app.db)
        .await?;
    Ok(rows
        .iter()
        .map(|row| get::<String>(row, "ReleaseIdentifier").to_lowercase())
        .collect())
}

pub async fn by_id(app: &App) -> Result<HashMap<i64, Indexer>> {
    Ok(indexers::all(&app.db)
        .await?
        .into_iter()
        .map(|indexer| (indexer.id, indexer))
        .collect())
}

pub struct Search {
    pub query: String,
    pub candidates: Vec<Candidate>,
    pub problems: Vec<String>,
}

/// Searches for a book, and once more with only its title when nothing fits.
pub async fn for_book(app: &App, wanted: &Wanted, who: Who) -> Result<Search> {
    let query = wanted.query();
    let blocked = blocked(app, wanted.id).await?;
    let indexers = by_id(app).await?;
    let mut found = everywhere(app, &query, who).await?;
    let title = wanted.query_title_only();
    let fits = |releases: &[Release]| {
        let usable = choose::usable(wanted, releases.to_vec(), &blocked);
        choose::candidates(wanted, usable, &indexers)
            .iter()
            .any(|candidate| candidate.verdict.is_right())
    };
    if !title.is_empty() && title.to_lowercase() != query.to_lowercase() && !fits(&found.releases) {
        // The first answers count, whatever happens to the second question.
        if let Ok(more) = everywhere(app, &title, who).await {
            let known: HashSet<_> = found
                .releases
                .iter()
                .map(|release| (release.indexer, release.id.clone(), release.size))
                .collect();
            found
                .releases
                .extend(more.releases.into_iter().filter(|release| {
                    !known.contains(&(release.indexer, release.id.clone(), release.size))
                }));
            for problem in more.problems {
                if !found.problems.contains(&problem) {
                    found.problems.push(problem);
                }
            }
        }
    }
    let releases = match who {
        Who::Nobody => choose::usable(wanted, found.releases, &blocked),
        Who::Person => found.releases,
    };
    Ok(Search {
        query,
        candidates: choose::candidates(wanted, releases, &indexers),
        problems: found.problems,
    })
}
