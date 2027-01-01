//! Prowlarr: taking its indexers over, and letting it send them here by itself.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    App, Shared,
    error::{Error, Result},
    http,
    indexers::{self, Indexer, clean_url},
    json::find,
    secrets::{Purpose, Secrets},
    settings::Settings,
    system::VERSION,
};

/// Audio, and audiobooks among it.
const AUDIO: [i64; 2] = [3000, 3030];

fn secrets(app: &App) -> Secrets {
    Secrets::new(app.config.in_config("dataprotection-keys"))
}

async fn ask(base: &str, path: &str, key: &str) -> Result<Vec<Value>> {
    let response = http::CLIENT
        .get(format!("{base}/api/v1/{path}"))
        .header("X-Api-Key", key)
        .send()
        .await
        .map_err(|error| Error::bad(format!("Prowlarr: {}", http::explain(&error))))?;
    if !response.status().is_success() {
        return Err(Error::bad(format!(
            "Prowlarr: {}",
            http::explain_status(response.status())
        )));
    }
    let bytes = http::read(response, 32 << 20).await?;
    serde_json::from_slice(&bytes).map_err(|_| Error::bad("This is not the address of Prowlarr."))
}

/// The numbers of its categories, with the ones inside of them.
fn categories(indexer: &Value) -> Vec<i64> {
    fn add(list: Option<&Value>, found: &mut Vec<i64>) {
        for category in list.and_then(Value::as_array).into_iter().flatten() {
            found.extend(category["id"].as_i64());
            add(category.get("subCategories"), found);
        }
    }
    let mut found = Vec::new();
    add(indexer["capabilities"].get("categories"), &mut found);
    found
}

/// Returns how many indexers are new, and how many were there or do not have audiobooks.
pub async fn import(
    app: &App,
    url: &str,
    key: Option<String>,
    tag: Option<String>,
) -> Result<(usize, usize)> {
    let mut settings = Settings::load(&app.db).await?;
    let url = if url.trim().is_empty() {
        settings.prowlarr_url.clone().unwrap_or_default()
    } else {
        url.trim().to_owned()
    };
    let saved = settings
        .prowlarr_api_key_encrypted
        .as_deref()
        .and_then(|key| secrets(app).show(key, Purpose::Kept).ok());
    let key = key.or(saved).ok_or_else(|| {
        Error::bad("Enter the API key of Prowlarr. It is in Prowlarr under Settings, General.")
    })?;
    if url.is_empty() {
        return Err(Error::bad(
            "Enter the address of Prowlarr, such as http://localhost:9696.",
        ));
    }
    let full = if url.contains("://") {
        url.clone()
    } else {
        format!("http://{url}")
    };
    let mut address = url::Url::parse(&full)
        .map_err(|_| Error::bad("The address of Prowlarr is not complete."))?;
    if let (None, Some(port)) = (
        address.port(),
        settings
            .prowlarr_port
            .and_then(|port| u16::try_from(port).ok()),
    ) {
        let _ = address.set_port(Some(port));
    }
    let base = address.as_str().trim_end_matches('/').to_owned();
    let found = ask(&base, "indexer", &key).await?;
    let wanted = match tag.as_deref().map(str::trim).filter(|tag| !tag.is_empty()) {
        Some(tag) => {
            let all = ask(&base, "tag", &key).await?;
            let known = all.iter().find(|known| {
                known["label"]
                    .as_str()
                    .is_some_and(|label| label.eq_ignore_ascii_case(tag))
            });
            Some(
                known
                    .and_then(|known| known["id"].as_i64())
                    .ok_or_else(|| Error::bad(format!("Prowlarr has no tag \"{tag}\".")))?,
            )
        }
        None => None,
    };
    settings.prowlarr_url = Some(url);
    settings.prowlarr_tag_filter = tag.filter(|tag| !tag.trim().is_empty());
    settings.prowlarr_api_key_encrypted = Some(secrets(app).hide(&key, Purpose::Kept)?);
    settings.save(&app.db).await?;
    let known = indexers::all(&app.db).await?;
    let (mut added, mut skipped) = (0, 0);
    for item in &found {
        let Some(id) = item["id"].as_i64() else {
            continue;
        };
        let numbers = categories(item);
        let fits = match wanted {
            Some(tag) => item["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|known| known.as_i64() == Some(tag))),
            None => AUDIO.iter().any(|number| numbers.contains(number)),
        };
        let url = format!("{base}/{id}/api");
        let same = known
            .iter()
            .find(|indexer| same_address(&indexer.url, &url));
        if let Some(same) = same.filter(|same| same.api_key.as_deref() != Some(key.as_str())) {
            // Prowlarr got a new key meanwhile.
            Indexer {
                api_key: Some(key.clone()),
                ..same.clone()
            }
            .change(&app.db, same.id)
            .await?;
        }
        if !fits || same.is_some() {
            skipped += 1;
            continue;
        }
        let is_usenet = item["protocol"].as_str() == Some("usenet");
        let name = item["name"].as_str().unwrap_or("Indexer");
        let own: Vec<String> = AUDIO
            .iter()
            .filter(|number| numbers.contains(number))
            .map(i64::to_string)
            .collect();
        let indexer = Indexer {
            name: if name.ends_with("(Prowlarr)") {
                name.to_owned()
            } else {
                format!("{name} (Prowlarr)")
            },
            implementation: if is_usenet { "Newznab" } else { "Torznab" }.to_owned(),
            url,
            api_key: Some(key.clone()),
            categories: Some(own.join(",")),
            is_enabled: item["enable"].as_bool().unwrap_or(true),
            ..Indexer::default()
        };
        indexer.add(&app.db).await?;
        added += 1;
    }
    app.changed();
    Ok((added, skipped))
}

fn same_address(a: &str, b: &str) -> bool {
    let plain = |url: &str| {
        let url = clean_url(url).to_lowercase();
        url.strip_suffix("/api")
            .unwrap_or(&url)
            .trim_end_matches('/')
            .to_owned()
    };
    plain(a) == plain(b)
}

/// The same value can be at the top, under `settings`, or in a list of fields.
fn value(sent: &Value, names: &[&str]) -> Option<Value> {
    let has = |value: &Value| match value {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(all) => !all.is_empty(),
        Value::Null => false,
        _ => true,
    };
    let direct = |place: &Value| {
        names
            .iter()
            .find_map(|name| find(place, name).filter(|value| has(value)).cloned())
    };
    let fields = || {
        find(sent, "fields")?.as_array()?.iter().find_map(|field| {
            let name = find(field, "name")?.as_str()?;
            names
                .iter()
                .any(|wanted| wanted.eq_ignore_ascii_case(name))
                .then(|| find(field, "value").filter(|value| has(value)).cloned())?
        })
    };
    direct(sent)
        .or_else(|| direct(find(sent, "settings")?))
        .or_else(fields)
}

fn read(sent: &Value) -> Indexer {
    let text = |names: &[&str]| {
        value(sent, names)
            .and_then(|value| value.as_str().map(|text| text.trim().to_owned()))
            .unwrap_or_default()
    };
    let (base, path) = (text(&["baseUrl", "url"]), text(&["apiPath"]));
    let numbers = value(sent, &["categories"]).map(|value| match value {
        Value::Array(all) => all
            .iter()
            .map(|number| {
                number
                    .as_str()
                    .map_or_else(|| number.to_string(), str::to_owned)
            })
            .collect::<Vec<_>>()
            .join(","),
        other => other.as_str().unwrap_or_default().to_owned(),
    });
    let implementation = text(&["implementation", "type"]);
    Indexer {
        name: Some(text(&["name", "title"]))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Prowlarr Indexer".to_owned()),
        implementation: if implementation.to_lowercase().contains("newznab") {
            "Newznab".to_owned()
        } else {
            "Torznab".to_owned()
        },
        url: if path.is_empty() || base.is_empty() {
            base
        } else {
            format!("{}/{}", base.trim_end_matches('/'), path.trim_matches('/'))
        },
        api_key: Some(text(&["apiKey"])).filter(|key| !key.is_empty()),
        categories: numbers,
        ..Indexer::default()
    }
}

/// An indexer in the form that Prowlarr reads.
fn answer(indexer: &Indexer) -> Value {
    let numbers: Vec<&str> = indexer
        .categories
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|number| !number.is_empty())
        .collect();
    let key = indexer.api_key.clone().unwrap_or_default();
    json!({
        "id": indexer.id,
        "name": indexer.name,
        "implementation": indexer.implementation,
        "baseUrl": indexer.url,
        "apiKey": key,
        "categories": numbers,
        "settings": { "baseUrl": indexer.url, "apiKey": key, "apiPath": "", "categories": numbers },
        "fields": [
            { "name": "baseUrl", "value": indexer.url },
            { "name": "apiKey", "value": key },
            { "name": "apiPath", "value": "" },
            { "name": "categories", "value": numbers },
        ],
        "tags": [],
    })
}

/// Returns the indexer, and whether it is new.
async fn take(app: &App, id: Option<i64>, sent: &Value) -> Result<(Indexer, bool)> {
    let new = read(sent);
    let all = indexers::all(&app.db).await?;
    let known = all
        .iter()
        .find(|indexer| Some(indexer.id) == id)
        .or_else(|| {
            all.iter()
                .find(|indexer| same_address(&indexer.url, &new.url))
        });
    let (id, is_new) = match known {
        Some(known) => {
            let changed = Indexer {
                name: new.name,
                implementation: new.implementation,
                url: if new.url.is_empty() {
                    known.url.clone()
                } else {
                    new.url
                },
                api_key: new.api_key.or_else(|| known.api_key.clone()),
                categories: new.categories.or_else(|| known.categories.clone()),
                ..known.clone()
            };
            changed.change(&app.db, known.id).await?;
            (known.id, false)
        }
        None => (new.add(&app.db).await?, true),
    };
    app.changed();
    Ok((indexers::one(&app.db, id).await?, is_new))
}

pub async fn status() -> Json<Value> {
    Json(json!({ "status": "ok", "version": VERSION, "api": "Listenarr" }))
}

pub async fn test() -> Response {
    (
        [("x-application-version", VERSION)],
        Json(json!({ "success": true, "message": "Test OK", "version": VERSION })),
    )
        .into_response()
}

pub async fn schema() -> Json<Value> {
    let field = |name: &str, kind: &str, required: bool, about: &str| json!({ "name": name, "type": kind, "required": required, "description": about });
    let fields = [
        field("name", "string", true, "Indexer name"),
        field("baseUrl", "string", true, "Base URL of indexer"),
        field(
            "apiPath",
            "string",
            true,
            "API path (e.g. /api or /torznab)",
        ),
        field("apiKey", "string", false, "API key or token"),
        field(
            "categories",
            "array",
            false,
            "Optional categories filter (array of integers or strings)",
        ),
    ];
    Json(
        json!([{ "fields": fields, "implementation": "Newznab" }, { "fields": fields, "implementation": "Torznab" }]),
    )
}

pub async fn about() -> Json<Value> {
    Json(json!({ "implementations": ["Newznab", "Torznab"], "schema": "/api/v1/indexer/schema" }))
}

pub async fn index(State(app): State<Shared>) -> Result<Json<Vec<Value>>> {
    Ok(Json(
        indexers::all(&app.db).await?.iter().map(answer).collect(),
    ))
}

pub async fn show(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    let known = indexers::all(&app.db)
        .await?
        .into_iter()
        .find(|indexer| indexer.id == id);
    Ok(Json(answer(&known.unwrap_or_else(|| Indexer {
        id,
        name: "Prowlarr Indexer".into(),
        implementation: "Newznab".into(),
        ..Indexer::default()
    }))))
}

pub async fn add(State(app): State<Shared>, Json(sent): Json<Value>) -> Result<Json<Value>> {
    let all = match sent {
        Value::Array(all) => all,
        one if one.is_object() => vec![one],
        _ => return Err(Error::bad("Expected JSON object or array for indexer(s)")),
    };
    let (mut new, mut skipped) = (Vec::new(), 0);
    for sent in all.iter().filter(|sent| sent.is_object()) {
        match take(&app, None, sent).await? {
            (indexer, true) => new.push(answer(&indexer)),
            (_, false) => skipped += 1,
        }
    }
    Ok(Json(
        json!({ "accepted": true, "created": new.len(), "skipped": skipped, "indexers": new }),
    ))
}

pub async fn change(
    State(app): State<Shared>,
    Path(id): Path<i64>,
    Json(sent): Json<Value>,
) -> Result<Response> {
    let (indexer, is_new) = take(&app, Some(id), &sent).await?;
    Ok((
        if is_new {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(answer(&indexer)),
    )
        .into_response())
}

pub async fn remove(State(app): State<Shared>, Path(id): Path<i64>) -> Result<Json<Value>> {
    if indexers::all(&app.db)
        .await?
        .iter()
        .any(|indexer| indexer.id == id)
    {
        indexers::remove(&app.db, id).await?;
        app.changed();
    }
    Ok(Json(json!({})))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wish {
    url: String,
    api_key: Option<String>,
    tag_filter: Option<String>,
}

pub async fn import_now(State(app): State<Shared>, Json(wish): Json<Wish>) -> Result<Json<Value>> {
    let (added, skipped) = import(
        &app,
        &wish.url,
        wish.api_key.filter(|key| !key.trim().is_empty()),
        wish.tag_filter,
    )
    .await?;
    Ok(Json(json!({ "created": added, "skipped": skipped })))
}

/// The connection as far as it may be shown.
pub async fn saved(State(app): State<Shared>) -> Result<Json<Value>> {
    let settings = Settings::load(&app.db).await?;
    Ok(Json(json!({
        "url": settings.prowlarr_url,
        "port": settings.prowlarr_port,
        "hasApiKey": settings.prowlarr_api_key_encrypted.is_some_and(|key| !key.is_empty()),
        "tagFilter": settings.prowlarr_tag_filter,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_prowlarr_sends() {
        let sent = json!({ "name": "Books", "implementation": "Torznab", "fields": [
            { "name": "baseUrl", "value": "http://localhost:9696/7/" }, { "name": "apiPath", "value": "/api" },
            { "name": "apiKey", "value": "k" }, { "name": "categories", "value": [3000, 3030] } ] });
        let indexer = read(&sent);
        assert_eq!(
            (
                indexer.name.as_str(),
                indexer.url.as_str(),
                indexer.categories.as_deref()
            ),
            ("Books", "http://localhost:9696/7/api", Some("3000,3030"))
        );
        assert!(
            same_address(&indexer.url, "http://localhost:9696/7/api")
                && same_address("http://localhost:9696/7", &indexer.url)
        );
        assert!(!same_address("http://localhost:9696/17/api", &indexer.url));
    }
}
