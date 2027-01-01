//! Giving the files of a book the names and the folder that the settings say, and moving books between library folders.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use axum::{
    Json,
    extract::{Path as Address, State},
};
use serde::{Deserialize, Serialize};

use crate::{
    App, Shared,
    db::get,
    edit,
    error::{Error, Result},
    files, folders,
    history::{self, Event},
    import::{self, audio, journal, order},
    library::{self, Details},
    naming, notify, paths,
    settings::{Settings, new_id},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The number of the file in the database. Files that only came along have none.
    pub id: Option<i64>,
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub old: PathBuf,
    pub new: PathBuf,
    pub steps: Vec<Step>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.old == self.new && self.steps.iter().all(|step| step.from == step.to)
    }
}

/// A move that is going on. It is written down first, so that an interrupted one can be undone.
#[derive(Serialize, Deserialize)]
struct Move {
    book: i64,
    steps: Vec<Moving>,
}

#[derive(Serialize, Deserialize)]
struct Moving {
    from: PathBuf,
    temporary: PathBuf,
    to: PathBuf,
    /// On another drive, so the first one stays until everything is there.
    is_copied: bool,
}

fn place(app: &App, id: &str) -> PathBuf {
    app.config.in_config("moves").join(format!("{id}.json"))
}

fn known_folder(book: &Details) -> Result<PathBuf> {
    book.text("BasePath")
        .filter(|base| !base.trim().is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Error::bad("This book has no folder yet."))
}

/// What would be moved. `root` is the library folder that the book goes to, when that is to change.
pub async fn plan(app: &App, book: &Details, root: Option<&Path>) -> Result<Plan> {
    let settings = Settings::load(&app.db).await?;
    let roots = folders::all(&app.db).await?;
    let old = known_folder(book)?;
    let own = folders::of(&roots, &old).ok_or_else(|| {
        Error::conflict(format!(
            "\"{}\" is not in one of your library folders.",
            old.display()
        ))
    })?;
    let target = match root {
        Some(root) => roots
            .iter()
            .find(|known| paths::is_same(known.folder(), root))
            .ok_or_else(|| Error::bad("This is not one of your library folders."))?,
        None => own,
    };
    for root in [own, target] {
        if !root.is_there() {
            return Err(Error::conflict(format!(
                "The library folder \"{}\" cannot be reached right now.",
                root.name
            )));
        }
    }
    if paths::is_same(own.folder(), &old) {
        return Err(Error::conflict(
            "The folder of this book is the library folder itself. Give it a folder of its own with Edit first.",
        ));
    }
    let names = import::names(book);
    let new = target.folder().join(naming::folder(&settings, &names));
    let known: Vec<(i64, PathBuf)> = book
        .files
        .iter()
        .filter_map(|file| Some((file.id, PathBuf::from(file.path.as_deref()?))))
        .collect();
    let placed = order::place(known.iter().map(|(_, path)| path.clone()).collect());
    let count = placed.len();
    let mut taken: HashSet<String> = HashSet::new();
    let mut steps = Vec::new();
    for (number, file) in placed.iter().enumerate() {
        let mut names = names.clone();
        names.disk = Some(file.disc).filter(|disc| *disc > 0);
        names.chapter = Some(file.chapter).filter(|chapter| *chapter > 0);
        let mut to = naming::within_limits(new.join(naming::file(
            &settings,
            &names,
            &paths::extension(&file.path),
            number + 1,
            count,
        )));
        for other in 2.. {
            if taken.insert(to.to_string_lossy().to_lowercase()) {
                break;
            }
            let stem = to
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            to = to.with_file_name(format!("{stem} ({other}).{}", paths::extension(&file.path)));
        }
        let id = known
            .iter()
            .find(|(_, path)| *path == file.path)
            .map(|(id, _)| *id);
        // Where only the letters differ, such as in "the" and "The", Windows needs the change too.
        steps.push(Step {
            id,
            from: file.path.clone(),
            to,
        });
    }
    // Covers and the like move along when the whole folder is this book's.
    if old != new
        && steps.iter().all(|step| paths::is_in(&step.from, &old))
        && !is_shared(app, get(&book.row, "Id"), &old).await?
    {
        let place = old.clone();
        let all = tokio::task::spawn_blocking(move || import::walk(&place))
            .await?
            .unwrap_or_default();
        for file in all {
            if steps.iter().any(|step| paths::is_same(&step.from, &file)) {
                continue;
            }
            let Ok(inside) = file.strip_prefix(&old) else {
                continue;
            };
            let to = new.join(inside);
            if taken.insert(to.to_string_lossy().to_lowercase()) {
                steps.push(Step {
                    id: None,
                    from: file.clone(),
                    to,
                });
            }
        }
    }
    Ok(Plan { old, new, steps })
}

/// Another book has files in this folder, or in one around or inside it.
async fn is_shared(app: &App, book: i64, folder: &Path) -> Result<bool> {
    let others: Vec<String> = sqlx::query_scalar(
        "SELECT BasePath FROM Audiobooks WHERE Id <> ? AND trim(coalesce(BasePath, '')) <> ''",
    )
    .bind(book)
    .fetch_all(&app.db)
    .await?;
    Ok(others
        .iter()
        .any(|other| paths::overlap(Path::new(other), folder)))
}

async fn put_back(steps: &[Moving]) -> Result<()> {
    for step in steps.iter().rev() {
        for there in [&step.temporary, &step.to] {
            if step.is_copied {
                // The first one never went away.
                if step.from.exists() && there.exists() && !paths::is_same(there, &step.from) {
                    tokio::fs::remove_file(there).await?;
                }
            } else if there.exists() && !step.from.exists() {
                tokio::fs::rename(there, &step.from).await?;
            }
        }
    }
    Ok(())
}

/// Moves the files of a book to where they belong. Returns how many went somewhere else.
pub async fn organize(app: &Shared, id: i64, root: Option<&Path>) -> Result<usize> {
    let _turn = app.files_turn.lock().await;
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let title = book.text("Title").unwrap_or_default();
    let plan = plan(app, &book, root).await?;
    if plan.is_empty() {
        return Ok(0);
    }
    if let Some(other) = edit::taken_by(app, id, &plan.new).await? {
        return Err(Error::conflict(format!(
            "\"{other}\" has the folder {} already.",
            plan.new.display()
        )));
    }
    if let Some(gone) = plan.steps.iter().find(|step| !step.from.is_file()) {
        return Err(Error::conflict(format!(
            "\"{}\" is not there. Refresh the book first.",
            gone.from.display()
        )));
    }
    let leaving: Vec<&Path> = plan.steps.iter().map(|step| step.from.as_path()).collect();
    if let Some(step) = plan
        .steps
        .iter()
        .find(|step| step.to.exists() && !leaving.iter().any(|from| paths::is_same(from, &step.to)))
    {
        return Err(Error::conflict(format!(
            "There is another file at \"{}\" already, so nothing was moved.",
            step.to.display()
        )));
    }
    let mark = new_id().replace('-', "");
    let steps: Vec<Moving> = plan
        .steps
        .iter()
        .filter(|step| step.from != step.to)
        .enumerate()
        .map(|(number, step)| Moving {
            from: step.from.clone(),
            temporary: step
                .to
                .with_file_name(format!(".listenarr-move-{mark}-{number}.part")),
            to: step.to.clone(),
            is_copied: false,
        })
        .collect();
    let mut going = Move { book: id, steps };
    let file = place(app, &mark);
    std::fs::create_dir_all(app.config.in_config("moves"))?;
    let write = |going: &Move| -> Result<()> {
        Ok(crate::config::write_whole(
            &file,
            &serde_json::to_string(going)?,
        )?)
    };
    write(&going)?;
    let moved: Result<()> = async {
        for number in 0..going.steps.len() {
            let step = &going.steps[number];
            if let Some(folder) = step.to.parent() {
                tokio::fs::create_dir_all(folder).await?;
            }
            if tokio::fs::rename(&step.from, &step.temporary).await.is_err() {
                going.steps[number].is_copied = true;
                write(&going)?;
                let step = &going.steps[number];
                journal::copy(&step.from, &step.temporary, false).await?;
            }
        }
        for step in &going.steps {
            if step.is_copied && step.to.exists() {
                // Only when the drive has the same file under another spelling, which the copy replaces.
                return Err(Error::conflict(format!("There is another file at \"{}\" already.", step.to.display())));
            }
            tokio::fs::rename(&step.temporary, &step.to).await.map_err(|error| Error::conflict(format!("\"{}\" could not be named: {error}", step.to.display())))?;
        }
        let mut db = app.db.begin().await?;
        for step in &plan.steps {
            if let Some(file) = step.id {
                files::set_path(&mut db, file, &step.to).await?;
            }
        }
        let first = plan.steps.iter().find(|step| step.id.is_some()).map(|step| step.to.to_string_lossy().into_owned());
        sqlx::query("UPDATE Audiobooks SET BasePath = ?, FilePath = COALESCE(?, FilePath) WHERE Id = ?")
            .bind(plan.new.to_string_lossy())
            .bind(first)
            .bind(id)
            .execute(&mut *db)
            .await?;
        let event = Event {
            book: Some(id),
            book_title: Some(title.clone()),
            event: if plan.old == plan.new { "Renamed" } else { "Moved" },
            source: "Library",
            message: Some(if plan.old == plan.new { "The files have the names from the settings now.".to_owned() } else { format!("Moved to {}", plan.new.display()) }),
            data: Some(serde_json::json!({ "SourcePath": plan.old, "FinalPath": plan.new, "Files": going.steps.len() })),
            ..Event::default()
        };
        history::add(&mut db, &event).await?;
        db.commit().await?;
        Ok(())
    }
    .await;
    if let Err(error) = moved {
        put_back(&going.steps).await?;
        let _ = std::fs::remove_file(&file);
        return Err(error);
    }
    finish(app, &going, &plan.old).await;
    let _ = std::fs::remove_file(&file);
    tracing::info!("\"{title}\" is in {} now", plan.new.display());
    if plan.old != plan.new {
        notify::tell(
            app,
            "Moved",
            crate::downloads::news(
                app,
                Some(id),
                &title,
                plan.new.to_string_lossy().into_owned(),
            )
            .await?,
        );
    }
    app.changed();
    Ok(going.steps.len())
}

/// What is left behind after the database knows the new places.
async fn finish(app: &App, going: &Move, old: &Path) {
    for step in going.steps.iter().filter(|step| step.is_copied) {
        if let Err(error) = tokio::fs::remove_file(&step.from).await {
            tracing::warn!(
                "\"{}\" was moved, but the first copy is still there: {error}",
                step.from.display()
            );
        }
    }
    let Ok(roots) = folders::all(&app.db).await else {
        return;
    };
    let mut left: Vec<PathBuf> = going
        .steps
        .iter()
        .filter_map(|step| step.from.parent().map(Path::to_path_buf))
        .collect();
    left.push(old.to_path_buf());
    left.sort();
    left.dedup();
    for folder in left.iter().rev() {
        if let Some(root) = folders::of(&roots, folder) {
            crate::disk::remove_empty(folder, root.folder()).await;
        }
    }
}

/// Finishes or undoes a move that was interrupted.
pub async fn recover(app: &App) -> Result<()> {
    let Ok(all) = std::fs::read_dir(app.config.in_config("moves")) else {
        return Ok(());
    };
    for entry in all.flatten() {
        let path = entry.path();
        let Some(going) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Move>(&text).ok())
        else {
            continue;
        };
        let known: Vec<String> =
            sqlx::query_scalar("SELECT Path FROM AudiobookFiles WHERE AudiobookId = ?")
                .bind(going.book)
                .fetch_all(&app.db)
                .await?;
        let is_written = going.steps.iter().any(|step| {
            step.from != step.to && known.iter().any(|known| Path::new(known) == step.to)
        });
        if is_written {
            let old = going
                .steps
                .first()
                .and_then(|step| step.from.parent())
                .map(Path::to_path_buf)
                .unwrap_or_default();
            finish(app, &going, &old).await;
        } else if let Err(error) = put_back(&going.steps).await {
            tracing::error!(
                "A move that was interrupted cannot be undone yet: {}",
                error.message()
            );
            continue;
        }
        tracing::info!("Finished with a move that was interrupted");
        let _ = std::fs::remove_file(&path);
    }
    Ok(())
}

/// Several books, one after the other. What went wrong is in the log and in the history.
pub fn several(app: &Shared, books: Vec<i64>, root: Option<PathBuf>) {
    let app = app.clone();
    tokio::spawn(async move {
        let (mut done, mut failed) = (0, 0);
        for id in books {
            match organize(&app, id, root.as_deref()).await {
                Ok(count) => done += usize::from(count > 0),
                Err(error) => {
                    failed += 1;
                    tracing::warn!("Book {id} was not organized: {}", error.message());
                    let title: Option<String> =
                        sqlx::query_scalar("SELECT Title FROM Audiobooks WHERE Id = ?")
                            .bind(id)
                            .fetch_optional(&app.db)
                            .await
                            .ok()
                            .flatten();
                    let event = Event {
                        book: Some(id),
                        book_title: title,
                        event: "MoveFailed",
                        outcome: "Failed",
                        source: "Library",
                        error: Some(error.message().to_owned()),
                        message: Some(error.message().to_owned()),
                        ..Event::default()
                    };
                    if let Ok(mut db) = app.db.acquire().await {
                        let _ = history::add(&mut db, &event).await;
                    }
                }
            }
        }
        tracing::info!("Organized {done} books, and {failed} could not be");
    });
}

/// Reads the sound of files again that changed, or that were never read.
pub async fn read_sound(app: &App, book: &Details) -> Result<usize> {
    let mut changed = 0;
    for file in &book.files {
        let Some(path) = file.path.as_deref().map(PathBuf::from) else {
            continue;
        };
        let Ok(known) = std::fs::metadata(&path) else {
            continue;
        };
        let is_known = file.size == i64::try_from(known.len()).ok()
            && file.seconds.is_some()
            && file.bitrate.is_some()
            && file.codec.is_some();
        if is_known {
            continue;
        }
        if let Some(media) = tokio::task::spawn_blocking(move || audio::read(&path)).await? {
            files::set_sound(&app.db, file.id, media.size, &media.sound).await?;
            changed += 1;
        }
    }
    Ok(changed)
}

fn answer_of(plan: &Plan) -> serde_json::Value {
    let steps: Vec<_> = plan
        .steps
        .iter()
        .map(|step| serde_json::json!({ "from": step.from, "to": step.to }))
        .collect();
    serde_json::json!({ "currentPath": plan.old, "newPath": plan.new, "hasChanges": !plan.is_empty(), "files": steps })
}

/// For other programs: what would be moved.
pub async fn preview(
    State(app): State<Shared>,
    Address(id): Address<i64>,
) -> Result<Json<serde_json::Value>> {
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok(Json(answer_of(&plan(&app, &book, None).await?)))
}

pub async fn move_now(
    State(app): State<Shared>,
    Address(id): Address<i64>,
) -> Result<Json<serde_json::Value>> {
    let moved = organize(&app, id, None).await?;
    Ok(Json(serde_json::json!({ "success": true, "moved": moved })))
}
