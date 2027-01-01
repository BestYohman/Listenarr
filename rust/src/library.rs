//! The books.

use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, State},
};
use futures_util::TryStreamExt;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{SqlitePool, sqlite::SqliteRow};
use time::{OffsetDateTime, macros::format_description};

use crate::{
    Shared,
    db::{get, list},
    error::{Error, Result},
    json::{date, object, utc_date},
    profiles,
    quality::{self, Audio, Status},
    text,
};

/// Queued, downloading, paused, being processed and waiting for the import.
const ACTIVE_DOWNLOADS: &str = "0, 1, 2, 5, 9";

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    pub id: i64,
    #[serde(rename = "seriesName", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "seriesNumber", skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(rename = "seriesAsin", skip_serializing_if = "Option::is_none")]
    pub asin: Option<String>,
    pub is_primary: bool,
    #[serde(rename = "sortOrder")]
    pub order: i64,
}

/// A book as the lists show it.
#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: i64,
    pub title: Option<String>,
    pub authors: Option<Vec<String>>,
    pub narrators: Option<Vec<String>>,
    pub publish_year: Option<String>,
    pub published_date: Option<String>,
    pub added: Option<String>,
    pub series: Option<String>,
    pub series_number: Option<String>,
    #[serde(rename = "seriesMemberships", skip_serializing_if = "Vec::is_empty")]
    pub memberships: Vec<Series>,
    pub genres: Option<Vec<String>>,
    pub asin: Option<String>,
    pub asin_region: Option<String>,
    #[serde(rename = "brokenReasons")]
    pub broken: Vec<&'static str>,
    pub open_library_id: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub runtime: Option<i64>,
    pub edition: Option<String>,
    #[serde(rename = "imageUrl")]
    pub image: Option<String>,
    pub monitored: bool,
    pub base_path: Option<String>,
    pub file_path: Option<String>,
    pub file_size: Option<i64>,
    pub file_count: usize,
    pub quality: Option<String>,
    #[serde(rename = "qualityProfileId")]
    pub profile_id: Option<i64>,
    pub author_asins: Option<Vec<String>>,
    pub wanted: bool,
    pub status: Status,
}

impl Book {
    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or("Unknown title")
    }

    pub fn author(&self) -> String {
        self.authors
            .as_ref()
            .map(|authors| authors.join(", "))
            .filter(|authors| !authors.is_empty())
            .unwrap_or_else(|| "Unknown author".to_owned())
    }
}

fn is_blank(text: Option<&str>) -> bool {
    text.is_none_or(|text| text.trim().is_empty())
}

/// Why Audible cannot be asked for a book. As in `BrokenBookRules.cs`.
fn why_broken(
    title: Option<&str>,
    authors: Option<&[String]>,
    asin: Option<&str>,
    region: Option<&str>,
) -> Vec<&'static str> {
    let mut reasons = Vec::new();
    if is_blank(title) {
        reasons.push("missing_title");
    }
    if authors.is_none_or(|authors| authors.iter().all(|author| author.trim().is_empty())) {
        reasons.push("missing_author");
    }
    match asin.map(str::trim).filter(|asin| !asin.is_empty()) {
        None => reasons.push("missing_asin"),
        Some(asin)
            if asin.len() != 10 || !asin.bytes().all(|letter| letter.is_ascii_alphanumeric()) =>
        {
            reasons.push("invalid_asin");
        }
        Some(_) if is_blank(region) => reasons.push("missing_region"),
        Some(_) => {}
    }
    reasons
}

fn series(row: &SqliteRow) -> Series {
    Series {
        id: get(row, "Id"),
        name: get(row, "SeriesName"),
        number: get(row, "SeriesNumber"),
        asin: get(row, "SeriesAsin"),
        is_primary: get(row, "IsPrimary"),
        order: get(row, "SortOrder"),
    }
}

/// The files of every book.
async fn files_by_book(db: &SqlitePool) -> Result<HashMap<i64, Vec<Audio>>> {
    let mut files: HashMap<i64, Vec<Audio>> = HashMap::new();
    let mut rows = sqlx::query(
        "SELECT AudiobookId, Codec, Container, Format, Bitrate, Path FROM AudiobookFiles ORDER BY Id",
    ).fetch(db);
    while let Some(row) = rows.try_next().await? {
        files
            .entry(get(&row, "AudiobookId"))
            .or_default()
            .push(Audio {
                codec: get(&row, "Codec"),
                container: get(&row, "Container"),
                format: get(&row, "Format"),
                bitrate: get(&row, "Bitrate"),
                path: get(&row, "Path"),
            });
    }
    Ok(files)
}

async fn series_by_book(db: &SqlitePool) -> Result<HashMap<i64, Vec<Series>>> {
    let mut memberships: HashMap<i64, Vec<Series>> = HashMap::new();
    let mut rows = sqlx::query(
        "SELECT * FROM AudiobookSeriesMemberships ORDER BY IsPrimary DESC, SortOrder, Id",
    )
    .fetch(db);
    while let Some(row) = rows.try_next().await? {
        memberships
            .entry(get(&row, "AudiobookId"))
            .or_default()
            .push(series(&row));
    }
    Ok(memberships)
}

/// The ASINs of every book with their regions. The main one of each book comes first.
async fn asins_by_book(db: &SqlitePool) -> Result<HashMap<i64, Vec<(String, Option<String>)>>> {
    let mut asins: HashMap<i64, Vec<(String, Option<String>)>> = HashMap::new();
    let mut rows = sqlx::query(
        "SELECT AudiobookId, ValueNormalized, Region FROM AudiobookExternalIdentifiers
         WHERE Type = 'Asin' ORDER BY IsPrimary DESC, Id",
    )
    .fetch(db);
    while let Some(row) = rows.try_next().await? {
        asins
            .entry(get(&row, "AudiobookId"))
            .or_default()
            .push((get(&row, "ValueNormalized"), get(&row, "Region")));
    }
    Ok(asins)
}

pub async fn all(db: &SqlitePool) -> Result<Vec<Book>> {
    let profiles = profiles::all(db).await?;
    let downloading: HashSet<i64> = sqlx::query_scalar(&format!(
        "SELECT DISTINCT AudiobookId FROM Downloads WHERE AudiobookId IS NOT NULL AND Status IN ({ACTIVE_DOWNLOADS})"
    ))
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let files = files_by_book(db).await?;
    let mut memberships = series_by_book(db).await?;
    let asins = asins_by_book(db).await?;
    let mut rows = sqlx::query(
        "SELECT Id, Title, Authors, Narrators, PublishYear, PublishedDate, Added, Series, SeriesNumber, Genres, Asin,
                OpenLibraryId, Publisher, Language, Runtime, Edition, ImageUrl, Monitored, BasePath, FilePath,
                FileSize, Quality, QualityProfileId, AuthorAsins
         FROM Audiobooks",
    )
    .fetch(db);
    let mut books = Vec::new();
    while let Some(row) = rows.try_next().await? {
        let row = &row;
        books.push({
            let id: i64 = get(row, "Id");
            let title: Option<String> = get(row, "Title");
            let authors = list(get(row, "Authors"));
            let asin: Option<String> = get(row, "Asin");
            let own = files.get(&id).map(Vec::as_slice).unwrap_or_default();
            let file_path: Option<String> = get(row, "FilePath");
            let has_file = !own.is_empty() || !is_blank(file_path.as_deref());
            let known = asins.get(&id).map(Vec::as_slice).unwrap_or_default();
            let main = known.first();
            let pinned: Option<String> = get(row, "Quality");
            let profile_id: Option<i64> = get(row, "QualityProfileId");
            let monitored: bool = get(row, "Monitored");
            Book {
                id,
                broken: why_broken(
                    title.as_deref(),
                    authors.as_deref(),
                    main.map(|(asin, _)| asin.as_str()).or(asin.as_deref()),
                    main.and_then(|(_, region)| region.as_deref()),
                ),
                asin_region: asin.as_ref().and_then(|asin| {
                    let asin = asin.trim().to_uppercase();
                    known
                        .iter()
                        .find(|(known, region)| *known == asin && region.is_some())?
                        .1
                        .clone()
                }),
                status: quality::status(
                    downloading.contains(&id),
                    has_file,
                    pinned.as_deref(),
                    profile_id.and_then(|id| profiles.get(&id)),
                    own,
                ),
                wanted: monitored && !has_file,
                title,
                authors,
                narrators: list(get(row, "Narrators")),
                publish_year: get(row, "PublishYear"),
                published_date: get(row, "PublishedDate"),
                added: get::<Option<String>>(row, "Added").as_deref().map(utc_date),
                series: get(row, "Series"),
                series_number: get(row, "SeriesNumber"),
                memberships: memberships.remove(&id).unwrap_or_default(),
                genres: list(get(row, "Genres")),
                asin,
                open_library_id: get(row, "OpenLibraryId"),
                publisher: get(row, "Publisher"),
                language: get(row, "Language"),
                runtime: get(row, "Runtime"),
                edition: get(row, "Edition"),
                image: get(row, "ImageUrl"),
                monitored,
                base_path: get(row, "BasePath"),
                file_path,
                file_size: get(row, "FileSize"),
                file_count: own.len(),
                quality: pinned,
                profile_id,
                author_asins: list(get(row, "AuthorAsins")),
            }
        });
    }
    books.sort_by_cached_key(|book| (book.title.as_deref().map(text::sort_key), book.id));
    Ok(books)
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Book>>> {
    Ok(Json(all(&app.db).await?))
}

#[derive(Clone, Debug)]
pub struct File {
    pub id: i64,
    pub path: Option<String>,
    pub size: Option<i64>,
    pub seconds: Option<f64>,
    pub format: Option<String>,
    pub container: Option<String>,
    pub codec: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub source: Option<String>,
    pub created: String,
}

#[derive(Clone, Debug)]
pub struct Identifier {
    pub id: i64,
    pub kind: &'static str,
    pub value: String,
    pub normalized: String,
    pub region: Option<String>,
    pub is_primary: bool,
    pub source: String,
    pub created: String,
    pub updated: String,
}

/// Everything about one book.
pub struct Details {
    pub row: SqliteRow,
    pub series: Vec<Series>,
    pub files: Vec<File>,
    pub identifiers: Vec<Identifier>,
}

impl Details {
    pub fn text(&self, column: &str) -> Option<String> {
        get(&self.row, column)
    }

    pub fn words(&self, column: &str) -> Option<Vec<String>> {
        list(get(&self.row, column))
    }

    pub fn is_wanted(&self) -> bool {
        get(&self.row, "Monitored")
            && self.files.is_empty()
            && is_blank(self.text("FilePath").as_deref())
    }
}

const KINDS: [&str; 3] = ["Asin", "Isbn", "OpenLibraryId"];
const SOURCES: [&str; 3] = ["Provider", "Imported", "Manual"];

fn place(name: &str, names: &[&str]) -> usize {
    names
        .iter()
        .position(|known| *known == name)
        .unwrap_or(names.len())
}

fn is_isbn(text: &str) -> bool {
    let digit = |letter: u8| u32::from(letter - b'0');
    let bytes = text.as_bytes();
    match bytes.len() {
        10 => {
            let (body, last) = bytes.split_at(9);
            let last = match last[0] {
                b'X' => 10,
                last if last.is_ascii_digit() => digit(last),
                _ => return false,
            };
            body.iter().all(u8::is_ascii_digit) && {
                let sum: u32 = body
                    .iter()
                    .zip((2..=10).rev())
                    .map(|(letter, weight)| digit(*letter) * weight)
                    .sum();
                (sum + last).is_multiple_of(11)
            }
        }
        13 if bytes.iter().all(u8::is_ascii_digit) => {
            let weights = [1, 3].into_iter().cycle();
            let sum: u32 = bytes
                .iter()
                .zip(weights)
                .map(|(letter, weight)| digit(*letter) * weight)
                .sum();
            sum.is_multiple_of(10)
        }
        _ => false,
    }
}

/// As `AudiobookIdentifierNormalizer.cs` writes it, or `None` when it is not one.
pub fn normalize(kind: &str, value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let letters: String = value
        .chars()
        .filter(|letter| letter.is_alphanumeric())
        .collect::<String>()
        .to_uppercase();
    match kind {
        "Asin" => (letters.chars().count() == 10).then_some(letters),
        "Isbn" => is_isbn(&letters).then_some(letters),
        _ => {
            let last = value
                .trim_matches('/')
                .rsplit('/')
                .find(|part| !part.is_empty())?;
            Some(last.trim().to_uppercase())
        }
    }
}

/// What is stored, and what older books only have in their own fields. As in `AudiobookIdentifierMapper.cs`.
fn identifiers(stored: Vec<Identifier>, row: &SqliteRow) -> Vec<Identifier> {
    let now = OffsetDateTime::now_utc()
        .format(format_description!(
            "[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:7]"
        ))
        .unwrap_or_default();
    let mut all = stored;
    all.sort_by_cached_key(|item| {
        let source = place(&item.source, &SOURCES);
        (
            place(item.kind, &KINDS),
            !item.is_primary,
            source == 1,
            source,
            item.normalized.clone(),
        )
    });
    let own = [
        (
            "Asin",
            get::<Option<String>>(row, "Asin")
                .into_iter()
                .collect::<Vec<_>>(),
        ),
        ("Isbn", list(get(row, "Isbn")).unwrap_or_default()),
        (
            "OpenLibraryId",
            get::<Option<String>>(row, "OpenLibraryId")
                .into_iter()
                .collect(),
        ),
    ];
    for (kind, values) in own {
        for value in values {
            if let Some(normalized) = normalize(kind, &value) {
                all.push(Identifier {
                    id: 0,
                    kind,
                    value: value.trim().to_owned(),
                    normalized,
                    region: None,
                    is_primary: kind != "Isbn",
                    source: "Imported".to_owned(),
                    created: utc_date(&now),
                    updated: utc_date(&now),
                });
            }
        }
    }
    let mut kept: Vec<Identifier> = Vec::new();
    for item in all {
        let same = |known: &&Identifier| {
            known.kind == item.kind && known.normalized.eq_ignore_ascii_case(&item.normalized)
        };
        let is_known = kept
            .iter()
            .filter(same)
            .any(|known| item.source == "Imported" || known.region == item.region);
        if !item.normalized.trim().is_empty() && !is_known {
            kept.push(item);
        }
    }
    kept.sort_by_cached_key(|item| {
        (
            place(item.kind, &KINDS),
            !item.is_primary,
            place(&item.source, &SOURCES),
            item.normalized.clone(),
        )
    });
    kept
}

pub async fn details(db: &SqlitePool, id: i64) -> Result<Option<Details>> {
    let Some(row) = sqlx::query("SELECT * FROM Audiobooks WHERE Id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?
    else {
        return Ok(None);
    };
    let series = sqlx::query(
        "SELECT * FROM AudiobookSeriesMemberships WHERE AudiobookId = ? ORDER BY IsPrimary DESC, SortOrder, Id",
    )
    .bind(id)
    .fetch_all(db)
    .await?
    .iter()
    .map(series)
    .collect();
    let files = sqlx::query("SELECT * FROM AudiobookFiles WHERE AudiobookId = ? ORDER BY Id")
        .bind(id)
        .fetch_all(db)
        .await?
        .iter()
        .map(|row| File {
            id: get(row, "Id"),
            path: get(row, "Path"),
            size: get(row, "Size"),
            seconds: get(row, "DurationSeconds"),
            format: get(row, "Format"),
            container: get(row, "Container"),
            codec: get(row, "Codec"),
            bitrate: get(row, "Bitrate"),
            sample_rate: get(row, "SampleRate"),
            channels: get(row, "Channels"),
            source: get(row, "Source"),
            created: date(get(row, "CreatedAt")),
        })
        .collect();
    let stored =
        sqlx::query("SELECT * FROM AudiobookExternalIdentifiers WHERE AudiobookId = ? ORDER BY Id")
            .bind(id)
            .fetch_all(db)
            .await?
            .iter()
            .filter_map(|row| {
                let kind: String = get(row, "Type");
                let raw: String = get(row, "ValueRaw");
                let normalized: String = get(row, "ValueNormalized");
                Some(Identifier {
                    id: get(row, "Id"),
                    kind: KINDS.into_iter().find(|known| *known == kind)?,
                    value: if raw.trim().is_empty() {
                        normalized.clone()
                    } else {
                        raw
                    },
                    normalized,
                    region: get(row, "Region"),
                    is_primary: get(row, "IsPrimary"),
                    source: get(row, "Source"),
                    created: date(get(row, "CreatedAt")),
                    updated: date(get(row, "UpdatedAt")),
                })
            })
            .collect();
    Ok(Some(Details {
        identifiers: identifiers(stored, &row),
        row,
        series,
        files,
    }))
}

pub fn identifiers_answer(identifiers: &[Identifier]) -> Value {
    identifiers
        .iter()
        .map(|item| {
            object([
                ("id", item.id.into()),
                ("type", item.kind.into()),
                ("value", item.value.clone().into()),
                ("valueNormalized", item.normalized.clone().into()),
                ("region", item.region.clone().into()),
                ("isPrimary", item.is_primary.into()),
                ("source", item.source.clone().into()),
                ("createdAt", item.created.clone().into()),
                ("updatedAt", item.updated.clone().into()),
            ])
        })
        .collect()
}

pub async fn show(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let book = details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok(Json(details_answer(id, &book)))
}

pub fn details_answer(id: i64, book: &Details) -> Value {
    let text = |column| Value::from(book.text(column));
    let words = |column| Value::from(book.words(column));
    let number = |column| Value::from(get::<Option<i64>>(&book.row, column));
    let flag = |column| Value::from(get::<bool>(&book.row, column));
    let files = book
        .files
        .iter()
        .map(|file| {
            object([
                ("id", file.id.into()),
                ("path", file.path.clone().into()),
                ("size", file.size.into()),
                (
                    "durationSeconds",
                    file.seconds.map_or(Value::Null, whole_when_whole),
                ),
                ("format", file.format.clone().into()),
                ("container", file.container.clone().into()),
                ("codec", file.codec.clone().into()),
                ("bitrate", file.bitrate.into()),
                ("sampleRate", file.sample_rate.into()),
                ("channels", file.channels.into()),
                ("source", file.source.clone().into()),
                ("createdAt", file.created.clone().into()),
            ])
        })
        .collect();
    object([
        ("id", id.into()),
        ("title", text("Title")),
        ("subtitle", text("Subtitle")),
        ("authors", words("Authors")),
        ("narrators", words("Narrators")),
        ("description", text("Description")),
        ("genres", words("Genres")),
        (
            "isbn",
            book.words("Isbn")
                .and_then(|isbns| isbns.into_iter().next())
                .into(),
        ),
        ("isbns", words("Isbn")),
        ("asin", text("Asin")),
        ("openLibraryId", text("OpenLibraryId")),
        ("identifiers", identifiers_answer(&book.identifiers)),
        ("imageUrl", text("ImageUrl")),
        ("publishYear", text("PublishYear")),
        ("publisher", text("Publisher")),
        ("language", text("Language")),
        ("filePath", text("FilePath")),
        ("fileSize", number("FileSize")),
        ("basePath", text("BasePath")),
        ("runtime", number("Runtime")),
        ("edition", text("Edition")),
        ("version", text("Version")),
        ("explicit", flag("Explicit")),
        ("abridged", flag("Abridged")),
        ("monitored", flag("Monitored")),
        ("quality", text("Quality")),
        ("qualityProfileId", number("QualityProfileId")),
        ("authorAsins", words("AuthorAsins")),
        ("series", text("Series")),
        ("seriesNumber", text("SeriesNumber")),
        ("publishedDate", text("PublishedDate")),
        ("added", book.text("Added").as_deref().map(utc_date).into()),
        ("seriesMemberships", json!(book.series)),
        ("tags", words("Tags")),
        ("files", files),
        ("wanted", book.is_wanted().into()),
    ])
}

/// The same book in the form that it has in a list of itself, such as when it is found by its number.
pub fn plain_answer(id: i64, book: &Details) -> Value {
    let Value::Object(details) = details_answer(id, book) else {
        return Value::Null;
    };
    let names = [
        "id",
        "title",
        "subtitle",
        "authors",
        "authorAsins",
        "imageUrl",
        "publishYear",
        "publishedDate",
        "series",
        "seriesNumber",
        "description",
        "added",
        "genres",
        "tags",
        "narrators",
        "isbn",
        "asin",
        "externalIdentifiers",
        "openLibraryId",
        "publisher",
        "language",
        "runtime",
        "edition",
        "version",
        "explicit",
        "abridged",
        "monitored",
        "filePath",
        "fileSize",
        "basePath",
        "quality",
        "qualityProfileId",
    ];
    let numbers: Vec<Value> = book
        .identifiers
        .iter()
        .filter(|number| number.id > 0)
        .map(|number| {
            object([
                ("id", number.id.into()),
                ("audiobookId", id.into()),
                ("type", number.kind.into()),
                ("valueRaw", number.value.clone().into()),
                ("valueNormalized", number.normalized.clone().into()),
                ("region", number.region.clone().into()),
                ("isPrimary", number.is_primary.into()),
                ("source", number.source.clone().into()),
                ("createdAt", number.created.clone().into()),
                ("updatedAt", number.updated.clone().into()),
            ])
        })
        .collect();
    let value = |name: &str| match name {
        "isbn" => details.get("isbns").cloned(),
        "externalIdentifiers" => (!numbers.is_empty()).then(|| numbers.clone().into()),
        name => details.get(name).cloned(),
    };
    Value::Object(
        names
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), value(name)?)))
            .collect(),
    )
}

/// C# writes 7200 where Rust would write 7200.0.
#[allow(clippy::cast_possible_truncation)]
fn whole_when_whole(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

pub async fn identifiers_of(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let book = details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    Ok(Json(
        json!({ "audiobookId": id, "identifiers": identifiers_answer(&book.identifiers) }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_an_isbn() {
        for (text, expected) in [
            ("9780306406157", true),
            ("9780306406158", false),
            ("0306406152", true),
            ("080442957X", true),
            ("0306406153", false),
            ("030640615", false),
            ("éééééééééé", false),
        ] {
            assert_eq!(is_isbn(text), expected, "{text}");
        }
    }

    #[test]
    fn normalizes_identifiers() {
        assert_eq!(
            normalize("Asin", " b0-test 0001").as_deref(),
            Some("B0TEST0001")
        );
        assert_eq!(normalize("Asin", "BAD-1"), None);
        assert_eq!(
            normalize("OpenLibraryId", "https://openlibrary.org/books/ol12m/").as_deref(),
            Some("OL12M")
        );
    }
}
