//! Two folders that Listenarr keeps an eye on: one for books that it could not get itself, and one where any book can
//! be dropped. Both are chosen in the settings. As in `listenarr.infrastructure/Downloads/WatchedFolder`.

mod clean;
pub mod folder;
pub mod matcher;
pub mod names;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use self::{folder::BookFolder, matcher::Answer, names::Reading};
use crate::{
    Shared, catalog,
    catalog::add::{Added, Metadata, Request, add},
    dates::Moment,
    downloads::{self, DIRECT, Download, Order, status},
    error::{Error, Result},
    library::{self, Book},
    search::{
        Who,
        release::{Kind, Release},
    },
    settings::Upgrades,
};

const AGAIN: Duration = Duration::from_secs(30 * 60);
const MOST_SENT_SHOWN: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Books that were missing and were fetched by hand.
    Failed,
    /// Any book at all.
    Drop,
}

impl Which {
    /// The name that both versions write into the download.
    pub fn source(self) -> &'static str {
        match self {
            Self::Failed => "Watched folder",
            Self::Drop => "Automatic import",
        }
    }

    /// Nothing may have changed for this long, so that all of it has arrived.
    fn settled(self) -> Duration {
        Duration::from_secs(if self == Self::Failed { 240 } else { 120 })
    }
}

/// What is said about one book in the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub name: String,
    pub message: String,
    /// Stands for the folder when somebody chooses its book.
    pub choose_id: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub checked_at: Option<Moment>,
    pub problem: Option<String>,
    pub items: Vec<Line>,
}

#[derive(Clone, Debug, Default)]
struct Outcome {
    message: String,
    is_sent: bool,
    can_choose: bool,
    guess: Option<Reading>,
    is_soon: bool,
}

impl Outcome {
    fn left(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }

    fn choose(message: impl Into<String>, guess: Option<Reading>) -> Self {
        Self {
            message: message.into(),
            can_choose: true,
            guess,
            ..Self::default()
        }
    }
}

struct Seen {
    signature: String,
    since: Instant,
    tried: Option<Instant>,
    outcome: Outcome,
}

#[derive(Default)]
struct Watch {
    seen: HashMap<PathBuf, Seen>,
    again: HashSet<String>,
    sent: Vec<Line>,
    report: Report,
    choices: HashMap<String, (String, String)>,
}

#[derive(Default)]
pub struct Watches {
    failed: Mutex<Watch>,
    dropped: Mutex<Watch>,
    /// For the tests, which do not wait.
    pub is_hurried: bool,
}

/// Stands for a path on a page.
pub fn id_of(path: &Path) -> String {
    Sha256::digest(path.to_string_lossy().as_bytes())[..8]
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

impl Watches {
    fn of(&self, which: Which) -> &Mutex<Watch> {
        if which == Which::Failed {
            &self.failed
        } else {
            &self.dropped
        }
    }

    pub fn report(&self, which: Which) -> Report {
        self.of(which).lock().unwrap().report.clone()
    }

    /// Says which book a folder is.
    pub fn choose(&self, id: &str, asin: &str, region: &str) -> Result<()> {
        let asin = catalog::asin(asin).ok_or_else(|| Error::bad("This is not an ASIN."))?;
        let mut watch = self.dropped.lock().unwrap();
        if !watch
            .report
            .items
            .iter()
            .any(|item| item.choose_id.as_deref() == Some(id))
        {
            return Err(Error::not_found(
                "This one is no longer waiting for a choice.",
            ));
        }
        watch
            .choices
            .insert(id.to_owned(), (asin, region.to_owned()));
        watch.again.insert(id.to_owned());
        Ok(())
    }
}

fn line(folder: &BookFolder, outcome: &Outcome) -> Line {
    Line {
        name: folder.names.first().cloned().unwrap_or_default(),
        message: outcome.message.clone(),
        choose_id: outcome.can_choose.then(|| id_of(&folder.path)),
        title: outcome.guess.as_ref().map(|guess| guess.title.clone()),
        author: outcome.guess.as_ref().map(|guess| guess.author.clone()),
    }
}

impl Watch {
    fn add_sent(&mut self, item: Line) {
        self.sent.insert(0, item);
        self.sent.truncate(MOST_SENT_SHOWN);
    }

    fn show(&mut self, mut items: Vec<Line>, problem: Option<String>) {
        items.retain(|item| !self.sent.contains(item));
        items.extend(self.sent.iter().cloned());
        self.report = Report {
            checked_at: Some(Moment::now()),
            problem,
            items,
        };
    }
}

pub async fn run(app: &Shared, which: Which) -> Result<()> {
    let settings = Upgrades::load(app);
    let (root, deletes) = match which {
        Which::Failed => (
            settings.watched(),
            settings.delete_imported_from_watched_folder,
        ),
        Which::Drop => (
            settings.auto_import(),
            settings.delete_imported_from_auto_import_folder,
        ),
    };
    let watch = app.watches.of(which);
    let Some(root) = root else {
        *watch.lock().unwrap() = Watch::default();
        return Ok(());
    };
    let imported = clean::run(app, &root, which.source(), deletes).await?;
    {
        let mut watch = watch.lock().unwrap();
        for done in &imported {
            watch.sent.retain(|item| item.name != done.line.name);
            if done.is_deleted {
                watch.add_sent(done.line.clone());
            }
        }
    }
    let place = root.clone();
    let folders =
        match tokio::task::spawn_blocking(move || folder::find(&place, which == Which::Drop))
            .await?
        {
            Ok(folders) => folders,
            Err(_) => {
                watch.lock().unwrap().show(
                    Vec::new(),
                    Some("Listenarr could not open the folder. It will try again.".into()),
                );
                return Ok(());
            }
        };
    watch
        .lock()
        .unwrap()
        .seen
        .retain(|path, _| folders.iter().any(|folder| folder.path == *path));
    let settled = if app.watches.is_hurried {
        Duration::ZERO
    } else {
        which.settled()
    };
    let mut items: Vec<Line> = Vec::new();
    let mut books: Option<Vec<Book>> = None;
    for (place, folder) in folders.iter().enumerate() {
        if let Some(kept) = imported
            .iter()
            .find(|done| done.path == folder.path && !done.is_deleted)
        {
            items.push(kept.line.clone());
            continue;
        }
        {
            let mut watch = watch.lock().unwrap();
            let is_asked = watch.again.contains(&id_of(&folder.path));
            if watch
                .seen
                .get(&folder.path)
                .is_none_or(|seen| seen.signature != folder.signature)
            {
                let seen = Seen {
                    signature: folder.signature.clone(),
                    since: Instant::now(),
                    tried: None,
                    outcome: Outcome::default(),
                };
                watch.seen.insert(folder.path.clone(), seen);
            }
            let seen = &watch.seen[&folder.path];
            if seen.since.elapsed() < settled {
                items.push(line(
                    folder,
                    &Outcome::left("Waiting until all of it has arrived."),
                ));
                continue;
            }
            if !is_asked
                && (seen.outcome.is_sent || seen.tried.is_some_and(|tried| tried.elapsed() < AGAIN))
            {
                if !seen.outcome.is_sent {
                    items.push(line(folder, &seen.outcome));
                }
                continue;
            }
            watch.again.remove(&id_of(&folder.path));
            let waiting = folders[place..]
                .iter()
                .map(|next| line(next, &Outcome::left("Waiting for its turn.")));
            let shown = items.iter().cloned().chain(waiting).collect();
            watch.show(shown, None);
        }
        let result = match which {
            Which::Failed => failed(app, folder, &mut books).await,
            Which::Drop => dropped(app, &settings, folder, &mut books).await,
        };
        let outcome = result.unwrap_or_else(|error| {
            tracing::warn!(
                "\"{}\" could not be taken in: {}",
                folder.path.display(),
                error.message()
            );
            Outcome::left(format!(
                "{} Listenarr will try again in 30 minutes.",
                error.message()
            ))
        });
        let mut watch = watch.lock().unwrap();
        if let Some(seen) = watch.seen.get_mut(&folder.path) {
            seen.tried = (!outcome.is_soon).then(Instant::now);
            seen.outcome = outcome.clone();
        }
        if outcome.is_sent {
            watch.add_sent(line(folder, &outcome));
        } else {
            items.push(line(folder, &outcome));
        }
    }
    watch.lock().unwrap().show(items, None);
    app.changed();
    Ok(())
}

async fn failed(
    app: &Shared,
    folder: &BookFolder,
    books: &mut Option<Vec<Book>>,
) -> Result<Outcome> {
    if books.is_none() {
        *books = Some(matcher::missing(app).await?);
    }
    let (tags, _) = matcher::read_audio(&BookFolder {
        audio: folder.audio.iter().take(1).cloned().collect(),
        ..folder.clone()
    })
    .await;
    match matcher::in_library(folder, tags.as_ref(), books.as_deref().unwrap_or_default())[..] {
        [] => Ok(Outcome::left(
            "Does not match a monitored book that is missing, so it was left alone.",
        )),
        [book] => send(app, folder, book.id, book.title(), Which::Failed).await,
        [..] => Ok(Outcome::left(
            "Fits more than one missing book, so it was left alone. Import it by hand.",
        )),
    }
}

/// Another program still has a file open.
fn is_being_written(folder: &BookFolder) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Nobody else may write to it while it is open like this.
        const FILE_SHARE_READ: u32 = 1;
        folder.audio.iter().any(|file| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(file)
                .is_err()
        })
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        false
    }
}

async fn dropped(
    app: &Shared,
    settings: &Upgrades,
    folder: &BookFolder,
    books: &mut Option<Vec<Book>>,
) -> Result<Outcome> {
    if is_being_written(folder) {
        return Ok(Outcome {
            is_soon: true,
            ..Outcome::left("Waiting until another program has finished with these files.")
        });
    }
    let choice = app
        .watches
        .dropped
        .lock()
        .unwrap()
        .choices
        .remove(&id_of(&folder.path));
    if let Some((asin, region)) = choice {
        return match catalog::by_asin(app, &asin, &region).await? {
            Some((book, _)) => add_and_send(app, settings, folder, &book, books).await,
            None => Ok(Outcome::choose(
                "Audible has no details for the book you chose. Choose another one.",
                None,
            )),
        };
    }
    if books.is_none() {
        *books = Some(library::all(&app.db).await?);
    }
    let all = books.as_deref().unwrap_or_default();
    let (tags, seconds) = matcher::read_audio(folder).await;
    let guess = matcher::guesses(folder, tags.as_ref()).into_iter().next();
    let known = matcher::in_library(folder, tags.as_ref(), all);
    if let Some(first) = known.first() {
        let missing: Vec<&&Book> = known.iter().filter(|book| book.file_count == 0).collect();
        return match missing[..] {
            [] => Ok(Outcome::left(format!(
                "You already have {}, so it was left alone.",
                first.title()
            ))),
            [book] if matcher::has_length(seconds, book.runtime) => {
                send(app, folder, book.id, book.title(), Which::Drop).await
            }
            [book] => Ok(Outcome::choose(
                format!(
                    "Looks like {}, but its length is very different from these files. Some may be missing. Choose the book if it is right.",
                    book.title()
                ),
                guess,
            )),
            [..] => Ok(Outcome::choose(
                "Fits more than one book in your library. Choose the right one.",
                guess,
            )),
        };
    }
    if seconds.is_none() && folder.path.is_file() {
        return Ok(Outcome::choose(
            "Listenarr could not read how long this file is, so it may be only part of a book. Choose the book.",
            guess,
        ));
    }
    match matcher::at_audible(app, folder, tags.as_ref(), seconds).await? {
        Answer::Book(book) => add_and_send(app, settings, folder, &book, books).await,
        Answer::Unsure(text) | Answer::Later(text) => Ok(Outcome::choose(text, guess)),
    }
}

async fn add_and_send(
    app: &Shared,
    settings: &Upgrades,
    folder: &BookFolder,
    book: &catalog::Book,
    books: &mut Option<Vec<Book>>,
) -> Result<Outcome> {
    let request = Request {
        metadata: Metadata::from(book),
        monitored: false,
        destination_root: Some(settings.auto_import_library.clone())
            .filter(|root| !root.trim().is_empty()),
        source: "AutoImport",
        message: Some(format!(
            "Audiobook '{}' added from the automatic import folder",
            book.title
        )),
        ..Request::default()
    };
    let id = match add(app, &request).await {
        Ok(Added::New(id)) => id,
        Ok(Added::Known(id)) => {
            if library::details(&app.db, id)
                .await?
                .is_some_and(|known| !known.files.is_empty())
            {
                return Ok(Outcome::left(format!(
                    "You already have {}, so it was left alone.",
                    book.title
                )));
            }
            id
        }
        Err(error) => {
            return Ok(Outcome::choose(
                format!("{} could not be added. {}", book.title, error.message()),
                None,
            ));
        }
    };
    // The next one is compared with this one too.
    *books = None;
    send(app, folder, id, &book.title, Which::Drop).await
}

/// Hands a folder to the import, as a download that has finished.
async fn send(
    app: &Shared,
    folder: &BookFolder,
    book: i64,
    title: &str,
    which: Which,
) -> Result<Outcome> {
    let path = folder.path.to_string_lossy().into_owned();
    let earlier = sqlx::query("SELECT * FROM Downloads WHERE AudiobookId = ?")
        .bind(book)
        .fetch_all(&app.db)
        .await?;
    let is_busy = earlier.iter().map(Download::read).any(|download| {
        matches!(download.status, 0..=3 | 5 | 6 | 8 | 9)
            || download.status != status::MOVED
                && download.path.to_lowercase() == path.to_lowercase()
    });
    if is_busy {
        return Ok(Outcome::left(format!(
            "{title} already has a download in Activity, so it was left alone for now."
        )));
    }
    let release = Release {
        id: id_of(&folder.path),
        title: folder.names.first().cloned().unwrap_or_default(),
        size: i64::try_from(folder.size)?,
        kind: Kind::Direct,
        indexer_name: which.source().to_owned(),
        ..Release::default()
    };
    let order = Order {
        release,
        book,
        points: 0,
        who: Who::Nobody,
        errand: crate::abook::Errand::default(),
    };
    let mut download = downloads::insert(app, &order, DIRECT, &path, None).await?;
    download.status = status::COMPLETED;
    download.progress = 100.0;
    download.done = download.size;
    download.completed = Some(crate::dates::now());
    download
        .save(&mut *app.db.acquire().await?, status::QUEUED)
        .await?;
    app.imports.notify_one();
    app.changed();
    Ok(Outcome {
        is_sent: true,
        ..Outcome::left(format!("Sent for import as {title}."))
    })
}
