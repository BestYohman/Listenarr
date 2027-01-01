//! Quality profiles.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State},
};
use serde_json::Value;
use sqlx::{SqlitePool, sqlite::SqliteRow};

use crate::{
    Shared,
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
        .ok_or(Error::NotFound("No default quality profile found"))
}

pub async fn show(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let row = sqlx::query("SELECT * FROM QualityProfiles WHERE Id = ?")
        .bind(id)
        .fetch_optional(&app.db)
        .await?;
    row.as_ref()
        .map(|row| Json(answer(row)))
        .ok_or(Error::NotFound("Quality profile not found"))
}
