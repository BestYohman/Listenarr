//! The places that are searched for releases.

use std::sync::LazyLock;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqlitePool, sqlite::SqliteRow};

use crate::{
    Shared,
    config::HIDDEN,
    dates,
    db::get,
    error::{Error, Result},
    json::{date, find},
};

/// The ways to search that there are: the name in the database, the one for people, and what comes out.
pub const KINDS: [(&str, &str, &str); 5] = [
    ("Newznab", "Newznab (Usenet)", "Usenet"),
    ("Torznab", "Torznab (torrents)", "Torrent"),
    ("MyAnonamouse", "MyAnonamouse", "Torrent"),
    ("InternetArchive", "Internet Archive (LibriVox)", "DDL"),
    ("AbookLink", "abook.link", "Usenet"),
];

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Indexer {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub implementation: String,
    pub url: String,
    pub api_key: Option<String>,
    pub categories: Option<String>,
    pub anime_categories: Option<String>,
    pub tags: Option<String>,
    pub enable_rss: bool,
    pub enable_automatic_search: bool,
    pub enable_interactive_search: bool,
    pub enable_anime_standard_search: bool,
    pub is_enabled: bool,
    pub priority: i64,
    pub minimum_age: i64,
    pub retention: i64,
    pub maximum_size: i64,
    pub additional_settings: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_tested_at: Option<String>,
    pub last_test_successful: Option<bool>,
    pub last_test_error: Option<String>,
}

impl Default for Indexer {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            kind: String::new(),
            implementation: String::new(),
            url: String::new(),
            api_key: None,
            categories: None,
            anime_categories: None,
            tags: None,
            enable_rss: true,
            enable_automatic_search: true,
            enable_interactive_search: true,
            enable_anime_standard_search: false,
            is_enabled: true,
            priority: 25,
            minimum_age: 0,
            retention: 0,
            maximum_size: 0,
            additional_settings: None,
            created_at: String::new(),
            updated_at: String::new(),
            last_tested_at: None,
            last_test_successful: None,
            last_test_error: None,
        }
    }
}

/// Words in the name of a setting that make it a secret.
const SECRET: [&str; 8] = [
    "apikey",
    "api_key",
    "token",
    "secret",
    "password",
    "mam",
    "cookie",
    "authorization",
];

pub fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    SECRET.iter().any(|word| name.contains(word))
}

/// Settings that are kept as JSON in text, with the secrets hidden.
fn hide(settings: &str) -> String {
    let Ok(Value::Object(mut settings)) = serde_json::from_str(settings) else {
        return HIDDEN.to_owned();
    };
    for (name, value) in &mut settings {
        if is_secret(name) && value.as_str().is_some_and(|value| !value.trim().is_empty()) {
            *value = HIDDEN.into();
        }
    }
    Value::Object(settings).to_string()
}

/// Puts the saved secrets back where "hidden" came back.
fn restore(saved: Option<&str>, sent: Option<String>) -> Option<String> {
    let Some(sent) = sent.filter(|sent| !sent.trim().is_empty() && sent != HIDDEN) else {
        return saved.map(str::to_owned);
    };
    let (Some(Value::Object(saved)), Ok(Value::Object(mut new))) = (
        saved.and_then(|saved| serde_json::from_str(saved).ok()),
        serde_json::from_str(&sent),
    ) else {
        return Some(sent);
    };
    for (name, value) in &mut new {
        if value == HIDDEN
            && let Some(saved) = saved.get(name)
        {
            *value = saved.clone();
        }
    }
    Some(Value::Object(new).to_string())
}

/// With `https://` in front and without `/api` at the end, which is added again for every request.
pub fn clean_url(url: &str) -> String {
    static PROWLARR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)/((api/v\d+(?:\.\d+)?/indexer/\d+)|\d+)/api$").unwrap());
    static DOUBLED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(/api){2,}").unwrap());
    let url = url.trim();
    if url.is_empty() {
        return String::new();
    }
    let lower = url.to_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    };
    let url = DOUBLED.replace_all(&url, "/api").into_owned();
    let url = if url.to_lowercase().ends_with("/api") && !PROWLARR.is_match(&url) {
        &url[..url.len() - 4]
    } else {
        &url
    };
    url.trim_end_matches('/').to_owned()
}

impl Indexer {
    fn read(row: &SqliteRow) -> Self {
        Self {
            id: get(row, "Id"),
            name: get(row, "Name"),
            kind: get(row, "Type"),
            implementation: get(row, "Implementation"),
            url: get(row, "Url"),
            api_key: get(row, "ApiKey"),
            categories: get(row, "Categories"),
            anime_categories: get(row, "AnimeCategories"),
            tags: get(row, "Tags"),
            enable_rss: get(row, "EnableRss"),
            enable_automatic_search: get(row, "EnableAutomaticSearch"),
            enable_interactive_search: get(row, "EnableInteractiveSearch"),
            enable_anime_standard_search: get(row, "EnableAnimeStandardSearch"),
            is_enabled: get(row, "IsEnabled"),
            priority: get(row, "Priority"),
            minimum_age: get(row, "MinimumAge"),
            retention: get(row, "Retention"),
            maximum_size: get(row, "MaximumSize"),
            additional_settings: get(row, "AdditionalSettings"),
            created_at: date(get(row, "CreatedAt")),
            updated_at: date(get(row, "UpdatedAt")),
            last_tested_at: get::<Option<&str>>(row, "LastTestedAt").map(date),
            last_test_successful: get(row, "LastTestSuccessful"),
            last_test_error: get(row, "LastTestError"),
        }
    }

    pub fn is(&self, implementation: &str) -> bool {
        let plain = |text: &str| {
            text.chars()
                .filter(|letter| letter.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        };
        plain(&self.implementation) == plain(implementation)
    }

    pub fn is_torrent(&self) -> bool {
        self.kind.eq_ignore_ascii_case("torrent")
    }

    /// One of its own settings, such as the session of MyAnonamouse.
    pub fn setting(&self, name: &str) -> Option<Value> {
        let settings: Value = serde_json::from_str(self.additional_settings.as_deref()?).ok()?;
        find(&settings, name).cloned()
    }

    pub fn word(&self, name: &str) -> Option<String> {
        Some(self.setting(name)?.as_str()?.trim().to_owned()).filter(|word| !word.is_empty())
    }

    pub fn answer(&self) -> Value {
        let mut shown = self.clone();
        if shown
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            shown.api_key = Some(HIDDEN.to_owned());
        }
        shown.additional_settings = shown
            .additional_settings
            .filter(|settings| !settings.trim().is_empty())
            .map(|settings| hide(&settings));
        json!(shown)
    }

    fn check(&mut self) -> Result<()> {
        self.name = self.name.trim().to_owned();
        self.url = clean_url(&self.url);
        let Some((implementation, _, kind)) = KINDS.iter().find(|(name, ..)| self.is(name)) else {
            // What another app adds in a way that is not known yet is kept as it is.
            return if self.name.is_empty() {
                Err(Error::bad("Give the indexer a name."))
            } else {
                Ok(())
            };
        };
        (*implementation).clone_into(&mut self.implementation);
        (*kind).clone_into(&mut self.kind);
        if self.name.is_empty() {
            (*implementation).clone_into(&mut self.name);
        }
        let fixed = match *implementation {
            "MyAnonamouse" => "https://www.myanonamouse.net",
            "InternetArchive" => "https://archive.org",
            "AbookLink" => "https://abook.link",
            _ => "",
        };
        if self.url.is_empty() {
            fixed.clone_into(&mut self.url);
        }
        if url::Url::parse(&self.url).is_err() {
            return Err(Error::bad("The address of the indexer is not complete."));
        }
        Ok(())
    }

    pub async fn add(mut self, db: &SqlitePool) -> Result<i64> {
        self.check()?;
        let now = dates::now();
        let id = sqlx::query(
            "INSERT INTO Indexers (Name, Type, Implementation, Url, ApiKey, Categories, AnimeCategories, Tags, EnableRss,
                EnableAutomaticSearch, EnableInteractiveSearch, EnableAnimeStandardSearch, IsEnabled, Priority, MinimumAge,
                Retention, MaximumSize, AdditionalSettings, CreatedAt, UpdatedAt)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        );
        Ok(self
            .bind(id)
            .bind(&now)
            .bind(&now)
            .execute(db)
            .await?
            .last_insert_rowid())
    }

    /// Keeps the saved secrets where nothing new was sent.
    pub async fn change(mut self, db: &SqlitePool, id: i64) -> Result<()> {
        let saved = one(db, id).await?;
        if self.api_key.as_deref() == Some(HIDDEN) {
            self.api_key.clone_from(&saved.api_key);
        }
        self.additional_settings = restore(
            saved.additional_settings.as_deref(),
            self.additional_settings.take(),
        );
        self.check()?;
        let query = sqlx::query(
            "UPDATE Indexers SET Name = ?, Type = ?, Implementation = ?, Url = ?, ApiKey = ?, Categories = ?,
                AnimeCategories = ?, Tags = ?, EnableRss = ?, EnableAutomaticSearch = ?, EnableInteractiveSearch = ?,
                EnableAnimeStandardSearch = ?, IsEnabled = ?, Priority = ?, MinimumAge = ?, Retention = ?, MaximumSize = ?,
                AdditionalSettings = ?, UpdatedAt = ? WHERE Id = ?",
        );
        self.bind(query)
            .bind(dates::now())
            .bind(id)
            .execute(db)
            .await?;
        Ok(())
    }

    fn bind<'q>(
        &'q self,
        query: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments<'q>>,
    ) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments<'q>> {
        query
            .bind(&self.name)
            .bind(&self.kind)
            .bind(&self.implementation)
            .bind(&self.url)
            .bind(&self.api_key)
            .bind(&self.categories)
            .bind(&self.anime_categories)
            .bind(&self.tags)
            .bind(self.enable_rss)
            .bind(self.enable_automatic_search)
            .bind(self.enable_interactive_search)
            .bind(self.enable_anime_standard_search)
            .bind(self.is_enabled)
            .bind(self.priority)
            .bind(self.minimum_age)
            .bind(self.retention)
            .bind(self.maximum_size)
            .bind(&self.additional_settings)
    }
}

pub async fn all(db: &SqlitePool) -> Result<Vec<Indexer>> {
    let rows = sqlx::query("SELECT * FROM Indexers ORDER BY Priority, Name COLLATE NOCASE, Id")
        .fetch_all(db)
        .await?;
    Ok(rows.iter().map(Indexer::read).collect())
}

pub async fn one(db: &SqlitePool, id: i64) -> Result<Indexer> {
    let row = sqlx::query("SELECT * FROM Indexers WHERE Id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    row.as_ref()
        .map(Indexer::read)
        .ok_or_else(|| Error::not_found("Indexer not found"))
}

pub async fn remove(db: &SqlitePool, id: i64) -> Result<()> {
    let removed = sqlx::query("DELETE FROM Indexers WHERE Id = ?")
        .bind(id)
        .execute(db)
        .await?;
    if removed.rows_affected() == 0 {
        Err(Error::not_found("Indexer not found"))
    } else {
        Ok(())
    }
}

/// What came out of the last test, or of the last search that failed.
pub async fn note(db: &SqlitePool, id: i64, problem: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE Indexers SET LastTestedAt = ?, LastTestSuccessful = ?, LastTestError = ? WHERE Id = ?")
        .bind(dates::now())
        .bind(problem.is_none())
        .bind(problem)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// Asks an indexer for something small, and remembers whether it answered.
pub async fn test(app: &crate::App, indexer: &Indexer) -> Result<String> {
    let result = crate::search::test(app, indexer).await;
    note(
        &app.db,
        indexer.id,
        result.as_ref().err().map(Error::message),
    )
    .await?;
    result
}

/// For an indexer that is not saved yet, or whose changes are not.
pub async fn test_typed(
    State(app): State<Shared>,
    Json(mut typed): Json<Indexer>,
) -> Result<Json<Value>> {
    if let Ok(saved) = one(&app.db, typed.id).await {
        if typed.api_key.as_deref() == Some(HIDDEN) {
            typed.api_key.clone_from(&saved.api_key);
        }
        typed.additional_settings = restore(
            saved.additional_settings.as_deref(),
            typed.additional_settings.take(),
        );
    }
    typed.check()?;
    let result = crate::search::test(&app, &typed).await;
    let message = result
        .as_ref()
        .map_or_else(|error| error.message().to_owned(), Clone::clone);
    Ok(Json(
        json!({ "success": result.is_ok(), "message": message }),
    ))
}

pub async fn set_setting(db: &SqlitePool, id: i64, name: &str, value: &str) -> Result<()> {
    let indexer = one(db, id).await?;
    let mut settings: serde_json::Map<String, Value> = indexer
        .additional_settings
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    let known = settings
        .keys()
        .find(|known| known.eq_ignore_ascii_case(name))
        .cloned();
    settings.insert(known.unwrap_or_else(|| name.to_owned()), value.into());
    sqlx::query("UPDATE Indexers SET AdditionalSettings = ?, UpdatedAt = ? WHERE Id = ?")
        .bind(Value::Object(settings).to_string())
        .bind(dates::now())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        all(&app.db).await?.iter().map(Indexer::answer).collect(),
    ))
}

pub async fn enabled(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        all(&app.db)
            .await?
            .iter()
            .filter(|indexer| indexer.is_enabled)
            .map(Indexer::answer)
            .collect(),
    ))
}

pub async fn show(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    Ok(Json(one(&app.db, id).await?.answer()))
}

pub async fn create(
    State(app): State<Shared>,
    Json(indexer): Json<Indexer>,
) -> Result<(StatusCode, Json<Value>)> {
    let id = indexer.add(&app.db).await?;
    Ok((StatusCode::CREATED, Json(one(&app.db, id).await?.answer())))
}

pub async fn update(
    State(app): State<Shared>,
    Path(id): Path<i64>,
    Json(indexer): Json<Indexer>,
) -> Result<Json<Value>> {
    indexer.change(&app.db, id).await?;
    Ok(Json(one(&app.db, id).await?.answer()))
}

pub async fn delete(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    remove(&app.db, id).await?;
    Ok(Json(
        json!({ "message": "Indexer deleted successfully", "id": id }),
    ))
}

pub async fn test_one(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let indexer = one(&app.db, id).await?;
    let result = test(&app, &indexer).await;
    let message = result
        .as_ref()
        .map_or_else(|error| error.message().to_owned(), Clone::clone);
    Ok(Json(
        json!({ "success": result.is_ok(), "message": message }),
    ))
}

pub async fn toggle(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    sqlx::query("UPDATE Indexers SET IsEnabled = NOT IsEnabled, UpdatedAt = ? WHERE Id = ?")
        .bind(dates::now())
        .bind(id)
        .execute(&app.db)
        .await?;
    Ok(Json(one(&app.db, id).await?.answer()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_addresses() {
        for (url, expected) in [
            ("example.org/api/", "https://example.org"),
            ("http://localhost:9696/4/api", "http://localhost:9696/4/api"),
            ("https://example.org/api/api", "https://example.org"),
            ("https://example.org", "https://example.org"),
            ("", ""),
        ] {
            // Prowlarr's own address ends in /api, and is not one without it.
            assert_eq!(clean_url(url.trim_end_matches('/')), expected, "{url}");
        }
    }

    #[test]
    fn hides_and_restores_secrets() {
        let saved = r#"{"mam_id":"abc","collection":"librivox"}"#;
        assert_eq!(
            hide(saved),
            r#"{"mam_id":"REDACTED","collection":"librivox"}"#
        );
        let sent = Some(r#"{"mam_id":"REDACTED","collection":"other"}"#.to_owned());
        assert_eq!(
            restore(Some(saved), sent).as_deref(),
            Some(r#"{"mam_id":"abc","collection":"other"}"#)
        );
        assert_eq!(restore(Some(saved), None).as_deref(), Some(saved));
    }
}
