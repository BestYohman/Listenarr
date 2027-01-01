//! What happened to the books.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqlitePool, sqlite::SqliteRow};

use crate::{
    App, Shared,
    db::get,
    error::{Error, Result},
    json::{date, object},
    text,
};

const OUTCOMES: [&str; 5] = ["Requested", "Succeeded", "Failed", "Skipped", "Retrying"];

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: i64,
    pub book_id: Option<i64>,
    pub external_id: Option<String>,
    pub book_title: Option<String>,
    pub source_title: Option<String>,
    pub event: String,
    pub message: Option<String>,
    pub source: Option<String>,
    pub at: String,
    pub notified: bool,
    pub data: Option<String>,
    pub outcome: &'static str,
    pub download_id: Option<String>,
    pub client_id: Option<String>,
    pub correlation_id: String,
    pub idempotency_key: Option<String>,
    pub parent: Option<i64>,
    pub error: Option<String>,
}

impl Entry {
    fn read(row: &SqliteRow) -> Self {
        let outcome: i64 = get(row, "Outcome");
        Self {
            id: get(row, "Id"),
            book_id: get(row, "AudiobookId"),
            external_id: get(row, "AudiobookExternalId"),
            book_title: get(row, "AudiobookTitle"),
            source_title: get(row, "SourceTitle"),
            event: get(row, "EventType"),
            message: get(row, "Message"),
            source: get(row, "Source"),
            at: date(get(row, "Timestamp")),
            notified: get(row, "NotificationSent"),
            data: get(row, "Data"),
            outcome: usize::try_from(outcome)
                .ok()
                .and_then(|outcome| OUTCOMES.get(outcome))
                .unwrap_or(&OUTCOMES[1]),
            download_id: get(row, "DownloadId"),
            client_id: get(row, "DownloadClientId"),
            correlation_id: get(row, "CorrelationId"),
            idempotency_key: get(row, "IdempotencyKey"),
            parent: get(row, "ParentEventId"),
            error: get(row, "Error"),
        }
    }

    fn answer(&self) -> Value {
        object([
            ("id", self.id.into()),
            ("audiobookId", self.book_id.into()),
            ("audiobookExternalId", self.external_id.clone().into()),
            ("audiobookTitle", self.book_title.clone().into()),
            ("sourceTitle", self.source_title.clone().into()),
            ("eventType", self.event.clone().into()),
            ("message", self.message.clone().into()),
            ("source", self.source.clone().into()),
            ("timestamp", self.at.clone().into()),
            ("notificationSent", self.notified.into()),
            ("data", self.data.clone().into()),
            ("outcome", self.outcome.into()),
            ("downloadId", self.download_id.clone().into()),
            ("downloadClientId", self.client_id.clone().into()),
            ("correlationId", self.correlation_id.clone().into()),
            ("idempotencyKey", self.idempotency_key.clone().into()),
            ("parentEventId", self.parent.into()),
            ("error", self.error.clone().into()),
        ])
    }
}

/// Something that happened just now.
#[derive(Clone, Debug)]
pub struct Event<'a> {
    pub book: Option<i64>,
    pub book_title: Option<String>,
    pub source_title: Option<String>,
    pub event: &'a str,
    pub message: Option<String>,
    pub source: &'a str,
    pub data: Option<Value>,
    /// As in `OUTCOMES`.
    pub outcome: &'a str,
    pub download: Option<String>,
    pub client: Option<String>,
    pub correlation: Option<String>,
    /// The same thing is only written once.
    pub key: Option<String>,
    pub error: Option<String>,
}

impl Default for Event<'_> {
    fn default() -> Self {
        Self {
            book: None,
            book_title: None,
            source_title: None,
            event: "",
            message: None,
            source: "",
            data: None,
            outcome: "Succeeded",
            download: None,
            client: None,
            correlation: None,
            key: None,
            error: None,
        }
    }
}

pub async fn add(db: &mut sqlx::SqliteConnection, event: &Event<'_>) -> Result<()> {
    let outcome = OUTCOMES
        .iter()
        .position(|known| *known == event.outcome)
        .unwrap_or(1);
    sqlx::query(
        "INSERT OR IGNORE INTO History (AudiobookId, AudiobookTitle, SourceTitle, EventType, Message, Source, Timestamp, Data,
            Outcome, DownloadId, DownloadClientId, CorrelationId, IdempotencyKey, Error)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(event.book)
    .bind(&event.book_title)
    .bind(&event.source_title)
    .bind(event.event)
    .bind(&event.message)
    .bind(event.source)
    .bind(crate::dates::now())
    .bind(event.data.as_ref().map(Value::to_string))
    .bind(i64::try_from(outcome)?)
    // The C# version writes these in capitals here, and looks for them that way.
    .bind(event.download.as_ref().map(|id| id.to_uppercase()))
    .bind(&event.client)
    .bind(event.correlation.clone().unwrap_or_else(|| crate::settings::new_id().replace('-', "")))
    .bind(&event.key)
    .bind(&event.error)
    .execute(db)
    .await?;
    Ok(())
}

/// Where a download came from.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub indexer: Option<String>,
    pub quality: Option<String>,
    pub size: i64,
    pub book_id: Option<i64>,
    pub protocol: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub sort_by: Option<String>,
    pub sort_direction: Option<String>,
    pub event_type: Option<String>,
    pub event_types: Option<String>,
    pub outcome: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub audiobook_id: Option<i64>,
    pub download_id: Option<String>,
    pub download_client_id: Option<String>,
    pub correlation_id: Option<String>,
    pub indexer: Option<String>,
    pub search: Option<String>,
}

pub struct Page {
    pub entries: Vec<Entry>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

fn filled(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

/// For `LIKE`, where some signs mean something.
pub fn contains(text: &str) -> String {
    let text = text
        .trim()
        .to_lowercase()
        .replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_");
    format!("%{text}%")
}

pub async fn page(db: &SqlitePool, filter: &Filter) -> Result<Page> {
    let limit = filter.limit.unwrap_or(50).clamp(1, 500);
    let offset = filter.offset.unwrap_or(0).max(0);
    let from_indexer = match filled(filter.indexer.as_ref()) {
        Some(indexer) => Some(downloads_from(db, indexer).await?),
        None => None,
    };
    let conditions = |query: &mut QueryBuilder<Sqlite>| {
        query.push(" WHERE 1 = 1");
        for (column, value) in [
            ("EventType", &filter.event_type),
            ("DownloadId", &filter.download_id),
            ("DownloadClientId", &filter.download_client_id),
            ("CorrelationId", &filter.correlation_id),
        ] {
            if let Some(value) = filled(value.as_ref()) {
                query
                    .push(format!(" AND {column} = "))
                    .push_bind(value.to_owned());
            }
        }
        if let Some(outcome) = filled(filter.outcome.as_ref()) {
            let number = OUTCOMES
                .iter()
                .position(|known| known.eq_ignore_ascii_case(outcome));
            query.push(" AND Outcome = ").push_bind(
                number
                    .and_then(|number| i64::try_from(number).ok())
                    .unwrap_or(-1),
            );
        }
        for (sign, value) in [(">=", &filter.from), ("<=", &filter.to)] {
            if let Some(value) = filled(value.as_ref()) {
                let at = value.replacen('T', " ", 1).trim_end_matches('Z').to_owned();
                query.push(format!(" AND Timestamp {sign} ")).push_bind(at);
            }
        }
        if let Some(id) = filter.audiobook_id {
            query.push(" AND AudiobookId = ").push_bind(id);
        }
        let events: Vec<String> = filled(filter.event_types.as_ref())
            .map(|events| {
                events
                    .split(',')
                    .map(str::trim)
                    .filter(|event| !event.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        any_of(query, "EventType", &events, false);
        if let Some(search) = filled(filter.search.as_ref()) {
            let pattern = contains(search);
            query
                .push(" AND (lower(AudiobookTitle) LIKE ")
                .push_bind(pattern.clone())
                .push(r" ESCAPE '\' OR lower(SourceTitle) LIKE ")
                .push_bind(pattern)
                .push(r" ESCAPE '\')");
        }
        if let Some(ids) = &from_indexer {
            any_of(query, "DownloadId", ids, true);
        }
    };
    let mut query = QueryBuilder::new("SELECT count(*) FROM History");
    conditions(&mut query);
    let total = query.build_query_scalar().fetch_one(db).await?;
    let mut query = QueryBuilder::new("SELECT * FROM History");
    conditions(&mut query);
    let column = match filter
        .sort_by
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "eventtype" => "EventType",
        "outcome" => "Outcome",
        "source" => "Source",
        "book" => "lower(AudiobookTitle)",
        "title" => "lower(SourceTitle)",
        _ => "Timestamp",
    };
    let is_ascending = filter
        .sort_direction
        .as_deref()
        .is_some_and(|direction| direction.eq_ignore_ascii_case("asc"));
    query
        .push(format!(
            " ORDER BY {column} {}, Id DESC LIMIT ",
            if is_ascending { "ASC" } else { "DESC" }
        ))
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);
    let rows = query.build().fetch_all(db).await?;
    Ok(Page {
        entries: rows.iter().map(Entry::read).collect(),
        total,
        limit,
        offset,
    })
}

fn any_of(
    query: &mut QueryBuilder<Sqlite>,
    column: &str,
    values: &[String],
    none_when_empty: bool,
) {
    if values.is_empty() {
        if none_when_empty {
            query.push(" AND 1 = 0");
        }
        return;
    }
    // As one value, since there can be more of them than a query may have.
    query
        .push(format!(" AND {column} IN (SELECT value FROM json_each("))
        .push_bind(json!(values).to_string())
        .push("))");
}

/// One word out of the JSON that came with a download or a grab.
fn word(data: Option<&str>, key: &str) -> Option<String> {
    let data: Value = serde_json::from_str(data?).ok()?;
    let word = match data.get(key)? {
        Value::Null => return None,
        Value::String(word) => word.trim().to_owned(),
        other => other.to_string(),
    };
    (!word.is_empty()).then_some(word)
}

/// History keeps the id of a download in capitals, the download itself as it was made.
pub async fn facts(
    db: &SqlitePool,
    ids: Option<&HashSet<String>>,
) -> Result<BTreeMap<String, Facts>> {
    let mut facts = BTreeMap::new();
    if ids.is_some_and(HashSet::is_empty) {
        return Ok(facts);
    }
    let wanted = ids
        .map(|ids| json!(ids.iter().map(|id| id.to_uppercase()).collect::<Vec<_>>()).to_string());
    let only = |column: &str| match &wanted {
        Some(_) => format!("upper({column}) IN (SELECT value FROM json_each(?))"),
        None => "?1 IS NULL".to_owned(),
    };
    for row in sqlx::query(&format!(
        "SELECT Id, Metadata, TotalSize, ExpectedFileSize, AudiobookId FROM Downloads WHERE {}",
        only("Id")
    ))
    .bind(&wanted)
    .fetch_all(db)
    .await?
    {
        let data: Option<String> = get(&row, "Metadata");
        let size: i64 = get(&row, "TotalSize");
        facts
            .entry(get::<String>(&row, "Id").to_uppercase())
            .or_insert(Facts {
                indexer: word(data.as_deref(), "Source"),
                quality: word(data.as_deref(), "Quality"),
                size: if size > 0 {
                    size
                } else {
                    get::<Option<i64>>(&row, "ExpectedFileSize").unwrap_or(0)
                },
                book_id: get(&row, "AudiobookId"),
                protocol: word(data.as_deref(), "DownloadType"),
            });
    }
    for row in sqlx::query(&format!(
        "SELECT DownloadId, Data, AudiobookId FROM History
         WHERE EventType = 'Grabbed' AND DownloadId IS NOT NULL AND Data IS NOT NULL AND {} ORDER BY Id",
        only("DownloadId")
    ))
    .bind(&wanted)
    .fetch_all(db)
    .await?
    {
        let data: Option<String> = get(&row, "Data");
        let known = facts.entry(get::<String>(&row, "DownloadId").to_uppercase()).or_default();
        if known.indexer.is_some() {
            continue;
        }
        known.indexer = word(data.as_deref(), "Indexer");
        known.quality = known.quality.take().or_else(|| word(data.as_deref(), "Quality"));
        known.book_id = known.book_id.or_else(|| get(&row, "AudiobookId"));
        if known.size <= 0 {
            known.size = word(data.as_deref(), "Size").and_then(|size| size.parse().ok()).unwrap_or(0);
        }
    }
    Ok(facts)
}

async fn downloads_from(db: &SqlitePool, indexer: &str) -> Result<Vec<String>> {
    Ok(facts(db, None)
        .await?
        .into_iter()
        .filter(|(_, facts)| {
            facts
                .indexer
                .as_ref()
                .is_some_and(|known| known.eq_ignore_ascii_case(indexer))
        })
        .map(|(id, _)| id)
        .collect())
}

pub async fn facts_of(db: &SqlitePool, entries: &[Entry]) -> Result<BTreeMap<String, Facts>> {
    facts(
        db,
        Some(
            &entries
                .iter()
                .filter_map(|entry| entry.download_id.clone())
                .collect(),
        ),
    )
    .await
}

pub async fn index(State(app): State<Shared>, Query(filter): Query<Filter>) -> Result<Json<Value>> {
    let page = page(&app.db, &filter).await?;
    let downloads: serde_json::Map<_, _> = facts_of(&app.db, &page.entries)
        .await?
        .into_iter()
        .map(|(id, facts)| {
            let answer = object([
                ("downloadId", id.clone().into()),
                ("indexer", facts.indexer.into()),
                ("quality", facts.quality.into()),
                ("size", facts.size.into()),
                ("audiobookId", facts.book_id.into()),
                ("protocol", facts.protocol.into()),
            ]);
            (id, answer)
        })
        .collect();
    Ok(Json(json!({
        "history": page.entries.iter().map(Entry::answer).collect::<Vec<_>>(),
        "total": page.total,
        "limit": page.limit,
        "offset": page.offset,
        "downloads": downloads,
    })))
}

pub async fn indexer_names(db: &SqlitePool) -> Result<Vec<String>> {
    let mut names: HashMap<String, String> = HashMap::new();
    for facts in facts(db, None).await?.into_values() {
        if let Some(name) = facts.indexer {
            names.entry(name.to_lowercase()).or_insert(name);
        }
    }
    let mut names: Vec<String> = names.into_values().collect();
    names.sort_by_cached_key(|name| text::sort_key(name));
    Ok(names)
}

pub async fn indexers(State(app): State<Shared>) -> Result<Json<Vec<String>>> {
    Ok(Json(indexer_names(&app.db).await?))
}

/// Older grabs and failures were saved without their book, so they are found through the download.
pub async fn of_book(db: &SqlitePool, id: i64) -> Result<Vec<Entry>> {
    Ok(sqlx::query(
        "SELECT * FROM History WHERE AudiobookId = ?1 OR (AudiobookId IS NULL AND DownloadId IN
             (SELECT upper(Id) FROM Downloads WHERE AudiobookId = ?1))
         ORDER BY Timestamp DESC",
    )
    .bind(id)
    .fetch_all(db)
    .await?
    .iter()
    .map(Entry::read)
    .collect())
}

pub async fn book(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        of_book(&app.db, id)
            .await?
            .iter()
            .map(Entry::answer)
            .collect(),
    ))
}

pub async fn recent(
    State(app): State<Shared>,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>> {
    let limit = filter.limit.unwrap_or(50);
    if limit < 0 {
        return Err(Error::bad("The limit cannot be negative"));
    }
    let rows = sqlx::query("SELECT * FROM History ORDER BY Timestamp DESC LIMIT ?")
        .bind(limit)
        .fetch_all(&app.db)
        .await?;
    Ok(Json(
        rows.iter().map(|row| Entry::read(row).answer()).collect(),
    ))
}

pub async fn remove(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let removed = sqlx::query("DELETE FROM History WHERE Id = ?")
        .bind(id)
        .execute(&app.db)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(Error::not_found("History entry not found"));
    }
    Ok(Json(
        json!({ "message": "History entry deleted successfully", "id": id }),
    ))
}

pub async fn clear(State(app): State<Shared>) -> Result<Json<Value>> {
    let removed = sqlx::query("DELETE FROM History")
        .execute(&app.db)
        .await?
        .rows_affected();
    Ok(Json(
        json!({ "message": "History cleared", "deletedCount": removed }),
    ))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Older {
    days: Option<u64>,
}

pub async fn forget_older(db: &SqlitePool, days: u64) -> Result<u64> {
    let before = crate::dates::ago(std::time::Duration::from_secs(days * 86_400));
    Ok(sqlx::query("DELETE FROM History WHERE Timestamp < ?")
        .bind(before)
        .execute(db)
        .await?
        .rows_affected())
}

pub async fn clean_up(
    State(app): State<Shared>,
    Query(older): Query<Older>,
) -> Result<Json<Value>> {
    let removed = forget_older(&app.db, older.days.unwrap_or(90).max(1)).await?;
    Ok(Json(
        json!({ "message": "Old history entries deleted", "deletedCount": removed }),
    ))
}

async fn list_where(
    app: &App,
    column: &str,
    value: &str,
    limit: Option<i64>,
) -> Result<Json<Vec<Value>>> {
    let rows = sqlx::query(&format!(
        "SELECT * FROM History WHERE {column} = ? COLLATE NOCASE ORDER BY Timestamp DESC LIMIT ?"
    ))
    .bind(value)
    .bind(limit.unwrap_or(50).clamp(1, 500))
    .fetch_all(&app.db)
    .await?;
    Ok(Json(
        rows.iter().map(|row| Entry::read(row).answer()).collect(),
    ))
}

pub async fn of_type(
    State(app): State<Shared>,
    Path(event): Path<String>,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>> {
    list_where(&app, "EventType", &event, filter.limit).await
}

pub async fn of_source(
    State(app): State<Shared>,
    Path(source): Path<String>,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>> {
    list_where(&app, "Source", &source, filter.limit).await
}

pub async fn details(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let row = sqlx::query("SELECT * FROM History WHERE Id = ?")
        .bind(id)
        .fetch_optional(&app.db)
        .await?;
    row.map(|row| Json(Entry::read(&row).answer()))
        .ok_or_else(|| Error::not_found("History entry not found"))
}
