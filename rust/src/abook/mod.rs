//! abook.link, a forum with audiobooks on Usenet. A book there is looked up, unlocked, and then found on Usenet.
//!
//! The site is easily upset, so everything here is slow on purpose: see `budget` and `schedule`.

pub mod budget;
pub mod client;
pub mod finder;
pub mod lists;
pub mod lookup;
pub mod nzb;
pub mod nzbking;
pub mod schedule;

use std::{sync::LazyLock, time::Duration};

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use self::{
    budget::{Budget, Usage},
    client::Entry,
    lists::{First, List, NotFound},
    nzbking::NzbKing,
    schedule::{Outcome, Schedule, between},
};
use crate::{
    App, Shared,
    config::Config,
    dates::{self, Moment},
    downloads::Refused,
    error::Result,
    indexers::Indexer,
    search::{
        Problem,
        release::{Kind as Way, Release},
    },
    secrets::Secrets,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    KeyRefused,
    TooManyRequests,
    UnlockLimit,
    ReleaseGone,
    Unreachable,
    /// Not even asked, because of the limits that Listenarr has for itself.
    HeldBack,
}

/// Why abook.link did not give what was asked for.
#[derive(Clone, Debug)]
pub struct Trouble {
    pub kind: Kind,
    pub text: String,
    pub wait: Option<Duration>,
}

impl Trouble {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            wait: None,
        }
    }
}

/// The addresses, which only the tests change.
pub struct Sites {
    pub abook: String,
    pub nzb_index: String,
    pub binsearch: String,
    pub nzbking: String,
    pub nzbking_feed: String,
}

impl Default for Sites {
    fn default() -> Self {
        Self {
            abook: "https://abook.link".into(),
            nzb_index: "https://nzbindex.com".into(),
            binsearch: "https://binsearch.info".into(),
            nzbking: "https://nzbking.com".into(),
            nzbking_feed: "https://www.nzbking.com".into(),
        }
    }
}

pub struct Abook {
    pub sites: Sites,
    pub budget: Budget,
    pub schedule: Schedule,
    pub first: List<First>,
    pub not_found: List<NotFound>,
    pub nzbking: NzbKing,
    /// Only for the tests.
    pub is_hurried: bool,
}

impl Abook {
    pub fn new(config: &Config) -> Self {
        let secrets = || Secrets::new(config.in_config("dataprotection-keys"));
        Self {
            sites: Sites::default(),
            budget: Budget::new(config.in_config("abook-link.json")),
            schedule: Schedule::default(),
            first: List::new(config.in_config("abook-link-first.json"), None),
            not_found: List::new(
                config.in_config("abook-link-not-found.dat"),
                Some(secrets()),
            ),
            nzbking: NzbKing::new(config.in_config("nzbking.dat"), secrets()),
            is_hurried: false,
        }
    }
}

/// How a book is fetched.
#[derive(Clone, Copy, Debug, Default)]
pub struct Errand {
    /// Nobody is waiting, so the pauses are long.
    pub is_automatic: bool,
    pub nzbking_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    SearchAgain,
    OpenPage,
    Unlock,
    LookForFiles,
    DownloadFiles,
}

/// Waits about as long as a person takes, and never twice the same.
pub async fn pause(app: &App, errand: Errand, step: Step) {
    let (shortest, longest) = match step {
        _ if !errand.is_automatic => (4, 12),
        Step::Unlock => (45, 240),
        Step::DownloadFiles => (30, 150),
        _ => (20, 90),
    };
    if !app.abook.is_hurried {
        tokio::time::sleep(between(
            Duration::from_secs(shortest),
            Duration::from_secs(longest),
        ))
        .await;
    }
}

/// After a problem that would get worse by going on. Only a person turns it on again.
pub async fn turn_off(app: &App, reason: &str) {
    tracing::error!("{reason}");
    let now = dates::now();
    let result = sqlx::query(
        "UPDATE Indexers SET IsEnabled = 0, LastTestedAt = ?, LastTestSuccessful = 0, LastTestError = ?, UpdatedAt = ?
         WHERE IsEnabled AND Implementation = 'AbookLink'",
    )
    .bind(&now)
    .bind(reason)
    .bind(&now)
    .execute(&app.db)
    .await;
    if let Err(error) = result {
        // Without the database nothing can be unlocked either.
        tracing::error!("abook.link could not be turned off: {error}");
    }
    app.changed();
}

/// The number of a release, from the address of its page.
pub fn read_id(url: &str) -> Option<i64> {
    static PAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^https://abook\.link/d/([0-9]{1,12})(?:[^0-9]|$)").unwrap());
    PAGE.captures(url)?[1].parse().ok()
}

fn filled<'a>(texts: impl IntoIterator<Item = Option<&'a String>>) -> Option<String> {
    texts
        .into_iter()
        .flatten()
        .map(|text| text.trim())
        .find(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Without the year, and without the series that some put in front.
fn clean_title(title: &str) -> String {
    static YEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\s*\((?:19|20)[0-9]{2}(?:\s*[-/]\s*(?:19|20)[0-9]{2})?\)\s*$").unwrap()
    });
    static SERIES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^.+?\s#?[0-9]{1,3}(?:\.[0-9])?\s+-\s+(\S.*)$").unwrap());
    static CAST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[(\[]\s*full[- ]cast(?:\s+audio)?(?:\s+edition)?\s*[)\]]").unwrap()
    });
    let title = YEAR.replace(title.trim(), "").into_owned();
    let title = SERIES
        .captures(&title)
        .map_or(title.clone(), |found| found[1].to_owned());
    CAST.replace_all(&title, "(Full-Cast Edition)").into_owned()
}

/// "12:30:00" or "12 hrs 30 mins" in seconds.
fn seconds(text: &str) -> Option<f64> {
    static CLOCK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{1,3}):([0-9]{2})(?::([0-9]{2}))?$").unwrap());
    static HOURS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)([0-9]{1,3})\s*(?:h|hrs?|hours?)(?:[^a-z]|$)").unwrap());
    static MINUTES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)([0-9]{1,4})\s*(?:m|mins?|minutes?)(?:[^a-z]|$)").unwrap()
    });
    let number = |found: Option<regex::Match>| {
        found
            .and_then(|found| found.as_str().parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    if let Some(found) = CLOCK.captures(text.trim()) {
        return Some(
            number(found.get(1)) * 3600.0 + number(found.get(2)) * 60.0 + number(found.get(3)),
        );
    }
    let part = |regex: &Regex| number(regex.captures(text).and_then(|found| found.get(1)));
    Some(part(&HOURS) * 3600.0 + part(&MINUTES) * 60.0).filter(|seconds| *seconds > 0.0)
}

#[allow(clippy::cast_precision_loss)]
fn estimate(format: Option<&str>, size: i64, seconds: Option<f64>) -> Option<String> {
    let format = format?.to_uppercase();
    let codec = if format.contains("FLAC") {
        return Some("FLAC".to_owned());
    } else if format.contains("M4") || format.contains("AAC") {
        "AAC"
    } else if format.contains("MP3") {
        "MP3"
    } else {
        return None;
    };
    let seconds = seconds.filter(|seconds| *seconds >= 600.0 && size > 0)?;
    let kbps = size as f64 * 8.0 / 1000.0 / seconds;
    [320, 256, 224, 192, 160, 128, 112, 96, 80, 64, 48, 32]
        .into_iter()
        .find(|step| kbps <= 500.0 && kbps >= f64::from(*step) * 0.93)
        .map(|step| format!("{codec} {step}kbps"))
}

fn release(entry: &Entry, indexer: &Indexer) -> Option<Release> {
    static BETWEEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\s*(?:,|;|&|\band\b)\s*").unwrap());
    let id: i64 = entry.id.parse().ok().filter(|id| *id > 0)?;
    let subject = entry
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|subject| !subject.is_empty())?;
    let (book, details) = (
        entry.book.clone().unwrap_or_default(),
        entry.details.clone().unwrap_or_default(),
    );
    let format = filled([details.format.as_ref(), book.format.as_ref()]);
    let size = details.size_bytes.unwrap_or(0).max(0);
    let is_abridged = book
        .abridged
        .as_deref()
        .is_some_and(|text| text.eq_ignore_ascii_case("yes"));
    let note = if is_abridged && !subject.to_lowercase().contains("abridged") {
        " (Abridged)"
    } else {
        ""
    };
    let mut authors: Vec<String> = Vec::new();
    for name in BETWEEN
        .split(book.author.as_deref().unwrap_or_default())
        .map(str::trim)
        .filter(|name| name.chars().count() > 1)
    {
        if !authors.iter().any(|known| known.eq_ignore_ascii_case(name)) {
            authors.push(name.to_owned());
        }
    }
    let page = format!("https://abook.link/d/{id}");
    Some(Release {
        id: format!("abook-link-{id}"),
        title: format!("{subject}{note}"),
        name: Some(format!(
            "{}{note}",
            clean_title(&filled([book.title.as_ref()]).unwrap_or_else(|| subject.to_owned()))
        )),
        author: filled([book.author.as_ref()]),
        authors,
        narrator: filled([details.narrator.as_ref(), book.narrator.as_ref()]),
        size,
        published: entry.created_at.as_deref().and_then(dates::read),
        quality: estimate(
            format.as_deref(),
            size,
            filled([details.duration.as_ref(), book.duration.as_ref()])
                .as_deref()
                .and_then(seconds),
        ),
        format,
        kind: Way::Usenet,
        url: Some(page.clone()),
        page: Some(page),
        indexer: indexer.id,
        indexer_name: indexer.name.clone(),
        implementation: indexer.implementation.clone(),
        ..Release::default()
    })
}

/// Looks for a book, and once more without the words that are often written in another way.
pub async fn find(
    app: &App,
    errand: Errand,
    indexer: &Indexer,
    query: &str,
) -> std::result::Result<Vec<Entry>, Trouble> {
    let words: Vec<&str> = query.split_whitespace().collect();
    let found = client::find(app, indexer.api_key.as_deref(), &words.join(" ")).await?;
    if !found.is_empty() {
        return Ok(found);
    }
    let reliable: Vec<&str> = words
        .iter()
        .copied()
        .filter(|word| {
            word.chars()
                .filter(|letter| letter.is_alphanumeric())
                .count()
                > 2
                && !word.ends_with(['s', 'S'])
        })
        .collect();
    if reliable.len() == words.len() || !reliable.iter().any(|word| word.chars().count() > 3) {
        return Ok(found);
    }
    if errand.is_automatic {
        pause(app, errand, Step::SearchAgain).await;
    }
    client::find(app, indexer.api_key.as_deref(), &reliable.join(" ")).await
}

/// The size, length and narrator are only on the page of a release. Without them it is still a release.
pub async fn with_details(app: &App, errand: Errand, indexer: &Indexer, entry: &Entry) -> Entry {
    let Ok(id) = entry.id.parse() else {
        return entry.clone();
    };
    if errand.is_automatic {
        pause(app, errand, Step::OpenPage).await;
    }
    match client::details(app, indexer.api_key.as_deref(), id).await {
        Ok(page) => Entry {
            book: page.book.or_else(|| entry.book.clone()),
            details: page.details,
            ..entry.clone()
        },
        Err(trouble) => {
            tracing::warn!(
                "The details of a release on abook.link could not be read: {}",
                trouble.text
            );
            entry.clone()
        }
    }
}

/// For somebody who searches by hand.
pub async fn search(
    app: &App,
    indexer: &Indexer,
    query: &str,
) -> std::result::Result<Vec<Release>, Problem> {
    const MOST_DETAILS: usize = 2;
    if let Some(reason) = app.abook.budget.reason(Moment::now()) {
        return Err(Problem::new(reason));
    }
    let errand = Errand::default();
    let mut found = find(app, errand, indexer, query).await.map_err(|trouble| {
        let asks_for_rest = matches!(trouble.kind, Kind::TooManyRequests | Kind::UnlockLimit);
        Problem {
            text: trouble.text,
            rest: asks_for_rest.then_some(trouble.wait),
        }
    })?;
    let wanted: Vec<String> = query.split_whitespace().map(nzb::letters).collect();
    found.sort_by_key(|entry| {
        let subject = entry.subject.as_deref().unwrap_or_default();
        let letters = nzb::letters(subject);
        (
            std::cmp::Reverse(
                wanted
                    .iter()
                    .filter(|word| letters.contains(word.as_str()))
                    .count(),
            ),
            subject.len(),
        )
    });
    let mut releases = Vec::new();
    for (place, entry) in found.iter().enumerate() {
        let entry = if place < MOST_DETAILS {
            with_details(app, errand, indexer, entry).await
        } else {
            entry.clone()
        };
        releases.extend(release(&entry, indexer));
    }
    Ok(releases)
}

/// Unlocks a release and finds its files, as the text of an NZB file.
pub async fn fetch(
    app: &App,
    errand: Errand,
    wanted: &Release,
) -> std::result::Result<String, Refused> {
    let id = wanted.url.as_deref().and_then(read_id);
    let indexer = crate::indexers::one(&app.db, wanted.indexer)
        .await
        .ok()
        .filter(|indexer| indexer.is("AbookLink"));
    let (Some(id), Some(indexer)) = (id, indexer) else {
        return Err(Refused::later(
            "This release no longer belongs to an abook.link indexer.",
        ));
    };
    if !indexer.is_enabled {
        return Err(Refused::later("abook.link is turned off in Listenarr."));
    }
    // An unlock is only used when the files can be looked for.
    if let Some(reason) = finder::reason_to_wait(app) {
        return Err(Refused::later(reason));
    }
    let (words, password) = unlock(app, &indexer, id).await?;
    pause(app, errand, Step::LookForFiles).await;
    let outcome = finder::find(app, errand, &words, wanted.size).await;
    if let Some(nzb) = outcome.nzb {
        app.abook.budget.files_looked_for(true, Moment::now());
        app.abook.not_found.forget(Some(id));
        let password = password
            .as_deref()
            .map(str::trim)
            .filter(|password| !password.is_empty());
        return Ok(
            password.map_or_else(|| nzb.text.clone(), |password| nzb.with_password(password))
        );
    }
    app.abook.not_found.add(NotFound {
        id,
        title: wanted.title.clone(),
        at: Moment::now(),
        search_string: words,
        searched_for: outcome.searched_for,
        password,
        report: outcome.report.clone(),
    });
    if let Some(sites) = outcome.unanswered {
        let reason = format!(
            "The release was unlocked, but {sites} could not be searched for its files. Try again later."
        );
        if let Some(stop) = app
            .abook
            .budget
            .files_cannot_be_found(&reason, Moment::now())
        {
            turn_off(app, &stop).await;
        }
        return Err(Refused::later(reason));
    }
    if let Some(stop) = app.abook.budget.files_looked_for(false, Moment::now()) {
        turn_off(app, &stop).await;
    }
    Err(Refused::gone(format!(
        "The files of this release were not found, or are no longer complete. {} Listenarr leaves it out of later searches for this book.",
        outcome.report
    )))
}

/// What the release is called on Usenet, and its password. One that was unlocked before is not unlocked again.
async fn unlock(
    app: &App,
    indexer: &Indexer,
    id: i64,
) -> std::result::Result<(String, Option<String>), Refused> {
    if let Some(known) = app
        .abook
        .not_found
        .current()
        .into_iter()
        .find(|item| item.id == id)
    {
        return Ok((known.search_string, known.password));
    }
    if let Some(reason) = app.abook.budget.reason(Moment::now()) {
        return Err(Refused::later(reason));
    }
    match client::unlock(app, indexer.api_key.as_deref(), id).await {
        Ok(unlocked) => {
            let words = unlocked
                .search_string
                .filter(|words| !words.trim().is_empty());
            words
                .map(|words| (words, unlocked.password))
                .ok_or_else(|| Refused::gone("abook.link gives no search string for this release."))
        }
        Err(trouble) if trouble.kind == Kind::ReleaseGone => {
            if let Some(stop) = app.abook.budget.files_looked_for(false, Moment::now()) {
                turn_off(app, &stop).await;
            }
            Err(Refused::gone(trouble.text))
        }
        Err(trouble) => Err(Refused::later(trouble.text)),
    }
}

pub async fn indexer(db: &SqlitePool) -> Result<Option<Indexer>> {
    let all = crate::indexers::all(db).await?;
    Ok(all.into_iter().find(|indexer| {
        indexer.is_enabled && indexer.enable_automatic_search && indexer.is("AbookLink")
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    next: Option<Moment>,
    first: usize,
    latest: Vec<Outcome>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    usage: Usage,
    plan: Plan,
    nzb_king: nzbking::Status,
    not_found: usize,
}

pub fn overview(app: &App) -> Overview {
    Overview {
        usage: app.abook.budget.usage(Moment::now()),
        plan: Plan {
            next: app.abook.schedule.next(),
            first: app.abook.first.items().len(),
            latest: app.abook.schedule.latest(),
        },
        nzb_king: app.abook.nzbking.status(),
        not_found: app.abook.not_found.current().len(),
    }
}

pub async fn show(State(app): State<Shared>) -> Json<Overview> {
    Json(overview(&app))
}

pub async fn save_account(
    State(app): State<Shared>,
    Json(account): Json<nzbking::Account>,
) -> Json<Overview> {
    app.abook.nzbking.save(&account);
    Json(overview(&app))
}

pub async fn test_account(State(app): State<Shared>) -> Json<Value> {
    let problem = nzbking::find_problem(&app).await;
    Json(json!({
        "success": problem.is_none(),
        "message": problem.unwrap_or_else(|| "NZBKing works. Listenarr can search it and sign in.".into()),
    }))
}

pub async fn not_found(State(app): State<Shared>) -> Json<Vec<NotFound>> {
    Json(app.abook.not_found.current())
}

#[derive(Deserialize)]
pub struct Forget {
    id: Option<i64>,
}

pub async fn forget(State(app): State<Shared>, Query(which): Query<Forget>) -> StatusCode {
    app.abook.not_found.forget(which.id);
    StatusCode::NO_CONTENT
}

pub async fn put_first(State(app): State<Shared>, Json(books): Json<Vec<First>>) -> Json<Overview> {
    app.abook.first.replace(books);
    Json(overview(&app))
}

pub async fn get_one_now(State(app): State<Shared>) -> (StatusCode, Json<Overview>) {
    app.abook.schedule.ask_now();
    (StatusCode::ACCEPTED, Json(overview(&app)))
}

#[cfg(test)]
mod tests;
