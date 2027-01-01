//! The API of abook.link. Only its own addresses are used, with the key of the account.

use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use super::{Kind, Trouble, budget::Ask};
use crate::{App, dates::Moment, http, search::in_words};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    #[serde(deserialize_with = "text")]
    pub id: String,
    pub subject: Option<String>,
    pub created_at: Option<String>,
    pub book: Option<Book>,
    pub details: Option<Details>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Book {
    pub title: Option<String>,
    pub author: Option<String>,
    pub narrator: Option<String>,
    pub publisher: Option<String>,
    pub duration: Option<String>,
    pub abridged: Option<String>,
    pub format: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Details {
    pub narrator: Option<String>,
    pub format: Option<String>,
    pub duration: Option<String>,
    pub size_bytes: Option<i64>,
}

/// What a book is called on Usenet, and the password of its files. Never written to the log.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Unlocked {
    pub search_string: Option<String>,
    pub password: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Page {
    items: Option<Vec<Entry>>,
}

/// Numbers are sometimes sent as numbers and sometimes as text.
fn text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => text,
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    })
}

/// Two words of the same length at most, as the site allows no more.
fn shorten(words: &str) -> &str {
    let Some((end, _)) = words.char_indices().nth(120) else {
        return words;
    };
    let start = &words[..end];
    start
        .rfind(' ')
        .filter(|end| *end > 0)
        .map_or(start, |end| &start[..end])
}

pub async fn find(app: &App, key: Option<&str>, words: &str) -> Result<Vec<Entry>, Trouble> {
    let path = format!("/books?limit=50&q={}", urlencoding::encode(shorten(words)));
    Ok(send::<Page>(app, Ask::Lookup, Method::GET, &path, key)
        .await?
        .items
        .unwrap_or_default())
}

pub async fn details(app: &App, key: Option<&str>, id: i64) -> Result<Entry, Trouble> {
    send(app, Ask::Lookup, Method::GET, &format!("/books/{id}"), key).await
}

pub async fn unlock(app: &App, key: Option<&str>, id: i64) -> Result<Unlocked, Trouble> {
    send(
        app,
        Ask::Unlock,
        Method::POST,
        &format!("/books/{id}/unlock"),
        key,
    )
    .await
}

pub async fn find_problem(app: &App, key: Option<&str>) -> Option<String> {
    match send::<Value>(app, Ask::Check, Method::GET, "/capabilities", key).await {
        Ok(answer) => {
            let scopes = answer.get("scopes").and_then(Value::as_array);
            let is_missing =
                scopes.is_some_and(|scopes| !scopes.iter().any(|scope| scope == "releases:unlock"));
            is_missing.then(|| "This key can look books up but not unlock them. Make a key of the kind \"Look up and unlock\".".to_owned())
        }
        Err(trouble) => Some(trouble.text),
    }
}

/// Every request goes through here, and so through the budget.
async fn send<T: DeserializeOwned>(
    app: &App,
    ask: Ask,
    method: Method,
    path: &str,
    key: Option<&str>,
) -> Result<T, Trouble> {
    let key = key.unwrap_or_default().trim();
    if key.is_empty() || !key.chars().all(|letter| letter.is_ascii_graphic()) {
        return Err(Trouble::new(
            Kind::KeyRefused,
            "Enter your abook.link API key.",
        ));
    }
    app.abook.budget.take(ask, Moment::now())?;
    let result = send_once(app, method, path, key).await;
    match &result {
        Ok(_) => app.abook.budget.answered(Moment::now()),
        Err(trouble) => {
            if let Some(reason) = app.abook.budget.refused(trouble, ask, Moment::now()) {
                super::turn_off(app, &reason).await;
            }
        }
    }
    result
}

async fn send_once<T: DeserializeOwned>(
    app: &App,
    method: Method,
    path: &str,
    key: &str,
) -> Result<T, Trouble> {
    let unreachable = || {
        Trouble::new(
            Kind::Unreachable,
            "abook.link could not be reached, or gave an answer Listenarr does not understand.",
        )
    };
    let response = http::STAY
        .request(
            method,
            format!("{}/api/abook/v1{path}", app.abook.sites.abook),
        )
        .bearer_auth(key)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|_| unreachable())?;
    let status = response.status();
    let wait = http::retry_after(&response);
    let bytes = http::read(response, 8 << 20)
        .await
        .map_err(|_| unreachable())?;
    if status.is_success() {
        return serde_json::from_slice(&bytes).map_err(|_| unreachable());
    }
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    Err(problem(
        status,
        answer["error"]["code"].as_str().unwrap_or_default(),
        wait,
    ))
}

fn problem(status: StatusCode, code: &str, wait: Option<Duration>) -> Trouble {
    let later = wait.map_or_else(|| "later".to_owned(), in_words);
    let (kind, text) = match (status.as_u16(), code) {
        (429, "unlock_limit") => {
            (Kind::UnlockLimit, format!("You have reached abook.link's daily limit for unlocking books. Try again {later}."))
        }
        (429, _) => (Kind::TooManyRequests, format!("abook.link asks Listenarr to slow down. Try again {later}.")),
        (401, _) => (
            Kind::KeyRefused,
            "abook.link does not accept your API key. It may have expired or been revoked. Make a new one there and enter it in the indexer.".to_owned(),
        ),
        (_, "insufficient_scope") => {
            (Kind::KeyRefused, "Your abook.link API key cannot unlock books. Make a key of the kind \"Look up and unlock\".".to_owned())
        }
        (_, "thanks_forbidden" | "no_release") | (404, _) => {
            (Kind::ReleaseGone, "abook.link has no download for this release that your account can unlock.".to_owned())
        }
        (403, _) => (Kind::KeyRefused, "abook.link does not give your account access at the moment.".to_owned()),
        (code, _) => (Kind::Unreachable, format!("abook.link answered with an error ({code}). Try again later.")),
    };
    Trouble { kind, text, wait }
}
