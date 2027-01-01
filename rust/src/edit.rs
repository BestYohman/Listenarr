//! Changing and removing books.

use std::path::{Path, PathBuf};

use axum::{
    Json,
    extract::{Path as Address, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::{
    App, Shared, dates,
    db::{get, list},
    error::{Error, Result},
    files, folders,
    history::{self, Event},
    library::{self, Series, identifiers_answer, normalize},
    paths, profiles,
};

/// What of a book is to change. What is left out stays as it is.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Change {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub authors: Option<Vec<String>>,
    pub image_url: Option<String>,
    pub publish_year: Option<String>,
    pub published_date: Option<String>,
    pub series: Option<String>,
    pub series_number: Option<String>,
    pub series_memberships: Option<Vec<SeriesChange>>,
    pub description: Option<String>,
    pub genres: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub narrators: Option<Vec<String>>,
    pub isbn: Option<Vec<String>>,
    pub asin: Option<String>,
    pub open_library_id: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub runtime: Option<i64>,
    pub edition: Option<String>,
    pub version: Option<String>,
    pub explicit: Option<bool>,
    pub abridged: Option<bool>,
    pub monitored: Option<bool>,
    pub base_path: Option<String>,
    pub quality: Option<String>,
    pub quality_profile_id: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SeriesChange {
    pub series_name: String,
    pub series_number: Option<String>,
    pub series_asin: Option<String>,
    pub is_primary: bool,
}

fn filled(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Each series once, and exactly one of them the main one.
pub fn clean_series(series: &[SeriesChange]) -> Vec<SeriesChange> {
    let mut clean: Vec<SeriesChange> = Vec::new();
    for item in series {
        let Some(name) = filled(Some(&item.series_name)) else {
            continue;
        };
        let item = SeriesChange {
            series_name: name,
            series_number: filled(item.series_number.as_deref()),
            series_asin: filled(item.series_asin.as_deref()),
            is_primary: item.is_primary,
        };
        if !clean.iter().any(|known| {
            known.series_name.to_lowercase() == item.series_name.to_lowercase()
                && known.series_number == item.series_number
        }) {
            clean.push(item);
        }
    }
    let main = clean.iter().position(|item| item.is_primary).unwrap_or(0);
    for (place, item) in clean.iter_mut().enumerate() {
        item.is_primary = place == main;
    }
    clean
}

pub async fn set_series(
    db: &mut SqliteConnection,
    book: i64,
    series: &[SeriesChange],
) -> Result<()> {
    let series = clean_series(series);
    sqlx::query("DELETE FROM AudiobookSeriesMemberships WHERE AudiobookId = ?")
        .bind(book)
        .execute(&mut *db)
        .await?;
    for (place, item) in series.iter().enumerate() {
        sqlx::query(
            "INSERT INTO AudiobookSeriesMemberships (AudiobookId, SeriesName, SeriesNumber, SeriesAsin, IsPrimary, SortOrder)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(book)
        .bind(&item.series_name)
        .bind(&item.series_number)
        .bind(&item.series_asin)
        .bind(item.is_primary)
        .bind(i64::try_from(place)?)
        .execute(&mut *db)
        .await?;
    }
    let main = series.iter().find(|item| item.is_primary);
    sqlx::query("UPDATE Audiobooks SET Series = ?, SeriesNumber = ? WHERE Id = ?")
        .bind(main.map(|item| &item.series_name))
        .bind(main.and_then(|item| item.series_number.as_ref()))
        .bind(book)
        .execute(db)
        .await?;
    Ok(())
}

/// Number -1 stands for the default profile.
pub async fn profile(app: &App, id: i64) -> Result<i64> {
    let profiles = profiles::all(&app.db).await?;
    if id == -1 {
        return profiles::default_id(&app.db)
            .await?
            .ok_or_else(|| Error::bad("There is no default quality profile."));
    }
    if profiles.contains_key(&id) {
        Ok(id)
    } else {
        Err(Error::bad(format!("Quality profile {id} does not exist.")))
    }
}

/// The identifiers that come from the fields of the book itself. Ones from a shop or a person are kept.
async fn sync_identifiers(
    db: &mut SqliteConnection,
    book: i64,
    region: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM AudiobookExternalIdentifiers WHERE AudiobookId = ? AND Source = 'Imported'",
    )
    .bind(book)
    .execute(&mut *db)
    .await?;
    let row = sqlx::query("SELECT Asin, Isbn, OpenLibraryId FROM Audiobooks WHERE Id = ?")
        .bind(book)
        .fetch_one(&mut *db)
        .await?;
    let own = [
        (
            "Asin",
            get::<Option<String>>(&row, "Asin")
                .into_iter()
                .collect::<Vec<_>>(),
        ),
        ("Isbn", list(get(&row, "Isbn")).unwrap_or_default()),
        (
            "OpenLibraryId",
            get::<Option<String>>(&row, "OpenLibraryId")
                .into_iter()
                .collect(),
        ),
    ];
    for (kind, values) in own {
        for value in values {
            let Some(normalized) = normalize(kind, &value) else {
                continue;
            };
            if kind != "Isbn" {
                // The field of the book names the main one.
                sqlx::query("UPDATE AudiobookExternalIdentifiers SET IsPrimary = (ValueNormalized = ?) WHERE AudiobookId = ? AND Type = ?")
                    .bind(&normalized)
                    .bind(book)
                    .bind(kind)
                    .execute(&mut *db)
                    .await?;
            }
            sqlx::query(
                "INSERT INTO AudiobookExternalIdentifiers (AudiobookId, Type, ValueRaw, ValueNormalized, Region, IsPrimary, Source,
                    CreatedAt, UpdatedAt)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, 'Imported', ?7, ?7 WHERE NOT EXISTS
                    (SELECT 1 FROM AudiobookExternalIdentifiers WHERE AudiobookId = ?1 AND Type = ?2 AND ValueNormalized = ?4)",
            )
            .bind(book)
            .bind(kind)
            .bind(value.trim())
            .bind(&normalized)
            .bind(region.filter(|_| kind == "Asin"))
            .bind(kind != "Isbn")
            .bind(dates::now())
            .execute(&mut *db)
            .await?;
        }
    }
    Ok(())
}

async fn series_of(db: &mut SqliteConnection, book: i64) -> Result<Vec<Series>> {
    let rows = sqlx::query(
        "SELECT * FROM AudiobookSeriesMemberships WHERE AudiobookId = ? ORDER BY SortOrder",
    )
    .bind(book)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|row| Series {
            id: get(row, "Id"),
            name: get(row, "SeriesName"),
            number: get(row, "SeriesNumber"),
            asin: get(row, "SeriesAsin"),
            is_primary: get(row, "IsPrimary"),
            order: get(row, "SortOrder"),
        })
        .collect())
}

/// Writes the fields of a book. The profile has to be checked before.
pub async fn write_change(
    db: &mut SqliteConnection,
    id: i64,
    change: &Change,
    region: &str,
) -> Result<()> {
    let words = |words: &Option<Vec<String>>| {
        words.as_ref().map(|words| {
            json!(
                words
                    .iter()
                    .map(|word| word.trim())
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
            )
            .to_string()
        })
    };
    // An empty text takes the value away.
    let text = |text: &Option<String>| text.as_deref().map(|text| text.trim().to_owned());
    for (column, value) in [
        ("Title", text(&change.title)),
        ("Subtitle", text(&change.subtitle)),
        ("Authors", words(&change.authors)),
        ("ImageUrl", text(&change.image_url)),
        ("PublishYear", text(&change.publish_year)),
        ("PublishedDate", text(&change.published_date)),
        ("Description", text(&change.description)),
        ("Genres", words(&change.genres)),
        ("Tags", words(&change.tags)),
        ("Narrators", words(&change.narrators)),
        ("Isbn", words(&change.isbn)),
        ("Asin", text(&change.asin)),
        ("OpenLibraryId", text(&change.open_library_id)),
        ("Publisher", text(&change.publisher)),
        ("Language", text(&change.language)),
        ("Edition", text(&change.edition)),
        ("Version", text(&change.version)),
        ("Quality", text(&change.quality)),
    ] {
        if let Some(value) = value {
            sqlx::query(&format!(
                "UPDATE Audiobooks SET {column} = nullif(?, '') WHERE Id = ?"
            ))
            .bind(value)
            .bind(id)
            .execute(&mut *db)
            .await?;
        }
    }
    for (column, value) in [
        ("Runtime", change.runtime),
        ("Explicit", change.explicit.map(i64::from)),
        ("Abridged", change.abridged.map(i64::from)),
        ("Monitored", change.monitored.map(i64::from)),
        ("QualityProfileId", change.quality_profile_id),
    ] {
        if let Some(value) = value {
            sqlx::query(&format!("UPDATE Audiobooks SET {column} = ? WHERE Id = ?"))
                .bind(value)
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
    }
    if let Some(series) = &change.series_memberships {
        set_series(db, id, series).await?;
    } else if change.series.is_some() || change.series_number.is_some() {
        let known = series_of(db, id).await?;
        let main = known.iter().find(|series| series.is_primary);
        let mut series: Vec<SeriesChange> = known
            .iter()
            .filter(|series| !series.is_primary)
            .map(as_change)
            .collect();
        series.insert(
            0,
            SeriesChange {
                series_name: change
                    .series
                    .clone()
                    .or_else(|| main?.name.clone())
                    .unwrap_or_default(),
                series_number: change
                    .series_number
                    .clone()
                    .or_else(|| main?.number.clone()),
                series_asin: main.and_then(|main| main.asin.clone()),
                is_primary: true,
            },
        );
        set_series(db, id, &series).await?;
    }
    if change.asin.is_some() || change.isbn.is_some() || change.open_library_id.is_some() {
        sync_identifiers(db, id, Some(region)).await?;
    }
    Ok(())
}

pub async fn change(app: &App, id: i64, change: &Change) -> Result<()> {
    library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let profile = match change.quality_profile_id {
        Some(id) => Some(profile(app, id).await?),
        None => None,
    };
    if let Some(asin) = change
        .asin
        .as_deref()
        .map(str::trim)
        .filter(|asin| !asin.is_empty())
        && normalize("Asin", asin).is_none()
    {
        return Err(Error::bad(format!(
            "\"{asin}\" is not an ASIN. It has ten letters and digits."
        )));
    }
    if let Some(new) = change
        .base_path
        .as_deref()
        .filter(|new| !new.trim().is_empty())
    {
        set_folder(app, id, new).await?;
    }
    let region = crate::settings::Settings::load(&app.db)
        .await?
        .default_search_region;
    let mut db = app.db.begin().await?;
    write_change(
        &mut db,
        id,
        &Change {
            quality_profile_id: profile,
            ..change.clone()
        },
        &region,
    )
    .await?;
    // A new profile can want a better copy, so the book does not wait for its next turn.
    if profile.is_some() || change.monitored == Some(true) {
        sqlx::query("UPDATE Audiobooks SET LastSearchTime = NULL WHERE Id = ?")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    db.commit().await?;
    app.changed();
    Ok(())
}

pub fn as_change(series: &Series) -> SeriesChange {
    SeriesChange {
        series_name: series.name.clone().unwrap_or_default(),
        series_number: series.number.clone(),
        series_asin: series.asin.clone(),
        is_primary: series.is_primary,
    }
}

/// Says that the files of a book are in another folder now. Nothing on the disk changes.
pub async fn set_folder(app: &App, id: i64, typed: &str) -> Result<()> {
    let new = paths::typed_folder(typed).map_err(Error::bad)?;
    let old: Option<String> = sqlx::query_scalar("SELECT BasePath FROM Audiobooks WHERE Id = ?")
        .bind(id)
        .fetch_one(&app.db)
        .await?;
    if old
        .as_deref()
        .is_some_and(|old| paths::is_same(Path::new(old), &new))
    {
        return Ok(());
    }
    let roots = folders::all(&app.db).await?;
    if folders::of(&roots, &new).is_none_or(|root| paths::is_same(root.folder(), &new)) {
        return Err(Error::bad(
            "The folder must be inside one of your library folders.",
        ));
    }
    if let Some(title) = taken_by(app, id, &new).await? {
        return Err(Error::conflict(format!(
            "\"{title}\" has this folder already."
        )));
    }
    let mut db = app.db.begin().await?;
    rewrite(&mut db, id, old.as_deref(), &new).await?;
    db.commit().await?;
    app.changed();
    Ok(())
}

/// The title of another book in that folder.
pub async fn taken_by(app: &App, id: i64, folder: &Path) -> Result<Option<String>> {
    let others: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT BasePath, Title FROM Audiobooks WHERE Id <> ? AND trim(coalesce(BasePath, '')) <> ''")
            .bind(id)
            .fetch_all(&app.db)
            .await?;
    Ok(others
        .into_iter()
        .find(|(path, _)| paths::is_same(Path::new(path), folder))
        .map(|(_, title)| title.unwrap_or_else(|| "Another book".to_owned())))
}

/// Changes every path of a book from its old folder to the new one.
pub async fn rewrite(
    db: &mut SqliteConnection,
    id: i64,
    old: Option<&str>,
    new: &Path,
) -> Result<()> {
    let moved = |path: &str| -> Option<PathBuf> {
        let old = Path::new(old.filter(|old| !old.trim().is_empty())?);
        let path = Path::new(path);
        paths::is_in(path, old).then(|| {
            path.components()
                .skip(old.components().count())
                .fold(new.to_path_buf(), |new, part| new.join(part))
        })
    };
    let file: Option<String> = sqlx::query_scalar("SELECT FilePath FROM Audiobooks WHERE Id = ?")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let file =
        file.map(|file| moved(&file).map_or(file, |file| file.to_string_lossy().into_owned()));
    sqlx::query("UPDATE Audiobooks SET BasePath = ?, FilePath = ? WHERE Id = ?")
        .bind(new.to_string_lossy())
        .bind(file)
        .bind(id)
        .execute(&mut *db)
        .await?;
    let own: Vec<(i64, String)> = sqlx::query_as(
        "SELECT Id, Path FROM AudiobookFiles WHERE AudiobookId = ? AND Path IS NOT NULL",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    for (file, path) in own {
        if let Some(path) = moved(&path) {
            files::set_path(db, file, &path).await?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HowToRemove {
    pub delete_files: bool,
    /// Also what else is in the folder of the book.
    pub delete_folder: bool,
}

#[derive(Debug, Default)]
pub struct Removed {
    pub files: usize,
    pub folder: Option<PathBuf>,
}

/// A cover that no other book uses.
async fn forget_cover(app: &App, id: i64) -> Result<()> {
    let image: Option<String> = sqlx::query_scalar(
        "SELECT ImageUrl FROM Audiobooks AS a WHERE Id = ? AND NOT EXISTS
            (SELECT 1 FROM Audiobooks AS b WHERE b.ImageUrl = a.ImageUrl AND b.Id <> a.Id)",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .flatten();
    if let Some(identifier) = image.as_deref().and_then(crate::images::identifier) {
        crate::images::forget(app, &identifier).await;
    }
    Ok(())
}

pub async fn remove(app: &App, id: i64, how: HowToRemove) -> Result<Removed> {
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let _turn = app.files_turn.lock().await;
    let removed = if how.delete_files || how.delete_folder {
        crate::disk::delete_book(app, &book, how.delete_folder).await?
    } else {
        Removed::default()
    };
    if let Err(error) = forget_cover(app, id).await {
        tracing::warn!(
            "The cover of a removed book is still there: {}",
            error.message()
        );
    }
    let title = book
        .text("Title")
        .unwrap_or_else(|| "Unknown Title".to_owned());
    let mut db = app.db.begin().await?;
    sqlx::query("DELETE FROM BlockedReleases WHERE AudiobookId = ?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM Audiobooks WHERE Id = ?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    history::add(
        &mut db,
        &Event {
            book_title: Some(title.clone()),
            event: "Deleted",
            message: Some(match (removed.files, &removed.folder) {
                (0, None) => "Deleted from library".to_owned(),
                (files, None) => format!(
                    "Deleted from library, with {}",
                    crate::text::count(files, "file", "files")
                ),
                (_, Some(folder)) => {
                    format!("Deleted from library, with its folder {}", folder.display())
                }
            }),
            source: "Library",
            ..Event::default()
        },
    )
    .await?;
    db.commit().await?;
    app.changed();
    Ok(removed)
}

pub async fn update(
    State(app): State<Shared>,
    Address(id): Address<i64>,
    Json(new): Json<Change>,
) -> Result<Json<Value>> {
    change(&app, id, &new).await?;
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok(Json(
        json!({ "message": "Audiobook updated successfully", "audiobook": library::details_answer(id, &book) }),
    ))
}

pub async fn delete(
    State(app): State<Shared>,
    Address(id): Address<i64>,
    Query(how): Query<HowToRemove>,
) -> Result<Json<Value>> {
    let removed = remove(&app, id, how).await?;
    Ok(Json(json!({
        "message": "Audiobook deleted successfully.",
        "id": id,
        "deletedFiles": removed.files,
        "deletedFolder": removed.folder,
        "warnings": [],
    })))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Many {
    pub ids: Vec<i64>,
    pub updates: Change,
    #[serde(flatten)]
    pub how: HowToRemove,
}

pub async fn update_many(State(app): State<Shared>, Json(many): Json<Many>) -> Result<Json<Value>> {
    if many.ids.is_empty() {
        return Err(Error::bad("No audiobook IDs provided"));
    }
    let mut results = Vec::new();
    for id in &many.ids {
        let problem = change(&app, *id, &many.updates)
            .await
            .err()
            .map(|error| error.message().to_owned());
        results.push(json!({ "id": id, "success": problem.is_none(), "errors": problem.into_iter().collect::<Vec<_>>() }));
    }
    Ok(Json(
        json!({ "message": "Bulk update completed", "results": results }),
    ))
}

pub async fn delete_many(State(app): State<Shared>, Json(many): Json<Many>) -> Result<Json<Value>> {
    if many.ids.is_empty() {
        return Err(Error::bad("No audiobook IDs provided"));
    }
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    for id in &many.ids {
        match remove(&app, *id, many.how).await {
            Ok(_) => done.push(*id),
            Err(error) => failed.push(json!({ "id": id, "error": error.message() })),
        }
    }
    Ok(Json(json!({
        "message": format!("Deleted {}", crate::text::count(done.len(), "audiobook", "audiobooks")),
        "deletedCount": done.len(),
        "ids": done,
        "errors": failed,
    })))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Identifiers {
    identifiers: Vec<IdentifierChange>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IdentifierChange {
    #[serde(rename = "type")]
    pub kind: String,
    pub value: String,
    pub region: Option<String>,
    pub is_primary: bool,
    pub source: Option<String>,
}

/// The shops of Audible.
pub const REGIONS: [(&str, &str); 11] = [
    ("us", "United States"),
    ("uk", "United Kingdom"),
    ("ca", "Canada"),
    ("au", "Australia"),
    ("de", "Germany"),
    ("fr", "France"),
    ("it", "Italy"),
    ("es", "Spain"),
    ("jp", "Japan"),
    ("in", "India"),
    ("br", "Brazil"),
];

fn region(text: Option<&str>) -> Option<String> {
    let text = text?.trim().to_lowercase();
    let text = if text == "gb" { "uk".to_owned() } else { text };
    REGIONS
        .iter()
        .any(|(code, _)| *code == text)
        .then_some(text)
}

pub async fn set_identifiers(app: &App, id: i64, new: &[IdentifierChange]) -> Result<()> {
    let known = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    if new.len() > 50 {
        return Err(Error::bad("Too many identifiers. The most is 50."));
    }
    let mut clean: Vec<(String, IdentifierChange)> = Vec::new();
    for item in new.iter().filter(|item| !item.value.trim().is_empty()) {
        let Some(value) = normalize(&item.kind, &item.value) else {
            return Err(Error::bad(format!(
                "\"{}\" is not one of those.",
                item.value.trim()
            )));
        };
        let item = IdentifierChange {
            region: region(item.region.as_deref()).filter(|_| item.kind == "Asin"),
            ..item.clone()
        };
        if clean.iter().any(|(known, other)| {
            *known == value && other.kind == item.kind && other.region == item.region
        }) {
            return Err(Error::bad(format!("{value} is there twice.")));
        }
        if item.is_primary
            && clean
                .iter()
                .any(|(_, other)| other.is_primary && other.kind == item.kind)
        {
            return Err(Error::bad("Only one of each kind can be the main one."));
        }
        clean.push((value, item));
    }
    for kind in ["Asin", "OpenLibraryId"] {
        if !clean
            .iter()
            .any(|(_, item)| item.kind == kind && item.is_primary)
            && let Some((_, first)) = clean.iter_mut().find(|(_, item)| item.kind == kind)
        {
            first.is_primary = true;
        }
    }
    let mut db = app.db.begin().await?;
    sqlx::query("DELETE FROM AudiobookExternalIdentifiers WHERE AudiobookId = ?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    for (value, item) in &clean {
        // Only what really came from a shop keeps saying so.
        let source = item.source.as_deref().filter(|source| {
            known.identifiers.iter().any(|known| {
                known.normalized == *value && known.kind == item.kind && known.source == **source
            })
        });
        sqlx::query(
            "INSERT INTO AudiobookExternalIdentifiers (AudiobookId, Type, ValueRaw, ValueNormalized, Region, IsPrimary, Source,
                CreatedAt, UpdatedAt) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        )
        .bind(id)
        .bind(&item.kind)
        .bind(item.value.trim())
        .bind(value)
        .bind(&item.region)
        .bind(item.is_primary)
        .bind(source.unwrap_or("Manual"))
        .bind(dates::now())
        .execute(&mut *db)
        .await?;
    }
    let main = |kind: &str| {
        clean
            .iter()
            .find(|(_, item)| item.kind == kind && item.is_primary)
            .map(|(value, _)| value.clone())
    };
    let isbns: Vec<&String> = clean
        .iter()
        .filter(|(_, item)| item.kind == "Isbn")
        .map(|(value, _)| value)
        .collect();
    sqlx::query("UPDATE Audiobooks SET Asin = ?, OpenLibraryId = ?, Isbn = ? WHERE Id = ?")
        .bind(main("Asin"))
        .bind(main("OpenLibraryId"))
        .bind(json!(isbns).to_string())
        .bind(id)
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    app.changed();
    Ok(())
}

pub async fn replace_identifiers(
    State(app): State<Shared>,
    Address(id): Address<i64>,
    Json(new): Json<Identifiers>,
) -> Result<Json<Value>> {
    set_identifiers(&app, id, &new.identifiers).await?;
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok(Json(json!({
        "message": "Audiobook identifiers updated successfully",
        "audiobook": { "id": id, "asin": book.text("Asin"), "isbn": book.words("Isbn"), "openLibraryId": book.text("OpenLibraryId") },
        "identifiers": identifiers_answer(&book.identifiers),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_one_main_series() {
        let series = |name: &str, main| SeriesChange {
            series_name: name.into(),
            is_primary: main,
            ..SeriesChange::default()
        };
        let clean = clean_series(&[
            series(" A ", false),
            series("", true),
            series("B", true),
            series("a", false),
            series("C", true),
        ]);
        let clean: Vec<_> = clean
            .iter()
            .map(|item| (item.series_name.as_str(), item.is_primary))
            .collect();
        assert_eq!(clean, [("A", false), ("B", true), ("C", false)]);
    }
}
