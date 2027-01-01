//! Authors and series whose new books are added by themselves.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::{Row, sqlite::SqliteRow};

use super::{
    add::{Added, Metadata, Request, add},
    find_owned, language, owned,
    shelf::{self, Kind},
};
use crate::{
    App, Shared, dates,
    db::get,
    edit,
    error::{Error, Result},
    json::utc_date,
    profiles,
    settings::Settings,
    text::sort_key,
};

impl Kind {
    fn followed(self) -> &'static str {
        match self {
            Self::Author => "MonitoredAuthors",
            Self::Series => "MonitoredSeries",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Followed {
    pub id: i64,
    pub kind: Kind,
    pub name: String,
    pub asin: Option<String>,
    pub region: String,
    pub language: String,
    pub profile: Option<i64>,
    pub created: String,
    pub updated: String,
    pub checked: Option<String>,
    pub succeeded: Option<String>,
    pub error: Option<String>,
}

fn read(kind: Kind, row: &SqliteRow) -> Followed {
    let word = kind.word();
    Followed {
        id: get(row, "Id"),
        kind,
        name: row.get(format!("{word}Name").as_str()),
        asin: row.get(format!("{word}Asin").as_str()),
        region: get(row, "Region"),
        language: get(row, "Language"),
        profile: get(row, "QualityProfileId"),
        created: get(row, "CreatedAt"),
        updated: get(row, "UpdatedAt"),
        checked: get(row, "LastCheckedAt"),
        succeeded: get(row, "LastSuccessfulSyncAt"),
        error: get(row, "LastError"),
    }
}

impl Followed {
    pub fn answer(&self) -> serde_json::Value {
        let word = if self.kind == Kind::Author {
            "author"
        } else {
            "series"
        };
        let date = |date: &Option<String>| date.as_deref().map(utc_date);
        let mut answer = serde_json::json!({
            "id": self.id,
            "region": self.region,
            "language": self.language,
            "qualityProfileId": self.profile,
            "createdAt": utc_date(&self.created),
            "updatedAt": utc_date(&self.updated),
            "lastCheckedAt": date(&self.checked),
            "lastSuccessfulSyncAt": date(&self.succeeded),
            "lastError": self.error,
        });
        answer[format!("{word}Name")] = self.name.clone().into();
        answer[format!("{word}Asin")] = self.asin.clone().into();
        answer
    }
}

/// As `NormalizeSeriesName`: no accents, no signs, single spaces.
fn key(name: &str) -> String {
    let clean: String = sort_key(name)
        .chars()
        .filter(|letter| letter.is_alphanumeric() || letter.is_whitespace())
        .collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub async fn all(app: &App, kind: Kind) -> Result<Vec<Followed>> {
    let rows = sqlx::query(&format!(
        "SELECT * FROM {} ORDER BY {}NameNormalized",
        kind.followed(),
        kind.word()
    ))
    .fetch_all(&app.db)
    .await?;
    Ok(rows.iter().map(|row| read(kind, row)).collect())
}

/// Without a region or language, any will do.
pub async fn find(
    app: &App,
    kind: Kind,
    name: &str,
    region: Option<&str>,
    language: Option<&str>,
) -> Result<Option<Followed>> {
    let name = key(name);
    let row = sqlx::query(&format!(
        "SELECT * FROM {} WHERE {}NameNormalized = ?1 AND (?2 IS NULL OR Region = ?2) AND (?3 IS NULL OR Language = ?3) ORDER BY Id LIMIT 1",
        kind.followed(),
        kind.word()
    ))
    .bind(name)
    .bind(region)
    .bind(language)
    .fetch_optional(&app.db)
    .await?;
    Ok(row.map(|row| read(kind, &row)))
}

pub async fn one(app: &App, kind: Kind, id: i64) -> Result<Followed> {
    let row = sqlx::query(&format!("SELECT * FROM {} WHERE Id = ?", kind.followed()))
        .bind(id)
        .fetch_optional(&app.db)
        .await?;
    row.map(|row| read(kind, &row)).ok_or_else(|| {
        Error::not_found(format!(
            "This {} is not followed.",
            kind.word().to_lowercase()
        ))
    })
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wish {
    pub name: String,
    pub asin: Option<String>,
    pub region: Option<String>,
    pub language: Option<String>,
    pub quality_profile_id: Option<i64>,
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sync {
    #[serde(rename = "addedCount")]
    pub added: usize,
    #[serde(rename = "existingCount")]
    pub existing: usize,
    #[serde(rename = "failedCount")]
    pub failed: usize,
    #[serde(rename = "errorMessage")]
    pub error: Option<String>,
}

impl Sync {
    pub fn text(&self) -> String {
        if let Some(error) = &self.error {
            return format!("The books could not be looked up: {error}");
        }
        let count = |count| crate::text::count(count, "book", "books");
        let failed = if self.failed > 0 {
            format!(
                " {} could not be added, which the log explains.",
                count(self.failed)
            )
        } else {
            String::new()
        };
        format!(
            "{} added. You had {} already.{failed}",
            count(self.added),
            self.existing
        )
    }
}

/// "all" is a language here too.
pub fn clean_language(text: Option<&str>, other: &str) -> String {
    let text = text
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(other);
    language(text).unwrap_or_else(|| "all".to_owned())
}

/// Starts to follow, or changes how. The books are not looked up yet.
pub async fn start(app: &App, kind: Kind, wish: &Wish) -> Result<Followed> {
    let name = wish.name.trim();
    if key(name).is_empty() {
        return Err(Error::bad(format!("{} name is required.", kind.word())));
    }
    let settings = Settings::load(&app.db).await?;
    let region = super::region(app, wish.region.as_deref()).await?;
    let language = clean_language(wish.language.as_deref(), &settings.default_search_language);
    let known = find(app, kind, name, Some(&region), Some(&language)).await?;
    let profile = match wish
        .quality_profile_id
        .or_else(|| known.as_ref().and_then(|known| known.profile))
    {
        Some(id) => edit::profile(app, id).await?,
        None => profiles::default_id(&app.db).await?.ok_or_else(|| {
            Error::bad("There is no quality profile. Make one in Settings, Quality Profiles.")
        })?,
    };
    let asin = wish
        .asin
        .as_deref()
        .map(|asin| {
            asin.chars()
                .filter(|letter| letter.is_alphanumeric())
                .collect::<String>()
                .to_uppercase()
        })
        .filter(|asin| !asin.is_empty());
    sqlx::query(&format!(
        "INSERT INTO {} ({word}Name, {word}NameNormalized, {word}Asin, Region, Language, QualityProfileId, CreatedAt, UpdatedAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
         ON CONFLICT ({word}NameNormalized, Region, Language) DO UPDATE SET {word}Name = ?1, {word}Asin = COALESCE(?3, {word}Asin),
            QualityProfileId = ?6, UpdatedAt = ?7",
        kind.followed(),
        word = kind.word()
    ))
    .bind(name)
    .bind(key(name))
    .bind(asin)
    .bind(&region)
    .bind(&language)
    .bind(profile)
    .bind(dates::now())
    .execute(&app.db)
    .await?;
    app.changed();
    find(app, kind, name, Some(&region), Some(&language))
        .await?
        .ok_or_else(|| Error::bad("It could not be followed."))
}

pub async fn set_profile(app: &App, kind: Kind, id: i64, profile: i64) -> Result<Followed> {
    let profile = edit::profile(app, profile).await?;
    sqlx::query(&format!(
        "UPDATE {} SET QualityProfileId = ?, UpdatedAt = ? WHERE Id = ?",
        kind.followed()
    ))
    .bind(profile)
    .bind(dates::now())
    .bind(id)
    .execute(&app.db)
    .await?;
    one(app, kind, id).await
}

/// The books stay. Only new ones are not added any more.
pub async fn stop(app: &App, kind: Kind, id: i64) -> Result<()> {
    one(app, kind, id).await?;
    sqlx::query(&format!("DELETE FROM {} WHERE Id = ?", kind.followed()))
        .bind(id)
        .execute(&app.db)
        .await?;
    app.changed();
    Ok(())
}

async fn add_all(app: &Shared, followed: &Followed) -> Result<(Sync, Option<String>)> {
    let kind = followed.kind;
    let word = kind.word().to_lowercase();
    let shelf = shelf::load(
        app,
        kind,
        &followed.name,
        &followed.region,
        followed.asin.clone(),
        true,
    )
    .await?;
    let shelf =
        shelf.ok_or_else(|| Error::not_found(format!("Audible does not know this {word}.")))?;
    let books = shelf::clean(app, shelf.books, Some(&followed.language)).await?;
    let mut library = owned(app).await?;
    let mut sync = Sync::default();
    for book in books {
        if book.is_podcast() || book.asin.is_empty() {
            continue;
        }
        if find_owned(&library, &book).is_some() {
            sync.existing += 1;
            continue;
        }
        let request = Request {
            metadata: Metadata::from(&book),
            quality_profile_id: followed.profile,
            source: if kind == Kind::Author {
                "AuthorMonitoring"
            } else {
                "SeriesMonitoring"
            },
            message: Some(format!(
                "Audiobook '{}' added automatically from monitored {word} '{}'",
                book.title, followed.name
            )),
            ..Request::default()
        };
        match add(app, &request).await {
            Ok(Added::New(_)) => {
                sync.added += 1;
                library = owned(app).await?;
            }
            Ok(Added::Known(_)) => sync.existing += 1,
            Err(error) => {
                tracing::warn!(
                    "\"{}\" by a followed {word} was not added: {}",
                    book.title,
                    error.message()
                );
                sync.failed += 1;
            }
        }
    }
    Ok((sync, shelf.entry.asin))
}

pub async fn sync(app: &Shared, followed: &Followed) -> Result<Sync> {
    let (sync, asin) = add_all(app, followed).await.unwrap_or_else(|error| {
        (
            Sync {
                error: Some(error.message().to_owned()),
                ..Sync::default()
            },
            None,
        )
    });
    let error = sync
        .error
        .as_deref()
        .map(|error| error.chars().take(2000).collect::<String>());
    sqlx::query(&format!(
        "UPDATE {} SET LastCheckedAt = ?1, UpdatedAt = ?1, LastError = ?2, LastSuccessfulSyncAt = CASE WHEN ?2 IS NULL THEN ?1 ELSE LastSuccessfulSyncAt END,
            {}Asin = COALESCE(?3, {}Asin) WHERE Id = ?4",
        followed.kind.followed(),
        followed.kind.word(),
        followed.kind.word()
    ))
    .bind(dates::now())
    .bind(error)
    .bind(asin)
    .bind(followed.id)
    .execute(&app.db)
    .await?;
    if sync.added > 0 || sync.error.is_some() {
        tracing::info!("{}: {}", followed.name, sync.text());
    }
    app.changed();
    Ok(sync)
}

/// Once a day for each, and never many at once.
pub async fn run(app: &Shared, kind: Kind) -> Result<()> {
    let day = Duration::from_secs(24 * 3600);
    let due: Vec<Followed> = all(app, kind)
        .await?
        .into_iter()
        .filter(|followed| {
            followed
                .checked
                .as_deref()
                .is_none_or(|at| dates::since(at).is_some_and(|age| age >= day))
        })
        .collect();
    for (place, followed) in due.iter().enumerate() {
        if place > 0 {
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
        sync(app, followed).await?;
    }
    Ok(())
}
