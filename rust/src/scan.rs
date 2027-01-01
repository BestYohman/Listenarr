//! Looking at the folders of the library: what is new in them, what is gone, and what belongs to no book.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::{
    App, Shared, catalog,
    catalog::add::{Added, Metadata, Request, add},
    dates::Moment,
    db::get,
    error::{Error, Result},
    files, folders,
    history::{self, Event},
    import::{self, audio},
    library::{self, Details},
    organize, paths,
    watched::{
        folder::{self, BookFolder},
        id_of,
        matcher::{self, Answer},
        names::letters,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scanned {
    pub added: usize,
    pub gone: usize,
    pub read: usize,
}

impl Scanned {
    pub fn text(&self) -> String {
        let count = |count| crate::text::count(count, "file", "files");
        match self {
            Self {
                added: 0,
                gone: 0,
                read: 0,
            } => "Nothing has changed in its folder.".to_owned(),
            _ => format!(
                "{} found, {} gone, {} read again.",
                count(self.added),
                count(self.gone),
                count(self.read)
            ),
        }
    }
}

/// Every file that belongs to a book, in small letters.
async fn owned(app: &App, but: Option<i64>) -> Result<HashSet<String>> {
    let rows = sqlx::query("SELECT AudiobookId, Path FROM AudiobookFiles WHERE Path IS NOT NULL")
        .fetch_all(&app.db)
        .await?;
    Ok(rows
        .iter()
        .filter(|row| Some(get::<i64>(row, "AudiobookId")) != but)
        .map(|row| get::<String>(row, "Path").to_lowercase())
        .collect())
}

fn is_ours(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(".listenarr-"))
}

/// Files that are new in the folder of a book, as far as it is clear that they are this book's.
async fn new_files(app: &App, id: i64, book: &Details, base: &Path) -> Result<Vec<PathBuf>> {
    let roots = folders::all(&app.db).await?;
    if roots.iter().any(|root| paths::is_in(root.folder(), base)) {
        return Ok(Vec::new());
    }
    let others: Vec<PathBuf> = sqlx::query_scalar::<_, String>(
        "SELECT BasePath FROM Audiobooks WHERE Id <> ? AND trim(coalesce(BasePath, '')) <> ''",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?
    .into_iter()
    .map(PathBuf::from)
    .collect();
    let is_shared = others.iter().any(|other| paths::is_in(base, other));
    let inside: Vec<&PathBuf> = others
        .iter()
        .filter(|other| paths::is_in(other, base) && !paths::is_same(other, base))
        .collect();
    let title = letters(
        book.text("Title")
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default(),
    );
    let (own, taken) = (
        book.files
            .iter()
            .filter_map(|file| file.path.as_deref())
            .map(str::to_lowercase)
            .collect::<HashSet<_>>(),
        owned(app, Some(id)).await?,
    );
    let place = base.to_path_buf();
    let all = tokio::task::spawn_blocking(move || import::walk(&place)).await??;
    Ok(all
        .into_iter()
        .filter(|file| import::is_audio(file) && !is_ours(file))
        .filter(|file| {
            let name = file.to_string_lossy().to_lowercase();
            !own.contains(&name)
                && !taken.contains(&name)
                && !inside.iter().any(|other| paths::is_in(file, other))
        })
        // In a folder with other books, only what has the title in its name.
        .filter(|file| {
            !is_shared
                || !title.is_empty()
                    && letters(&file.strip_prefix(base).unwrap_or(file).to_string_lossy())
                        .contains(&title)
        })
        .collect())
}

/// Brings the files of a book up to date with its folder.
pub async fn book(app: &Shared, id: i64) -> Result<Scanned> {
    let _turn = app.files_turn.lock().await;
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let base = book
        .text("BasePath")
        .filter(|base| !base.trim().is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Error::bad("This book has no folder yet."))?;
    let roots = folders::all(&app.db).await?;
    let root = folders::of(&roots, &base).ok_or_else(|| {
        Error::conflict(format!(
            "\"{}\" is not in one of your library folders.",
            base.display()
        ))
    })?;
    if !root.is_there() {
        return Err(Error::conflict(format!(
            "The library folder \"{}\" cannot be reached right now.",
            root.name
        )));
    }
    let fresh = if base.is_dir() {
        new_files(app, id, &book, &base).await?
    } else {
        Vec::new()
    };
    let gone: Vec<i64> = book
        .files
        .iter()
        .filter(|file| {
            file.path.as_deref().is_none_or(|path| {
                folders::of(&roots, Path::new(path)).is_some_and(folders::Root::is_there)
                    && !Path::new(path).exists()
            })
        })
        .map(|file| file.id)
        .collect();
    let media = audio::read_all(&fresh).await;
    let mut db = app.db.begin().await?;
    for file in &gone {
        sqlx::query("DELETE FROM AudiobookFiles WHERE Id = ?")
            .bind(file)
            .execute(&mut *db)
            .await?;
    }
    for (path, media) in fresh.iter().zip(&media) {
        let size = std::fs::metadata(path)?.len();
        let sound = media
            .as_ref()
            .map(|media| media.sound.clone())
            .unwrap_or_default();
        files::add(&mut db, id, path, size, &sound, "scan").await?;
    }
    let left: Vec<(String, Option<i64>)> = sqlx::query_as("SELECT Path, Size FROM AudiobookFiles WHERE AudiobookId = ? AND Path IS NOT NULL ORDER BY Path").bind(id).fetch_all(&mut *db).await?;
    let first = left.first().map(|(path, _)| path.clone());
    let size: i64 = left.iter().filter_map(|(_, size)| *size).sum();
    if !fresh.is_empty() || !gone.is_empty() {
        sqlx::query("UPDATE Audiobooks SET FilePath = ?, FileSize = ? WHERE Id = ?")
            .bind(first)
            .bind((size > 0).then_some(size))
            .bind(id)
            .execute(&mut *db)
            .await?;
        let event = Event {
            book: Some(id),
            book_title: book.text("Title"),
            event: if fresh.is_empty() {
                "FileRemoved"
            } else {
                "FileAdded"
            },
            source: "Scan",
            message: Some(
                Scanned {
                    added: fresh.len(),
                    gone: gone.len(),
                    read: 0,
                }
                .text(),
            ),
            ..Event::default()
        };
        history::add(&mut db, &event).await?;
    }
    db.commit().await?;
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let read = organize::read_sound(app, &book).await?;
    app.changed();
    Ok(Scanned {
        added: fresh.len(),
        gone: gone.len(),
        read,
    })
}

/// A folder in the library that no book has.
#[derive(Clone, Debug)]
pub struct Stray {
    pub id: String,
    pub folder: BookFolder,
    pub message: String,
    pub is_settled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub at: Option<Moment>,
    pub strays: Vec<Stray>,
    pub is_running: bool,
    pub problem: Option<String>,
    /// Files of books that are not there, although their library folder is.
    pub gone: Vec<(i64, String)>,
}

#[derive(Default)]
pub struct Scans(Mutex<Report>);

impl Scans {
    pub fn report(&self) -> Report {
        self.0.lock().unwrap().clone()
    }

    fn change(&self, change: impl FnOnce(&mut Report)) {
        change(&mut self.0.lock().unwrap());
    }
}

/// Looks through every library folder. Nothing is changed except what is known about the sound of files.
pub async fn run(app: &Shared) -> Result<()> {
    app.scans.change(|report| report.is_running = true);
    app.changed();
    let result = look(app).await;
    app.scans.change(|report| {
        report.is_running = false;
        report.problem = result
            .as_ref()
            .err()
            .map(|error| error.message().to_owned());
    });
    app.changed();
    result
}

async fn look(app: &Shared) -> Result<()> {
    let taken = owned(app, None).await?;
    let mut strays = Vec::new();
    for root in folders::all(&app.db)
        .await?
        .iter()
        .filter(|root| root.is_there())
    {
        let place = root.folder().to_path_buf();
        let found = tokio::task::spawn_blocking(move || folder::find(&place, true)).await??;
        for mut folder in found {
            folder.audio.retain(|file| {
                !taken.contains(&file.to_string_lossy().to_lowercase()) && !is_ours(file)
            });
            if !folder.audio.is_empty() {
                strays.push(Stray {
                    id: id_of(&folder.path),
                    folder,
                    message: String::new(),
                    is_settled: false,
                });
            }
        }
    }
    let roots = folders::all(&app.db).await?;
    let rows = sqlx::query("SELECT f.Path, a.Id, a.Title FROM AudiobookFiles AS f JOIN Audiobooks AS a ON a.Id = f.AudiobookId WHERE f.Path IS NOT NULL").fetch_all(&app.db).await?;
    let mut gone: Vec<(i64, String)> = Vec::new();
    for row in &rows {
        let path = PathBuf::from(get::<String>(row, "Path"));
        if folders::of(&roots, &path).is_some_and(folders::Root::is_there)
            && !path.exists()
            && gone
                .last()
                .is_none_or(|(id, _)| *id != get::<i64>(row, "Id"))
        {
            gone.push((
                get(row, "Id"),
                get::<Option<String>>(row, "Title").unwrap_or_default(),
            ));
        }
    }
    gone.sort();
    gone.dedup();
    app.scans.change(|report| {
        // What was said about a folder stays, as long as the folder does.
        for stray in &mut strays {
            if let Some(known) = report.strays.iter().find(|known| {
                known.id == stray.id && known.folder.signature == stray.folder.signature
            }) {
                stray.message.clone_from(&known.message);
            }
        }
        report.at = Some(Moment::now());
        report.strays = strays;
        report.gone = gone;
    });
    let unread: Vec<i64> = sqlx::query_scalar("SELECT DISTINCT AudiobookId FROM AudiobookFiles WHERE DurationSeconds IS NULL OR Bitrate IS NULL OR Codec IS NULL").fetch_all(&app.db).await?;
    for id in unread {
        if let Some(book) = library::details(&app.db, id).await? {
            organize::read_sound(app, &book).await?;
        }
    }
    Ok(())
}

pub fn stray(app: &App, id: &str) -> Result<Stray> {
    app.scans
        .report()
        .strays
        .into_iter()
        .find(|stray| stray.id == id)
        .ok_or_else(|| Error::not_found("This folder is no longer on the list."))
}

/// Makes a folder of the library the folder of a book. The files stay where they are.
pub async fn take_in(
    app: &Shared,
    stray: &Stray,
    book: &catalog::Book,
    is_monitored: bool,
) -> Result<i64> {
    let folder = if stray.folder.path.is_file() {
        stray
            .folder
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    } else {
        stray.folder.path.clone()
    };
    let is_root = folders::all(&app.db)
        .await?
        .iter()
        .any(|root| paths::is_same(root.folder(), &folder));
    let request = Request {
        metadata: Metadata::from(book),
        monitored: is_monitored,
        // A file that lies in the library folder itself gets a folder first.
        destination_path: (!is_root).then(|| folder.to_string_lossy().into_owned()),
        files_stay_in_place: !is_root,
        source: "LibraryImport",
        message: Some(format!(
            "Audiobook '{}' added from files that were in the library",
            book.title
        )),
        ..Request::default()
    };
    let (Added::New(id) | Added::Known(id)) = add(app, &request).await?;
    let known = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    if !known.files.is_empty() {
        return Err(Error::conflict(format!(
            "You have \"{}\" already, in {}.",
            book.title,
            known.text("BasePath").unwrap_or_default()
        )));
    }
    if is_root {
        import::by_hand(app, id, &stray.folder.audio, true).await?;
    } else {
        crate::edit::set_folder(app, id, &folder.to_string_lossy()).await?;
        let media = audio::read_all(&stray.folder.audio).await;
        let _turn = app.files_turn.lock().await;
        let mut db = app.db.begin().await?;
        let mut size = 0;
        for (path, media) in stray.folder.audio.iter().zip(&media) {
            let length = std::fs::metadata(path)?.len();
            size += length;
            files::add(
                &mut db,
                id,
                path,
                length,
                &media
                    .as_ref()
                    .map(|media| media.sound.clone())
                    .unwrap_or_default(),
                "scan",
            )
            .await?;
        }
        sqlx::query("UPDATE Audiobooks SET FilePath = ?, FileSize = ? WHERE Id = ?")
            .bind(stray.folder.audio[0].to_string_lossy())
            .bind(i64::try_from(size)?)
            .bind(id)
            .execute(&mut *db)
            .await?;
        db.commit().await?;
    }
    app.scans
        .change(|report| report.strays.retain(|known| known.id != stray.id));
    app.changed();
    Ok(id)
}

/// Goes through all folders without a book and takes in the ones that are sure.
pub fn take_in_all(app: &Shared) {
    let app = app.clone();
    tokio::spawn(async move {
        for stray in app.scans.report().strays {
            let result: Result<String> = async {
                let (tags, seconds) = matcher::read_audio(&stray.folder).await;
                let library = library::all(&app.db).await?;
                let known = matcher::in_library(&stray.folder, tags.as_ref(), &library);
                if let [only] = known[..] {
                    if only.file_count == 0 && matcher::has_length(seconds, only.runtime) {
                        let book = catalog::Book {
                            asin: only.asin.clone().unwrap_or_default(),
                            title: only.title().to_owned(),
                            ..catalog::Book::default()
                        };
                        if !book.asin.is_empty() {
                            take_in(&app, &stray, &book, only.monitored).await?;
                            return Ok(String::new());
                        }
                    }
                    return Ok(format!(
                        "Looks like \"{}\", which is in your library already.",
                        only.title()
                    ));
                }
                Ok(
                    match matcher::at_audible(&app, &stray.folder, tags.as_ref(), seconds).await? {
                        Answer::Book(book) => {
                            take_in(&app, &stray, &book, false).await?;
                            String::new()
                        }
                        Answer::Unsure(text) | Answer::Later(text) => text,
                    },
                )
            }
            .await;
            let message = result.unwrap_or_else(|error| error.message().to_owned());
            app.scans.change(|report| {
                if let Some(known) = report.strays.iter_mut().find(|known| known.id == stray.id) {
                    known.message = message;
                    known.is_settled = true;
                }
            });
            app.changed();
        }
    });
}
