//! Quality profiles.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{SqlitePool, sqlite::SqliteRow};

use crate::{
    Shared, dates,
    db::{get, list},
    error::{Error, Result},
    json::{date, object},
    quality::{Profile, Step},
};

fn steps(row: &SqliteRow) -> Vec<Step> {
    let steps: Option<String> = get(row, "Qualities");
    steps
        .and_then(|steps| serde_json::from_str(&steps).ok())
        .unwrap_or_default()
}

fn profile(row: &SqliteRow) -> Profile {
    Profile {
        id: get(row, "Id"),
        name: get(row, "Name"),
        steps: steps(row),
        upgrades: get(row, "UpgradeAllowed"),
        cutoff: get(row, "CutoffQuality"),
        formats: list(get(row, "PreferredFormats")).unwrap_or_default(),
        minimum_size: get(row, "MinimumSize"),
        maximum_size: get(row, "MaximumSize"),
        preferred_words: list(get(row, "PreferredWords")).unwrap_or_default(),
        forbidden_words: list(get(row, "MustNotContain")).unwrap_or_default(),
        required_words: list(get(row, "MustContain")).unwrap_or_default(),
        languages: list(get(row, "PreferredLanguages")).unwrap_or_default(),
        minimum_seeders: get(row, "MinimumSeeders"),
        minimum_score: get(row, "MinimumScore"),
        maximum_age: get(row, "MaximumAge"),
    }
}

pub async fn all(db: &SqlitePool) -> Result<HashMap<i64, Profile>> {
    let rows = sqlx::query("SELECT * FROM QualityProfiles")
        .fetch_all(db)
        .await?;
    Ok(rows
        .iter()
        .map(profile)
        .map(|profile| (profile.id, profile))
        .collect())
}

fn answer(row: &SqliteRow) -> Value {
    let stored = |column| {
        let text: Option<String> = get(row, column);
        text.and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or(Value::Null)
    };
    let words = |column| list(get(row, column)).unwrap_or_default().into();
    object([
        ("id", get::<i64>(row, "Id").into()),
        ("name", get::<String>(row, "Name").into()),
        (
            "description",
            get::<Option<String>>(row, "Description").into(),
        ),
        ("qualities", steps(row).iter().map(Step::answer).collect()),
        ("upgradeAllowed", get::<bool>(row, "UpgradeAllowed").into()),
        (
            "cutoffQuality",
            get::<Option<String>>(row, "CutoffQuality").into(),
        ),
        ("minimumSize", get::<i64>(row, "MinimumSize").into()),
        ("maximumSize", get::<i64>(row, "MaximumSize").into()),
        ("preferredFormats", words("PreferredFormats")),
        ("preferredWords", words("PreferredWords")),
        ("mustNotContain", words("MustNotContain")),
        ("mustContain", words("MustContain")),
        ("preferredLanguages", words("PreferredLanguages")),
        ("minimumSeeders", get::<i64>(row, "MinimumSeeders").into()),
        ("minimumScore", get::<i64>(row, "MinimumScore").into()),
        ("isDefault", get::<bool>(row, "IsDefault").into()),
        (
            "preferNewerReleases",
            get::<bool>(row, "PreferNewerReleases").into(),
        ),
        ("maximumAge", get::<i64>(row, "MaximumAge").into()),
        ("customGroupNames", stored("CustomGroupNames")),
        ("createdAt", date(get(row, "CreatedAt")).into()),
        ("updatedAt", date(get(row, "UpdatedAt")).into()),
    ])
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Value>> {
    let rows = sqlx::query("SELECT * FROM QualityProfiles ORDER BY Id")
        .fetch_all(&app.db)
        .await?;
    Ok(Json(rows.iter().map(answer).collect()))
}

pub async fn default(State(app): State<Shared>) -> Result<Json<Value>> {
    let row = sqlx::query("SELECT * FROM QualityProfiles WHERE IsDefault LIMIT 1")
        .fetch_optional(&app.db)
        .await?;
    row.as_ref()
        .map(|row| Json(answer(row)))
        .ok_or_else(|| Error::not_found("No default quality profile found"))
}

pub async fn show(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let row = sqlx::query("SELECT * FROM QualityProfiles WHERE Id = ?")
        .bind(id)
        .fetch_optional(&app.db)
        .await?;
    row.as_ref()
        .map(|row| Json(answer(row)))
        .ok_or_else(|| Error::not_found("Quality profile not found"))
}

/// A profile as it is sent to be saved.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub qualities: Vec<StepDraft>,
    pub upgrade_allowed: bool,
    pub cutoff_quality: Option<String>,
    pub minimum_size: i64,
    pub maximum_size: i64,
    pub preferred_formats: Vec<String>,
    pub preferred_words: Vec<String>,
    pub must_not_contain: Vec<String>,
    pub must_contain: Vec<String>,
    pub preferred_languages: Vec<String>,
    pub minimum_seeders: i64,
    pub minimum_score: i64,
    pub is_default: bool,
    pub prefer_newer_releases: bool,
    pub maximum_age: i64,
    pub custom_group_names: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StepDraft {
    pub quality: String,
    pub allowed: bool,
    pub priority: i64,
    pub codec: Option<String>,
    pub bitrate: Option<i64>,
    pub is_lossless: bool,
}

impl Default for Draft {
    fn default() -> Self {
        let words = |words: &[&str]| {
            words
                .iter()
                .map(|word| (*word).to_owned())
                .collect::<Vec<_>>()
        };
        Self {
            id: 0,
            name: String::new(),
            description: None,
            qualities: STEPS
                .iter()
                .enumerate()
                .map(|(place, (quality, codec, bitrate))| StepDraft {
                    quality: (*quality).to_owned(),
                    allowed: true,
                    priority: i64::try_from(place).unwrap_or(0),
                    codec: Some((*codec).to_owned()),
                    bitrate: *bitrate,
                    is_lossless: *codec == "FLAC",
                })
                .collect(),
            upgrade_allowed: true,
            cutoff_quality: None,
            minimum_size: 0,
            maximum_size: 0,
            preferred_formats: words(&["m4b", "mp3", "m4a", "flac", "opus"]),
            preferred_words: Vec::new(),
            must_not_contain: Vec::new(),
            must_contain: Vec::new(),
            preferred_languages: words(&["English"]),
            minimum_seeders: 1,
            minimum_score: 0,
            is_default: false,
            prefer_newer_releases: true,
            maximum_age: 0,
            custom_group_names: None,
        }
    }
}

/// The steps of a new profile, the best sound first. AAC sounds as good as MP3 with less.
pub const STEPS: [(&str, &str, Option<i64>); 14] = [
    ("FLAC", "FLAC", None),
    ("AAC 320kbps", "AAC", Some(320)),
    ("AAC 256kbps", "AAC", Some(256)),
    ("MP3 320kbps", "MP3", Some(320)),
    ("AAC 192kbps", "AAC", Some(192)),
    ("MP3 256kbps", "MP3", Some(256)),
    ("MP3 VBR", "MP3", None),
    ("MP3 192kbps", "MP3", Some(192)),
    ("AAC 128kbps", "AAC", Some(128)),
    ("MP3 128kbps", "MP3", Some(128)),
    ("OPUS 64kbps", "OPUS", Some(64)),
    ("AAC 64kbps", "AAC", Some(64)),
    ("MP3 64kbps", "MP3", Some(64)),
    ("MP3 32kbps", "MP3", Some(32)),
];

impl Draft {
    /// What is saved, as it can be changed and saved again.
    pub async fn load(db: &SqlitePool, id: i64) -> Result<Self> {
        let row = sqlx::query("SELECT * FROM QualityProfiles WHERE Id = ?")
            .bind(id)
            .fetch_optional(db)
            .await?;
        let row = row.ok_or_else(|| Error::not_found("Quality profile not found"))?;
        Ok(serde_json::from_value(answer(&row))?)
    }

    fn check(&mut self) -> Result<()> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() || self.name.chars().count() > 100 {
            return Err(Error::bad(
                "Give the profile a name of at most 100 characters.",
            ));
        }
        self.qualities.sort_by_key(|step| step.priority);
        for (place, step) in self.qualities.iter_mut().enumerate() {
            step.priority = i64::try_from(place).unwrap_or(0);
        }
        if !self.qualities.iter().any(|step| step.allowed) {
            return Err(Error::bad("Tick at least one quality."));
        }
        self.cutoff_quality = self
            .cutoff_quality
            .take()
            .filter(|cutoff| !cutoff.trim().is_empty());
        if let Some(cutoff) = &self.cutoff_quality
            && !self
                .qualities
                .iter()
                .any(|step| step.quality == *cutoff && step.allowed)
        {
            return Err(Error::bad(
                "The quality to stop at must be one that is ticked.",
            ));
        }
        if [
            self.minimum_size,
            self.maximum_size,
            self.minimum_seeders,
            self.maximum_age,
        ]
        .iter()
        .any(|number| *number < 0)
        {
            return Err(Error::bad("The numbers cannot be below 0."));
        }
        if self.maximum_size > 0 && self.maximum_size < self.minimum_size {
            return Err(Error::bad("The largest size is smaller than the smallest."));
        }
        Ok(())
    }

    /// Returns the number of the profile.
    pub async fn save(mut self, db: &SqlitePool) -> Result<i64> {
        self.check()?;
        let steps: Vec<Value> = self
            .qualities
            .iter()
            .map(|step| {
                json!({ "Quality": step.quality, "Allowed": step.allowed, "Priority": step.priority, "Codec": step.codec,
                        "Bitrate": step.bitrate, "IsLossless": step.is_lossless })
            })
            .collect();
        let now = dates::now();
        let mut change = db.begin().await?;
        let id = if self.id == 0 {
            sqlx::query(
                "INSERT INTO QualityProfiles (Name, MinimumSize, MaximumSize, MinimumSeeders, IsDefault, PreferNewerReleases,
                    MaximumAge, CreatedAt, UpdatedAt) VALUES ('', 0, 0, 1, 0, 1, 0, ?, ?)",
            )
            .bind(&now)
            .bind(&now)
            .execute(&mut *change)
            .await?
            .last_insert_rowid()
        } else {
            self.id
        };
        let was_default: Option<bool> =
            sqlx::query_scalar("SELECT IsDefault FROM QualityProfiles WHERE Id = ?")
                .bind(id)
                .fetch_optional(&mut *change)
                .await?;
        let Some(was_default) = was_default else {
            return Err(Error::not_found("Quality profile not found"));
        };
        let has_other: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM QualityProfiles WHERE IsDefault AND Id <> ?)",
        )
        .bind(id)
        .fetch_one(&mut *change)
        .await?;
        // There is always one, so the tick can only be given to another profile, not taken away.
        let is_default = self.is_default || was_default || !has_other;
        if self.is_default {
            sqlx::query("UPDATE QualityProfiles SET IsDefault = 0 WHERE Id <> ?")
                .bind(id)
                .execute(&mut *change)
                .await?;
        }
        sqlx::query(
            "UPDATE QualityProfiles SET Name = ?, Description = ?, CutoffQuality = ?, MinimumSize = ?, MaximumSize = ?,
                MinimumSeeders = ?, IsDefault = ?, PreferNewerReleases = ?, MaximumAge = ?, UpdatedAt = ?, Qualities = ?,
                PreferredFormats = ?, PreferredWords = ?, MustNotContain = ?, MustContain = ?, PreferredLanguages = ?,
                MinimumScore = ?, CustomGroupNames = ?, UpgradeAllowed = ? WHERE Id = ?",
        )
        .bind(&self.name)
        .bind(self.description.as_deref().map(str::trim).filter(|text| !text.is_empty()))
        .bind(&self.cutoff_quality)
        .bind(self.minimum_size)
        .bind(self.maximum_size)
        .bind(self.minimum_seeders)
        .bind(is_default)
        .bind(self.prefer_newer_releases)
        .bind(self.maximum_age)
        .bind(&now)
        .bind(json!(steps).to_string())
        .bind(json!(self.preferred_formats).to_string())
        .bind(json!(self.preferred_words).to_string())
        .bind(json!(self.must_not_contain).to_string())
        .bind(json!(self.must_contain).to_string())
        .bind(json!(self.preferred_languages).to_string())
        .bind(self.minimum_score)
        .bind(self.custom_group_names.as_ref().map(Value::to_string))
        .bind(self.upgrade_allowed)
        .bind(id)
        .execute(&mut *change)
        .await?;
        // What was good enough before may not be now.
        sqlx::query("UPDATE Audiobooks SET LastSearchTime = NULL WHERE QualityProfileId = ?")
            .bind(id)
            .execute(&mut *change)
            .await?;
        change.commit().await?;
        Ok(id)
    }
}

pub async fn default_id(db: &SqlitePool) -> Result<Option<i64>> {
    Ok(
        sqlx::query_scalar("SELECT Id FROM QualityProfiles ORDER BY IsDefault DESC, Id LIMIT 1")
            .fetch_optional(db)
            .await?,
    )
}

pub async fn remove(db: &SqlitePool, id: i64) -> Result<()> {
    let found: Option<(String, bool)> =
        sqlx::query_as("SELECT Name, IsDefault FROM QualityProfiles WHERE Id = ?")
            .bind(id)
            .fetch_optional(db)
            .await?;
    let (name, is_default) = found.ok_or_else(|| Error::not_found("Quality profile not found"))?;
    if is_default {
        return Err(Error::bad(
            "This is the profile for new books. Make another one that first.",
        ));
    }
    let books: i64 =
        sqlx::query_scalar("SELECT count(*) FROM Audiobooks WHERE QualityProfileId = ?")
            .bind(id)
            .fetch_one(db)
            .await?;
    if books > 0 {
        let books = crate::text::count(usize::try_from(books)?, "book", "books");
        return Err(Error::bad(format!(
            "\"{name}\" is used by {books}. Give them another profile first."
        )));
    }
    for table in ["MonitoredAuthors", "MonitoredSeries"] {
        sqlx::query(&format!(
            "UPDATE {table} SET QualityProfileId = NULL WHERE QualityProfileId = ?"
        ))
        .bind(id)
        .execute(db)
        .await?;
    }
    sqlx::query("DELETE FROM QualityProfiles WHERE Id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn create(
    State(app): State<Shared>,
    Json(draft): Json<Draft>,
) -> Result<(axum::http::StatusCode, Json<Value>)> {
    let id = Draft { id: 0, ..draft }.save(&app.db).await?;
    Ok((
        axum::http::StatusCode::CREATED,
        show(State(app), Path(id)).await?,
    ))
}

pub async fn update(
    State(app): State<Shared>,
    Path(id): Path<i64>,
    Json(draft): Json<Draft>,
) -> Result<Json<Value>> {
    if draft.id != id {
        return Err(Error::bad("ID mismatch"));
    }
    draft.save(&app.db).await?;
    show(State(app), Path(id)).await
}

pub async fn delete(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    remove(&app.db, id).await?;
    Ok(Json(
        json!({ "message": "Quality profile deleted successfully", "id": id }),
    ))
}
