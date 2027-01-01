//! The library folders.

use std::path::{Path, PathBuf};

use axum::{
    Json,
    extract::{Path as Address, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{SqlitePool, sqlite::SqliteRow};

use crate::{
    App, Shared, dates,
    db::get,
    error::{Error, Result},
    json::{date, object},
    paths,
    settings::Upgrades,
};

#[derive(Clone, Debug)]
pub struct Root {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub is_default: bool,
    created: String,
    updated: Option<String>,
}

impl Root {
    fn read(row: &SqliteRow) -> Self {
        Self {
            id: get(row, "Id"),
            name: get(row, "Name"),
            path: get(row, "Path"),
            is_default: get(row, "IsDefault"),
            created: get(row, "CreatedAt"),
            updated: get(row, "UpdatedAt"),
        }
    }

    pub fn folder(&self) -> &Path {
        Path::new(&self.path)
    }

    /// Whether the folder is there. A drive that is off must not look like a library without books.
    pub fn is_there(&self) -> bool {
        self.folder().is_dir()
    }

    /// The fields of the C# version that other apps may read.
    fn answer(&self) -> Value {
        let there = self.is_there();
        object([
            ("id", self.id.into()),
            ("name", self.name.clone().into()),
            ("path", self.path.clone().into()),
            ("isDefault", self.is_default.into()),
            (
                "storageState",
                if there { "Healthy" } else { "Missing" }.into(),
            ),
            (
                "storageReason",
                if there { "None" } else { "PathMissing" }.into(),
            ),
            (
                "storageMessage",
                if there {
                    Value::Null
                } else {
                    "This folder is not currently available.".into()
                },
            ),
            ("canReadFilesystem", there.into()),
            ("canScanFilesystem", there.into()),
            ("canPublishNewFiles", there.into()),
            ("canMutateFilesystem", there.into()),
            ("createdAt", date(&self.created).into()),
            ("updatedAt", self.updated.as_deref().map(date).into()),
        ])
    }
}

pub async fn all(db: &SqlitePool) -> Result<Vec<Root>> {
    let rows =
        sqlx::query("SELECT * FROM RootFolders ORDER BY IsDefault DESC, Name COLLATE NOCASE, Id")
            .fetch_all(db)
            .await?;
    Ok(rows.iter().map(Root::read).collect())
}

pub async fn one(db: &SqlitePool, id: i64) -> Result<Root> {
    let row = sqlx::query("SELECT * FROM RootFolders WHERE Id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    row.as_ref()
        .map(Root::read)
        .ok_or_else(|| Error::not_found("Root folder not found"))
}

/// The library folder that a path is in. The deepest one, should there ever be one in another.
pub fn of<'a>(roots: &'a [Root], path: &Path) -> Option<&'a Root> {
    roots
        .iter()
        .filter(|root| paths::is_in(path, root.folder()))
        .max_by_key(|root| root.path.len())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Typed {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub is_default: bool,
}

async fn books_in(db: &SqlitePool, root: &Path) -> Result<Vec<(i64, String)>> {
    let books: Vec<(i64, String)> = sqlx::query_as(
        "SELECT Id, BasePath FROM Audiobooks WHERE trim(coalesce(BasePath, '')) <> ''",
    )
    .fetch_all(db)
    .await?;
    Ok(books
        .into_iter()
        .filter(|(_, path)| paths::is_in(Path::new(path), root))
        .collect())
}

fn name(typed: &Typed, path: &Path) -> String {
    let name = typed.name.trim();
    if name.is_empty() {
        path.file_name().map_or_else(
            || typed.path.clone(),
            |name| name.to_string_lossy().into_owned(),
        )
    } else {
        name.chars().take(200).collect()
    }
}

async fn make_default(db: &mut sqlx::SqliteConnection, id: i64) -> Result<()> {
    // In two steps, since there may never be two of them, not even for a moment.
    sqlx::query("UPDATE RootFolders SET IsDefault = 0 WHERE Id <> ?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE RootFolders SET IsDefault = 1 WHERE Id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn add(app: &App, typed: &Typed) -> Result<i64> {
    let path = paths::typed_folder(&typed.path).map_err(Error::bad)?;
    if !path.is_dir() {
        return Err(Error::bad(format!(
            "\"{}\" does not exist or cannot be reached.",
            path.display()
        )));
    }
    for root in all(&app.db).await? {
        if paths::overlap(&path, root.folder()) {
            return Err(Error::conflict(format!(
                "This folder overlaps \"{}\", which is already a library folder.",
                root.name
            )));
        }
    }
    let upgrades = Upgrades::load(app);
    if let Some(bin) = upgrades.bins().find(|bin| paths::bin_overlaps(bin, &path)) {
        return Err(Error::conflict(format!(
            "This folder overlaps the recycle bin \"{}\", which is emptied by itself. Change one of them first.",
            bin.display()
        )));
    }
    for watched in upgrades.watched().into_iter().chain(upgrades.auto_import()) {
        if paths::overlap(&watched, &path) {
            return Err(Error::conflict(format!(
                "This folder overlaps \"{}\", where new books are picked up.",
                watched.display()
            )));
        }
    }
    let mut change = app.db.begin().await?;
    let id = sqlx::query(
        "INSERT INTO RootFolders (Name, Path, IsDefault, CreatedAt) VALUES (?, ?, 0, ?)",
    )
    .bind(name(typed, &path))
    .bind(path.to_string_lossy())
    .bind(dates::now())
    .execute(&mut *change)
    .await?
    .last_insert_rowid();
    let is_first: bool = sqlx::query_scalar("SELECT count(*) = 1 FROM RootFolders")
        .fetch_one(&mut *change)
        .await?;
    if typed.is_default || is_first {
        make_default(&mut change, id).await?;
    }
    change.commit().await?;
    Ok(id)
}

/// The name and whether it is the one for new books. The place of a folder changes with `move_to`.
pub async fn change(app: &App, id: i64, typed: &Typed) -> Result<()> {
    let root = one(&app.db, id).await?;
    let mut change = app.db.begin().await?;
    sqlx::query("UPDATE RootFolders SET Name = ?, UpdatedAt = ? WHERE Id = ?")
        .bind(name(typed, root.folder()))
        .bind(dates::now())
        .bind(id)
        .execute(&mut *change)
        .await?;
    if typed.is_default {
        make_default(&mut change, id).await?;
    }
    change.commit().await?;
    Ok(())
}

/// Says that the folder, which was moved by hand, is somewhere else now. Changes paths in the database only.
pub async fn move_to(app: &App, id: i64, typed: &str) -> Result<usize> {
    let root = one(&app.db, id).await?;
    let new = paths::typed_folder(typed).map_err(Error::bad)?;
    if paths::is_same(&new, root.folder()) {
        return Ok(0);
    }
    if !new.is_dir() {
        return Err(Error::bad(format!(
            "\"{}\" does not exist or cannot be reached.",
            new.display()
        )));
    }
    for other in all(&app.db).await?.iter().filter(|other| other.id != id) {
        if paths::overlap(&new, other.folder()) {
            return Err(Error::conflict(format!(
                "This folder overlaps \"{}\".",
                other.name
            )));
        }
    }
    let moved = |path: &str| -> Option<PathBuf> {
        let path = Path::new(path);
        let depth = root.folder().components().count();
        paths::is_in(path, root.folder()).then(|| {
            path.components()
                .skip(depth)
                .fold(new.clone(), |new, part| new.join(part))
        })
    };
    let mut change = app.db.begin().await?;
    let books: Vec<(i64, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT Id, BasePath, FilePath FROM Audiobooks")
            .fetch_all(&mut *change)
            .await?;
    let mut count = 0;
    for (book, base, file) in books {
        let base_new = base.as_deref().and_then(moved);
        let file_new = file.as_deref().and_then(moved);
        if base_new.is_none() && file_new.is_none() {
            continue;
        }
        count += 1;
        let text = |new: Option<PathBuf>, old: Option<String>| {
            new.map(|path| path.to_string_lossy().into_owned()).or(old)
        };
        sqlx::query("UPDATE Audiobooks SET BasePath = ?, FilePath = ? WHERE Id = ?")
            .bind(text(base_new, base))
            .bind(text(file_new, file))
            .bind(book)
            .execute(&mut *change)
            .await?;
    }
    let files: Vec<(i64, String)> =
        sqlx::query_as("SELECT Id, Path FROM AudiobookFiles WHERE Path IS NOT NULL")
            .fetch_all(&mut *change)
            .await?;
    for (file, path) in files {
        if let Some(new) = moved(&path) {
            crate::files::set_path(&mut change, file, &new).await?;
        }
    }
    sqlx::query(
        "UPDATE RootFolders SET Path = ?, UpdatedAt = ?, PathIdentityKey = NULL, PathIdentityState = 'Unavailable',
            ResolvedCaseSensitivity = 'Unknown', DirectoryObjectIdentity = NULL, DirectoryObjectIdentityVersion = NULL
         WHERE Id = ?",
    )
    .bind(new.to_string_lossy())
    .bind(dates::now())
    .bind(id)
    .execute(&mut *change)
    .await?;
    change.commit().await?;
    Ok(count)
}

pub async fn remove(app: &App, id: i64) -> Result<()> {
    let root = one(&app.db, id).await?;
    let count = books_in(&app.db, root.folder()).await?.len();
    if count > 0 {
        return Err(Error::bad(format!(
            "{} in this folder. Move or remove them first.",
            crate::text::count(count, "book is", "books are")
        )));
    }
    let mut change = app.db.begin().await?;
    sqlx::query("DELETE FROM RootFolders WHERE Id = ?")
        .bind(id)
        .execute(&mut *change)
        .await?;
    if root.is_default {
        let next: Option<i64> = sqlx::query_scalar("SELECT min(Id) FROM RootFolders")
            .fetch_one(&mut *change)
            .await?;
        if let Some(next) = next {
            make_default(&mut change, next).await?;
        }
    }
    change.commit().await?;
    Ok(())
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    Ok(Json(all(&app.db).await?.iter().map(Root::answer).collect()))
}

pub async fn show(State(app): State<Shared>, Address(id): Address<i64>) -> Result<Json<Value>> {
    Ok(Json(one(&app.db, id).await?.answer()))
}

pub async fn create(
    State(app): State<Shared>,
    Json(typed): Json<Typed>,
) -> Result<(StatusCode, Json<Value>)> {
    let id = add(&app, &typed).await?;
    Ok((StatusCode::CREATED, Json(one(&app.db, id).await?.answer())))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HowToMove {
    move_files: bool,
}

pub async fn update(
    State(app): State<Shared>,
    Address(id): Address<i64>,
    Query(how): Query<HowToMove>,
    Json(typed): Json<Typed>,
) -> Result<Json<Value>> {
    if typed.id != 0 && typed.id != id {
        return Err(Error::bad("Id mismatch"));
    }
    if how.move_files {
        return Err(Error::bad(
            "Move the folder yourself first, then say where it is now.",
        ));
    }
    if !typed.path.trim().is_empty() {
        move_to(&app, id, &typed.path).await?;
    }
    change(&app, id, &typed).await?;
    Ok(Json(one(&app.db, id).await?.answer()))
}

pub async fn delete(State(app): State<Shared>, Address(id): Address<i64>) -> Result<Json<Value>> {
    remove(&app, id).await?;
    Ok(Json(json!({ "message": "Deleted" })))
}
