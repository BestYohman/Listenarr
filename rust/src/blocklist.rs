//! Releases that are not to be downloaded again.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::{
    Shared,
    db::get,
    error::Result,
    history::contains,
    json::{date, object},
};

pub struct Blocked {
    pub id: i64,
    pub book_id: i64,
    pub book_title: Option<String>,
    pub title: String,
    pub size: Option<i64>,
    pub at: String,
    pub reason: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub offset: Option<i64>,
    pub limit: Option<i64>,
    pub search: Option<String>,
}

pub struct Page {
    pub records: Vec<Blocked>,
    pub total: i64,
    pub offset: i64,
    pub limit: i64,
}

const FROM: &str = "FROM BlockedReleases AS b LEFT JOIN Audiobooks AS a ON a.Id = b.AudiobookId
    WHERE (?1 IS NULL OR lower(b.Title) LIKE ?1 ESCAPE '\\' OR lower(a.Title) LIKE ?1 ESCAPE '\\')";

pub async fn page(db: &SqlitePool, filter: &Filter) -> Result<Page> {
    let offset = filter.offset.unwrap_or(0).max(0);
    let limit = filter.limit.unwrap_or(50).clamp(1, 500);
    let pattern = filter
        .search
        .as_deref()
        .filter(|search| !search.trim().is_empty())
        .map(contains);
    let total = sqlx::query_scalar(&format!("SELECT count(*) {FROM}"))
        .bind(&pattern)
        .fetch_one(db)
        .await?;
    let records = sqlx::query(&format!(
        "SELECT b.Id, b.AudiobookId, a.Title AS BookTitle, b.Title, b.Size, b.BlockedAt, b.Reason {FROM}
         ORDER BY b.BlockedAt DESC, b.Id DESC LIMIT ?2 OFFSET ?3"
    ))
    .bind(&pattern)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?
    .iter()
    .map(|row| Blocked {
        id: get(row, "Id"),
        book_id: get(row, "AudiobookId"),
        book_title: get(row, "BookTitle"),
        title: get(row, "Title"),
        size: get(row, "Size"),
        at: date(get(row, "BlockedAt")),
        reason: get(row, "Reason"),
    })
    .collect();
    Ok(Page {
        records,
        total,
        offset,
        limit,
    })
}

pub async fn index(State(app): State<Shared>, Query(filter): Query<Filter>) -> Result<Json<Value>> {
    let page = page(&app.db, &filter).await?;
    let records: Vec<Value> = page
        .records
        .into_iter()
        .map(|blocked| {
            object([
                ("id", blocked.id.into()),
                ("audiobookId", blocked.book_id.into()),
                ("audiobookTitle", blocked.book_title.into()),
                ("title", blocked.title.into()),
                ("size", blocked.size.into()),
                ("blockedAt", blocked.at.into()),
                ("reason", blocked.reason.into()),
            ])
        })
        .collect();
    Ok(Json(
        json!({ "records": records, "total": page.total, "offset": page.offset, "limit": page.limit }),
    ))
}

pub async fn of_book(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let rows =
        sqlx::query("SELECT * FROM BlockedReleases WHERE AudiobookId = ? ORDER BY BlockedAt DESC")
            .bind(id)
            .fetch_all(&app.db)
            .await?;
    Ok(Json(
        rows.iter()
            .map(|row| {
                object([
                    ("id", get::<i64>(row, "Id").into()),
                    ("audiobookId", get::<i64>(row, "AudiobookId").into()),
                    (
                        "releaseIdentifier",
                        get::<String>(row, "ReleaseIdentifier").into(),
                    ),
                    ("title", get::<String>(row, "Title").into()),
                    ("size", get::<Option<i64>>(row, "Size").into()),
                    ("blockedAt", date(get(row, "BlockedAt")).into()),
                    ("reason", get::<String>(row, "Reason").into()),
                ])
            })
            .collect(),
    ))
}
