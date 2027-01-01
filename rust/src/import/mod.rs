//! Bringing finished downloads into the library.

pub mod archive;
pub mod audio;
pub mod compare;
pub mod journal;
pub mod order;
pub mod recycle;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Value, json};

pub use self::audio::is_audio;
use self::{
    audio::Media,
    compare::{Doubt, Known},
    journal::{Journal, New, Old},
};
use crate::{
    Shared, blocklist,
    clients::{self, Client, work},
    dates,
    db::get,
    downloads::{self, Download, status, with_status, write},
    error::{Error, Result},
    files, folders,
    history::{self, Event},
    library::{self, Details, File},
    mappings, naming, notify, paths, profiles,
    quality::Profile,
    settings::{Settings, new_id},
};

/// Files that are only of use while downloading.
const LEFTOVERS: [&str; 24] = [
    "par2", "nzb", "sfv", "srr", "srs", "nfo", "txt", "url", "log", "md5", "m3u", "cue", "opf",
    "jpg", "jpeg", "png", "webp", "json", "xml", "html", "db", "ini", "torrent", "part",
];
/// Never put into the library.
const JUNK: [&str; 20] = [
    "par2", "nzb", "sfv", "srr", "srs", "url", "log", "md5", "torrent", "part", "exe", "bat",
    "cmd", "scr", "lnk", "js", "vbs", "msi", "db", "ini",
];

pub fn is_leftover(path: &Path) -> bool {
    LEFTOVERS.contains(&paths::extension(path).as_str())
}

/// Why a download did not get into the library.
#[derive(Debug)]
enum Stop {
    /// Somebody has to do something about it.
    Blocked(String),
    /// The drive is not there, or something else that will pass. It does not count as a try.
    Wait(String),
    /// It may work the next time.
    Again(String),
    /// The copy that is there is as good.
    NotBetter(String),
    /// Somebody has to say whether it may take the place of the copy that is there.
    Question { text: String, is_bad: bool },
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Again(error.message().to_owned())
    }
}

/// Goes through everything that is finished, one after the other.
pub async fn run(app: &Shared) -> Result<()> {
    for download in with_status(
        &app.db,
        &[
            status::COMPLETED,
            status::IMPORT_PENDING,
            status::PROCESSING,
            status::READY,
        ],
    )
    .await?
    {
        let is_due = download
            .fact("NextImportAt")
            .and_then(|at| dates::read(&at))
            .is_none_or(|at| at <= time::OffsetDateTime::now_utc());
        if is_due {
            if let Err(error) = import(app, download).await {
                tracing::error!("An import could not be carried out: {}", error.message());
            }
            app.changed();
        }
    }
    Ok(())
}

async fn import(app: &Shared, mut download: Download) -> Result<()> {
    let was = download.status;
    download.status = status::IMPORT_PENDING;
    download.attempts += 1;
    download.facts.remove("NextImportAt");
    if !download.save(&mut *app.db.acquire().await?, was).await? {
        return Ok(());
    }
    tracing::info!("Importing \"{}\"", download.title);
    let result = {
        let _turn = app.files_turn.lock().await;
        if journal::is_open(app, &download.id) {
            journal::recover(app).await?;
        }
        if journal::is_open(app, &download.id) {
            Err(Stop::Wait(
                "The files of an interrupted import are still on their way back.".into(),
            ))
        } else {
            carry_out(app, &mut download).await
        }
    };
    match result {
        Ok(()) => Ok(()),
        Err(stop) => stopped(app, download, stop).await,
    }
}

async fn stopped(app: &Shared, mut download: Download, stop: Stop) -> Result<()> {
    let settings = Settings::load(&app.db).await?;
    let most = settings.missing_source_max_retries.clamp(1, 50);
    let first = u64::try_from(settings.missing_source_retry_initial_delay_seconds)
        .unwrap_or(30)
        .clamp(5, 3600);
    let was = status::IMPORT_PENDING;
    let again = |download: &mut Download, wait: Duration| {
        download.set(
            "NextImportAt",
            crate::json::utc_date(&dates::from_now(wait)),
        )
    };
    let (stop, text) = match stop {
        Stop::Again(text) if download.attempts >= most => (Stop::Blocked(text.clone()), text),
        Stop::Again(text) | Stop::Wait(text) | Stop::Blocked(text) | Stop::NotBetter(text)
            if text.is_empty() =>
        {
            (Stop::Blocked(text), "It could not be imported.".to_owned())
        }
        Stop::Again(text) => (Stop::Again(text.clone()), text),
        Stop::Wait(text) => (Stop::Wait(text.clone()), text),
        Stop::Blocked(text) => (Stop::Blocked(text.clone()), text),
        Stop::NotBetter(text) => (Stop::NotBetter(text.clone()), text),
        Stop::Question { text, is_bad } => (
            Stop::Question {
                text: text.clone(),
                is_bad,
            },
            text,
        ),
    };
    tracing::warn!("\"{}\" was not imported: {text}", download.title);
    let block = || async {
        if let (Some(book), Some(identity)) = (download.book, download.identity()) {
            blocklist::block(
                &app.db,
                book,
                &identity,
                &download.title,
                download.expected_size,
                &text,
            )
            .await?;
        }
        Ok::<_, Error>(())
    };
    match stop {
        Stop::Wait(_) => {
            download.attempts -= 1;
            download.problem = Some(text);
            again(&mut download, Duration::from_secs(300));
            download.save(&mut *app.db.acquire().await?, was).await?;
        }
        Stop::Again(_) => {
            let wait = first * 2u64.pow(u32::try_from(download.attempts - 1).unwrap_or(0).min(10));
            again(&mut download, Duration::from_secs(wait.min(6 * 3600)));
            download.problem = Some(text.clone());
            download.save(&mut *app.db.acquire().await?, was).await?;
            write(app, &download, "ImportRetry", "Retrying", Some(&text), None).await?;
        }
        Stop::NotBetter(_) => {
            block().await?;
            download.status = status::QUALITY_SKIPPED;
            download.block_messages.push(text.clone());
            download.save(&mut *app.db.acquire().await?, was).await?;
            write(
                app,
                &download,
                "QualitySkipped",
                "Skipped",
                Some(&text),
                None,
            )
            .await?;
        }
        Stop::Blocked(_) | Stop::Question { .. } => {
            if let Stop::Question { is_bad, .. } = stop {
                if is_bad {
                    block().await?;
                }
                let signature = signature(&own_files(app, download.book).await?);
                download.facts.remove("ReplacementApproved");
                download.set("ReplacementReview", signature);
            }
            download.status = status::IMPORT_BLOCKED;
            download.problem = None;
            download.block_reason = Some("Unable to import the download".into());
            download.block_messages.push(text.clone());
            download.save(&mut *app.db.acquire().await?, was).await?;
            write(app, &download, "ImportFailed", "Failed", Some(&text), None).await?;
            notify::tell(
                app,
                "Failed",
                downloads::news(
                    app,
                    download.book,
                    &download.title,
                    format!("It was not imported. {text}"),
                )
                .await?,
            );
        }
    }
    Ok(())
}

async fn own_files(app: &Shared, book: Option<i64>) -> Result<Vec<File>> {
    let Some(book) = book else {
        return Ok(Vec::new());
    };
    Ok(library::details(&app.db, book)
        .await?
        .map(|book| book.files)
        .unwrap_or_default())
}

/// Names a set of files, so that an approval is only good for exactly those.
fn signature(files: &[File]) -> String {
    let mut ids: Vec<i64> = files.iter().map(|file| file.id).collect();
    ids.sort_unstable();
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// The files of a download on this computer.
struct Source {
    /// The file or folder that holds all of them.
    content: PathBuf,
    files: Vec<PathBuf>,
    client: Option<Client>,
    /// They may be moved away.
    may_move: bool,
}

fn is_drive_gone(path: &Path) -> bool {
    let mut top = path.components();
    let root: PathBuf = top
        .by_ref()
        .take_while(|part| {
            matches!(
                part,
                std::path::Component::Prefix(_) | std::path::Component::RootDir
            )
        })
        .collect();
    root.as_os_str().is_empty() || !root.exists()
}

/// Every file in a folder, without following links.
pub fn walk(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let kind = std::fs::symlink_metadata(path)?;
    if kind.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut files = Vec::new();
    if kind.is_dir() {
        for entry in std::fs::read_dir(path)? {
            files.extend(walk(&entry?.path())?);
        }
    }
    Ok(files)
}

async fn find_source(app: &Shared, download: &Download) -> std::result::Result<Source, Stop> {
    let missing = |path: &Path| {
        if is_drive_gone(path) {
            Stop::Wait(format!(
                "The drive of \"{}\" cannot be reached.",
                path.display()
            ))
        } else {
            Stop::Again(format!("\"{}\" is not there.", path.display()))
        }
    };
    let walk_all = |path: PathBuf| async move {
        let there = path.clone();
        let files = tokio::task::spawn_blocking(move || walk(&there))
            .await
            .map_err(Error::from)?;
        files.map_err(|_| missing(&path)).map(|files| (path, files))
    };
    if download.is_direct() {
        let (content, files) = walk_all(PathBuf::from(&download.path)).await?;
        let is_own = content.starts_with(app.config.in_config("downloads"));
        return Ok(Source {
            content,
            files,
            client: None,
            may_move: is_own,
        });
    }
    let client = clients::one(&app.db, &download.client)
        .await?
        .ok_or_else(|| Stop::Blocked("Its download client is gone.".into()))?;
    let id = download.in_client().ok_or_else(|| {
        Stop::Blocked("Listenarr does not know which download of the client this is.".into())
    })?;
    let item = if client.is_enabled {
        work::one(&client, &id).await?
    } else {
        None
    };
    let Some(item) = item else {
        // It was taken out of the client, but its files may still be there.
        let known = download
            .fact("ClientContentPath")
            .ok_or_else(|| Stop::Blocked(format!("It is no longer in {}.", client.name)))?;
        let (content, files) = walk_all(PathBuf::from(known)).await?;
        return Ok(Source {
            content,
            files,
            client: None,
            may_move: false,
        });
    };
    if item.state != work::State::Completed {
        return Err(Stop::Again(format!(
            "{} is still working on it.",
            client.name
        )));
    }
    let content = item
        .content
        .ok_or_else(|| Stop::Again(format!("{} does not say where its files are.", client.name)))?;
    let content = mappings::here(&app.db, &client.id, &content).await?;
    let mut listed = Vec::new();
    for file in &item.files {
        listed.push(mappings::here(&app.db, &client.id, file).await?);
    }
    if listed.is_empty() {
        let (content, files) = walk_all(content).await?;
        return Ok(Source {
            content,
            files,
            client: Some(client),
            may_move: item.may_move,
        });
    }
    if let Some(gone) = listed.iter().find(|file| !file.is_file()) {
        return Err(missing(gone));
    }
    Ok(Source {
        content,
        files: listed,
        client: Some(client),
        may_move: item.may_move,
    })
}

fn known(book: &Details) -> Known {
    Known {
        #[allow(clippy::cast_precision_loss)]
        seconds: get::<Option<i64>>(&book.row, "Runtime")
            .filter(|minutes| *minutes > 0)
            .map(|minutes| minutes as f64 * 60.0),
        authors: book.words("Authors").unwrap_or_default(),
        narrators: book.words("Narrators").unwrap_or_default(),
    }
}

/// The words that the names of the files are made of.
pub fn names(book: &Details) -> naming::Names {
    let text = |column| book.text(column).unwrap_or_default();
    let main = book
        .series
        .iter()
        .find(|series| series.is_primary)
        .or_else(|| book.series.first());
    naming::Names {
        author: naming::first_author(&book.words("Authors").unwrap_or_default()),
        title: text("Title"),
        subtitle: text("Subtitle"),
        edition: text("Edition"),
        series: main
            .and_then(|series| series.name.clone())
            .unwrap_or_else(|| text("Series")),
        series_number: main.map_or_else(
            || text("SeriesNumber"),
            |series| series.number.clone().unwrap_or_default(),
        ),
        narrator: book.words("Narrators").unwrap_or_default().join(", "),
        publisher: text("Publisher"),
        language: text("Language"),
        asin: text("Asin"),
        year: text("PublishYear"),
        ..naming::Names::default()
    }
}

/// The folder of a book. It is worked out where the book does not have one yet.
pub async fn folder_of(app: &Shared, settings: &Settings, book: &Details) -> Result<PathBuf> {
    let roots = folders::all(&app.db).await?;
    let known = book
        .text("BasePath")
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from);
    let (root, folder) = match known {
        Some(folder) => (folders::of(&roots, &folder), folder),
        None => {
            let root = roots
                .iter()
                .find(|root| root.is_default)
                .or_else(|| roots.first());
            let root = root.ok_or_else(|| {
                Error::bad("There is no library folder yet. Add one in Settings, Root Folders.")
            })?;
            (
                Some(root),
                root.folder().join(naming::folder(settings, &names(book))),
            )
        }
    };
    let root = root.ok_or_else(|| {
        Error::conflict(format!(
            "\"{}\" is not in one of your library folders.",
            folder.display()
        ))
    })?;
    if !root.is_there() {
        return Err(Error::conflict(format!(
            "The library folder \"{}\" cannot be reached right now.",
            root.name
        )));
    }
    if paths::is_same(root.folder(), &folder) {
        return Err(Error::conflict(
            "The folder of the book is the library folder itself. Give the book a folder of its own.",
        ));
    }
    Ok(folder)
}

/// A place that nothing else has: the name itself, or one with a number.
fn free(path: PathBuf, taken: &mut HashSet<String>, leaving: &[PathBuf]) -> PathBuf {
    let key = |path: &Path| path.to_string_lossy().to_lowercase();
    let is_free = |path: &Path, taken: &HashSet<String>| {
        !taken.contains(&key(path))
            && (!path.exists() || leaving.iter().any(|old| paths::is_same(old, path)))
    };
    let mut chosen = path.clone();
    for number in 2.. {
        if is_free(&chosen, taken) {
            break;
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        chosen = path.with_file_name(format!("{stem} ({number}).{}", paths::extension(&path)));
    }
    taken.insert(key(&chosen));
    chosen
}

struct Planned {
    from: PathBuf,
    to: PathBuf,
    media: Option<Media>,
}

fn plan(
    settings: &Settings,
    book: &Details,
    folder: &Path,
    audio: &[order::Placed],
    media: Vec<Option<Media>>,
    leaving: &[PathBuf],
) -> Vec<Planned> {
    let mut taken = HashSet::new();
    let of = audio.len();
    audio
        .iter()
        .zip(media)
        .enumerate()
        .map(|(place, (placed, media))| {
            let mut names = names(book);
            names.disk = Some(placed.disc).filter(|disc| *disc > 0);
            names.chapter = Some(placed.chapter).filter(|chapter| *chapter > 0);
            let name = naming::file(
                settings,
                &names,
                &paths::extension(&placed.path),
                place + 1,
                of,
            );
            let to = free(
                naming::within_limits(folder.join(name)),
                &mut taken,
                leaving,
            );
            Planned {
                from: placed.path.clone(),
                to,
                media,
            }
        })
        .collect()
}

async fn carry_out(app: &Shared, download: &mut Download) -> std::result::Result<(), Stop> {
    let settings = Settings::load(&app.db).await?;
    let book_id = download
        .book
        .ok_or_else(|| Stop::Blocked("It belongs to no book.".into()))?;
    let book = library::details(&app.db, book_id)
        .await?
        .ok_or_else(|| Stop::Blocked("Its book is no longer in the library.".into()))?;
    write(
        app,
        download,
        "ImportStarted",
        "Requested",
        Some(&format!("Import attempt {} started", download.attempts)),
        None,
    )
    .await?;
    let source = find_source(app, download).await?;
    let ignored = crate::settings::extensions(&settings.import_blacklist_extensions);
    let is_ignored = |path: &Path| {
        ignored
            .iter()
            .any(|kind| kind.trim_start_matches('.') == paths::extension(path))
    };
    let mut files: Vec<PathBuf> = source
        .files
        .iter()
        .filter(|file| !is_ignored(file))
        .cloned()
        .collect();
    let unpacked = Unpacked(app.config.in_config("unpacked").join(&download.id));
    let mut is_unpacked = false;
    if settings.extract_archives || download.is_direct() {
        let (archives, others): (Vec<PathBuf>, Vec<PathBuf>) = files
            .into_iter()
            .partition(|file| archive::is_archive(file));
        files = others;
        if !archives.is_empty() && !files.iter().any(|file| is_audio(file)) {
            let _ = tokio::fs::remove_dir_all(&unpacked.0).await;
            for (place, archive) in archives.iter().enumerate() {
                archive::unpack(archive, &unpacked.0.join(place.to_string()))
                    .await
                    .map_err(|error| Stop::Blocked(error.message().to_owned()))?;
            }
            files.extend(
                walk(&unpacked.0)
                    .map_err(Error::from)?
                    .into_iter()
                    .filter(|file| !is_ignored(file)),
            );
            is_unpacked = true;
        }
    }
    let (audio, others): (Vec<PathBuf>, Vec<PathBuf>) =
        files.into_iter().partition(|file| is_audio(file));
    if audio.is_empty() {
        return Err(Stop::Blocked(format!(
            "There is no audiobook in \"{}\".",
            source.content.display()
        )));
    }
    let placed = order::place(audio);
    let media = audio::read_all(
        &placed
            .iter()
            .map(|placed| placed.path.clone())
            .collect::<Vec<_>>(),
    )
    .await;
    let old = check_old(app, download, &book, &media).await?;
    let folder = folder_of(app, &settings, &book).await?;
    let leaving: Vec<PathBuf> = old.iter().map(|file| file.path.clone()).collect();
    let planned = plan(&settings, &book, &folder, &placed, media, &leaving);
    let mark = new_id().replace('-', "");
    let mut journal = Journal {
        download: download.id.clone(),
        new: Vec::new(),
        old,
    };
    for (place, file) in planned.iter().enumerate() {
        journal.new.push(New {
            from: file.from.clone(),
            temporary: file
                .to
                .with_file_name(format!(".listenarr-upgrade-{mark}-{place}.part")),
            to: file.to.clone(),
            length: tokio::fs::metadata(&file.from)
                .await
                .map_err(Error::from)?
                .len(),
        });
    }
    for (place, old) in journal.old.iter_mut().enumerate() {
        old.temporary = old
            .path
            .with_file_name(format!(".listenarr-upgrade-{mark}-{place}.bak"));
        old.length = tokio::fs::metadata(&old.path)
            .await
            .map_err(|_| Stop::Again(format!("\"{}\" is not there.", old.path.display())))?
            .len();
        old.digest = journal::digest(&old.path).await?;
    }
    let wants_move = settings.completed_file_action.eq_ignore_ascii_case("move") && source.may_move;
    let wants_link = settings
        .completed_file_action
        .to_lowercase()
        .starts_with("hardlink")
        && !is_unpacked;
    // A download of Listenarr itself is deleted afterwards, so linking is moving.
    journal.carry_out(app, wants_link || wants_move).await?;
    if let Err(error) = commit(
        app, download, &book, &folder, &planned, &journal, wants_move,
    )
    .await
    {
        journal.undo().await?;
        journal.done(app);
        return Err(error.into());
    }
    journal.done(app);
    if journal.old.is_empty() {
        copy_companions(&folder, &source.content, &others, &unpacked.0).await;
    }
    after(app, download, &book, &source, wants_move).await?;
    Ok(())
}

/// A folder that is gone as soon as it is not needed any more.
struct Unpacked(PathBuf);

impl Drop for Unpacked {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// The files that make room, once it is sure that they may.
async fn check_old(
    app: &Shared,
    download: &Download,
    book: &Details,
    new: &[Option<Media>],
) -> std::result::Result<Vec<Old>, Stop> {
    let own: Vec<(&File, PathBuf)> = book
        .files
        .iter()
        .filter_map(|file| Some((file, PathBuf::from(file.path.as_deref()?))))
        .collect();
    if own.is_empty() {
        return Ok(Vec::new());
    }
    let profile: Profile = match get::<Option<i64>>(&book.row, "QualityProfileId") {
        Some(id) => profiles::all(&app.db)
            .await?
            .remove(&id)
            .unwrap_or_default(),
        None => Profile::default(),
    };
    let is_approved = download
        .fact("ReplacementApproved")
        .is_some_and(|approved| approved == signature(&book.files));
    if !is_approved && !profile.upgrades {
        return Err(Stop::Question {
            text: "You have this book already, and its quality profile does not want upgrades."
                .into(),
            is_bad: false,
        });
    }
    let paths: Vec<PathBuf> = own.iter().map(|(_, path)| path.clone()).collect();
    if let Some(gone) = paths.iter().find(|path| !path.is_file()) {
        return Err(if is_drive_gone(gone) {
            Stop::Wait(format!(
                "The drive of \"{}\" cannot be reached.",
                gone.display()
            ))
        } else {
            Stop::Again(format!(
                "\"{}\", which is to be replaced, is not there. Refresh the book.",
                gone.display()
            ))
        });
    }
    let old = audio::read_all(&paths).await;
    match compare::is_better(&old, new, &profile, is_approved, &known(book)) {
        Ok(true) => {}
        Ok(false) => {
            return Err(Stop::NotBetter(
                "The new copy is not better than the one that is there.".into(),
            ));
        }
        Err(Doubt::Retry(text)) => return Err(Stop::Again(text)),
        Err(Doubt::Hold(text)) => {
            return Err(Stop::Question {
                text,
                is_bad: false,
            });
        }
        Err(Doubt::Review(text)) => return Err(Stop::Question { text, is_bad: true }),
    }
    Ok(own
        .iter()
        .map(|(file, path)| Old {
            id: file.id,
            path: path.clone(),
            temporary: PathBuf::new(),
            length: 0,
            digest: String::new(),
        })
        .collect())
}

/// The new files take the place of the old ones in the database, all at once.
#[allow(clippy::too_many_arguments)]
async fn commit(
    app: &Shared,
    download: &mut Download,
    book: &Details,
    folder: &Path,
    planned: &[Planned],
    journal: &Journal,
    wants_move: bool,
) -> Result<()> {
    let id: i64 = get(&book.row, "Id");
    let title = book.text("Title");
    let mut db = app.db.begin().await?;
    for old in &journal.old {
        sqlx::query("DELETE FROM AudiobookFiles WHERE Id = ?")
            .bind(old.id)
            .execute(&mut *db)
            .await?;
    }
    let mut size = 0;
    for (file, new) in planned.iter().zip(&journal.new) {
        size += new.length;
        let sound = file
            .media
            .as_ref()
            .map(|media| media.sound.clone())
            .unwrap_or_default();
        files::add(&mut db, id, &file.to, new.length, &sound, "download").await?;
    }
    sqlx::query("UPDATE Audiobooks SET BasePath = COALESCE(NULLIF(BasePath, ''), ?), FilePath = ?, FileSize = ? WHERE Id = ?")
        .bind(folder.to_string_lossy())
        .bind(planned[0].to.to_string_lossy())
        .bind(i64::try_from(size)?)
        .bind(id)
        .execute(&mut *db)
        .await?;
    let base = Event {
        book: Some(id),
        book_title: title.clone(),
        source: "DownloadImport",
        download: Some(download.id.clone()),
        client: Some(download.client.clone()),
        correlation: Some(download.id.to_uppercase()),
        ..Event::default()
    };
    if !journal.old.is_empty() {
        // The recycle bin of both versions works with this.
        let old: Vec<Value> = journal
            .old
            .iter()
            .map(|old| {
                let temporary = old.temporary.file_name().unwrap_or_default().to_string_lossy();
                json!({ "Path": old.path, "Temporary": temporary, "Length": old.length, "Digest": old.digest })
            })
            .collect();
        let event = Event {
            event: "ReleaseUpgraded",
            source_title: Some(download.title.clone()),
            message: Some(
                "The previous copy is kept beside the book until it goes to the recycle bin."
                    .into(),
            ),
            data: Some(json!({ "Book": id, "Root": folder, "Old": old })),
            ..base.clone()
        };
        history::add(&mut db, &event).await?;
    }
    for file in planned {
        let event = Event {
            event: if wants_move {
                "FileMoved"
            } else {
                "FileCopied"
            },
            source_title: Some(
                file.to
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            data: Some(json!({ "SourcePath": file.from, "FinalPath": file.to })),
            ..base.clone()
        };
        history::add(&mut db, &event).await?;
    }
    let event = Event {
        event: "Imported",
        source_title: Some(download.title.clone()),
        message: Some("Download import committed".into()),
        data: Some(json!({ "Files": planned.len(), "SourceRetained": !wants_move })),
        key: Some(format!("import:{}", download.id)),
        ..base
    };
    history::add(&mut db, &event).await?;
    download.status = status::MOVED;
    download.progress = 100.0;
    download.problem = None;
    download.block_reason = None;
    download.block_messages.clear();
    download.facts.remove("ReplacementReview");
    download.facts.remove("ReplacementApproved");
    download.set("SourceRetained", !wants_move);
    if !download.save(&mut db, status::IMPORT_PENDING).await? {
        return Err(Error::conflict("The download was changed meanwhile."));
    }
    sqlx::query("UPDATE Downloads SET LastImportedAt = ?, FinalPath = ? WHERE Id = ?")
        .bind(dates::now())
        .bind(folder.to_string_lossy())
        .bind(&download.id)
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    Ok(())
}

/// Covers, booklets and the like come along. Without them the book is complete too.
async fn copy_companions(folder: &Path, content: &Path, others: &[PathBuf], unpacked: &Path) {
    for file in others.iter().filter(|file| {
        !JUNK.contains(&paths::extension(file).as_str()) && !archive::is_archive(file)
    }) {
        let inside = file
            .strip_prefix(unpacked)
            .map(|inside| inside.components().skip(1).collect::<PathBuf>())
            .ok();
        let Some(inside) = inside
            .or_else(|| file.strip_prefix(content).ok().map(Path::to_path_buf))
            .filter(|inside| inside.components().count() > 0)
        else {
            continue;
        };
        let to = naming::within_limits(
            folder.join(
                inside
                    .components()
                    .map(|part| naming::safe(&part.as_os_str().to_string_lossy()))
                    .collect::<PathBuf>(),
            ),
        );
        if !to.exists()
            && let Err(error) = journal::copy(file, &to, false).await
        {
            tracing::warn!("A file that came along stays behind: {}", error.message());
        }
    }
}

async fn after(
    app: &Shared,
    download: &Download,
    book: &Details,
    source: &Source,
    wants_move: bool,
) -> Result<()> {
    let title = book.text("Title").unwrap_or_default();
    tracing::info!("\"{title}\" is in the library");
    if let (Some(client), Some(id)) = (&source.client, download.in_client())
        && let Err(error) = work::mark_imported(client, &id).await
    {
        tracing::warn!(
            "\"{title}\" could not be marked in {}: {}",
            client.name,
            error.message()
        );
    }
    if wants_move {
        for file in source.files.iter().filter(|file| is_audio(file)) {
            if let Err(error) = tokio::fs::remove_file(file).await {
                tracing::warn!(
                    "\"{}\" was imported, but it could not be removed: {error}",
                    file.display()
                );
            }
        }
    }
    notify::tell(
        app,
        "book-completed",
        downloads::news(app, download.book, &title, download.title.clone()).await?,
    );
    app.cleanups.notify_one();
    Ok(())
}

/// The files that somebody chose by hand for a book.
pub async fn by_hand(
    app: &Shared,
    book_id: i64,
    chosen: &[PathBuf],
    as_move: bool,
) -> Result<usize> {
    let _turn = app.files_turn.lock().await;
    let settings = Settings::load(&app.db).await?;
    let book = library::details(&app.db, book_id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    if !book.files.is_empty() {
        return Err(Error::conflict(
            "This book has files already. Remove them first, or let a download take their place.",
        ));
    }
    let audio: Vec<PathBuf> = chosen
        .iter()
        .filter(|file| is_audio(file) && file.is_file())
        .cloned()
        .collect();
    if audio.is_empty() {
        return Err(Error::bad("None of these is an audiobook file."));
    }
    let placed = order::place(audio);
    let media = audio::read_all(
        &placed
            .iter()
            .map(|placed| placed.path.clone())
            .collect::<Vec<_>>(),
    )
    .await;
    let folder = folder_of(app, &settings, &book).await?;
    let planned = plan(&settings, &book, &folder, &placed, media, &[]);
    let mark = new_id().replace('-', "");
    let mut journal = Journal {
        download: format!("by-hand-{mark}"),
        new: Vec::new(),
        old: Vec::new(),
    };
    for (place, file) in planned.iter().enumerate() {
        journal.new.push(New {
            from: file.from.clone(),
            temporary: file
                .to
                .with_file_name(format!(".listenarr-upgrade-{mark}-{place}.part")),
            to: file.to.clone(),
            length: tokio::fs::metadata(&file.from).await?.len(),
        });
    }
    journal.carry_out(app, as_move).await?;
    let written: Result<()> = async {
        let mut db = app.db.begin().await?;
        let mut size = 0;
        for (file, new) in planned.iter().zip(&journal.new) {
            size += new.length;
            let sound = file.media.as_ref().map(|media| media.sound.clone()).unwrap_or_default();
            files::add(&mut db, book_id, &file.to, new.length, &sound, "manual").await?;
        }
        sqlx::query("UPDATE Audiobooks SET BasePath = COALESCE(NULLIF(BasePath, ''), ?), FilePath = ?, FileSize = ? WHERE Id = ?")
            .bind(folder.to_string_lossy())
            .bind(planned[0].to.to_string_lossy())
            .bind(i64::try_from(size)?)
            .bind(book_id)
            .execute(&mut *db)
            .await?;
        let event = Event {
            book: Some(book_id),
            book_title: book.text("Title"),
            event: "Imported",
            source: "ManualImport",
            message: Some(format!("{} imported by hand", crate::text::count(planned.len(), "file", "files"))),
            ..Event::default()
        };
        history::add(&mut db, &event).await?;
        db.commit().await?;
        Ok(())
    }
    .await;
    if let Err(error) = written {
        journal.undo().await?;
        journal.done(app);
        return Err(error);
    }
    journal.done(app);
    if as_move {
        for file in &planned {
            let _ = tokio::fs::remove_file(&file.from).await;
        }
    }
    app.changed();
    Ok(planned.len())
}
