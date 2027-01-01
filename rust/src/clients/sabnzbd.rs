//! SABnzbd.

use reqwest::multipart::{Form, Part};
use serde_json::Value;
use time::OffsetDateTime;

use super::{
    Client,
    work::{HTTP, Item, Listing, State, Which, has_category},
};
use crate::{
    error::{Error, Result},
    http,
};

/// This many of a list are asked for at once.
const MOST: usize = 100;

fn key(client: &Client) -> Result<String> {
    client.setting("apiKey").ok_or_else(|| {
        Error::bad(format!(
            "{} needs its API key. It is in SABnzbd under Config, General.",
            client.name
        ))
    })
}

fn problem(client: &Client, text: &str) -> Error {
    Error::bad(format!("{}: {}", client.name, http::hide_keys(text)))
}

async fn read(client: &Client, request: reqwest::RequestBuilder) -> Result<Value> {
    let response = request
        .send()
        .await
        .map_err(|error| problem(client, &http::explain(&error)))?;
    if !response.status().is_success() {
        return Err(problem(client, &http::explain_status(response.status())));
    }
    let bytes = http::read(response, 32 << 20).await?;
    let text = String::from_utf8_lossy(&bytes);
    // A wrong key is answered in words, whatever was asked for.
    let answer: Value = serde_json::from_str(&text).map_err(|_| {
        problem(
            client,
            text.trim().lines().next().unwrap_or("It gave no answer."),
        )
    })?;
    match answer["error"].as_str().filter(|error| !error.is_empty()) {
        Some(error) => Err(problem(client, error)),
        None => Ok(answer),
    }
}

async fn ask(client: &Client, fields: &[(&str, &str)]) -> Result<Value> {
    let request = HTTP
        .get(format!("{}/api", client.address()))
        .query(fields)
        .query(&[("output", "json"), ("apikey", &key(client)?)]);
    read(client, request).await
}

pub async fn test(client: &Client) -> Result<String> {
    // The version is told to everybody, and the queue only with the right key.
    ask(client, &[("mode", "queue"), ("limit", "1")]).await?;
    let version = ask(client, &[("mode", "version")]).await?;
    Ok(format!(
        "It works. SABnzbd {} answered.",
        version["version"].as_str().unwrap_or_default()
    ))
}

pub async fn add(client: &Client, nzb: &str, title: &str) -> Result<String> {
    let category = client.category().unwrap_or_else(|| "audiobooks".to_owned());
    let mut fields = vec![
        ("mode", "addfile"),
        ("output", "json"),
        ("nzbname", title),
        ("cat", &category),
    ];
    let key = key(client)?;
    fields.push(("apikey", &key));
    match client
        .setting("recentPriority")
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "" | "default" => {}
        "force" => fields.push(("priority", "2")),
        "high" => fields.push(("priority", "1")),
        "low" => fields.push(("priority", "-1")),
        _ => fields.push(("priority", "0")),
    }
    let name = format!("{}.nzb", crate::naming::safe(title));
    let part = Part::text(nzb.to_owned())
        .file_name(name)
        .mime_str("application/x-nzb")?;
    let request = HTTP
        .post(format!("{}/api", client.address()))
        .query(&fields)
        .multipart(Form::new().part("name", part));
    let answer = read(client, request).await?;
    let id = answer["nzo_ids"]
        .as_array()
        .and_then(|ids| ids.first())
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());
    id.map(str::to_owned).ok_or_else(|| {
        problem(
            client,
            "It did not take the download. It may have it already.",
        )
    })
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .unwrap_or(0.0)
}

/// "1:02:03" or "2 days 1:02:03" in seconds.
fn seconds(text: &str) -> Option<i64> {
    let (days, clock) = match text.split_once(" day") {
        Some((days, rest)) => (
            days.trim().parse().unwrap_or(0),
            rest.trim_start_matches('s').trim(),
        ),
        None => (0, text.trim()),
    };
    let clock = clock
        .split(':')
        .try_fold(0i64, |sum, part| Some(sum * 60 + part.parse::<i64>().ok()?))?;
    Some(days * 86_400 + clock).filter(|seconds| *seconds > 0)
}

#[allow(clippy::cast_possible_truncation)]
fn in_queue(slot: &Value, speed: i64) -> Option<Item> {
    let text = |name: &str| slot[name].as_str().unwrap_or_default();
    let id = Some(text("nzo_id")).filter(|id| !id.is_empty())?;
    let size = (number(&slot["mb"]) * 1_048_576.0) as i64;
    let left = (number(&slot["mbleft"]) * 1_048_576.0) as i64;
    let is_locked = slot["labels"]
        .as_array()
        .is_some_and(|labels| labels.iter().any(|label| label == "ENCRYPTED"));
    let state = match text("status").to_lowercase().as_str() {
        "paused" if is_locked => State::Failed,
        "paused" => State::Paused,
        "downloading" | "checking" | "extracting" | "moving" | "fetching" | "grabbing" => {
            State::Downloading
        }
        "failed" => State::Failed,
        _ => State::Queued,
    };
    Some(Item {
        id: id.to_owned(),
        title: text("filename").to_owned(),
        state,
        progress: number(&slot["percentage"]).clamp(0.0, 100.0),
        size,
        // It is only there when it is in the history.
        done: (size - left).clamp(0, (size - 1).max(0)),
        speed: if state == State::Downloading {
            speed
        } else {
            0
        },
        seconds_left: seconds(text("timeleft")),
        problem: is_locked
            .then(|| "The files are encrypted, and the password is missing or wrong".to_owned()),
        ..Item::default()
    })
}

fn in_history(slot: &Value) -> Option<Item> {
    let text = |name: &str| slot[name].as_str().unwrap_or_default();
    let id = Some(text("nzo_id")).filter(|id| !id.is_empty())?;
    let state = match text("status").to_lowercase().as_str() {
        "completed" => State::Completed,
        "failed" => State::Failed,
        // Checking, repairing and unpacking.
        _ => State::Downloading,
    };
    let size = slot["bytes"].as_i64().unwrap_or(0);
    let reason = text("fail_message").trim();
    let storage = Some(text("storage").trim())
        .filter(|path| !path.is_empty())
        .map(str::to_owned);
    Some(Item {
        id: id.to_owned(),
        title: text("name").to_owned(),
        state,
        progress: match state {
            State::Completed => 100.0,
            State::Downloading => 99.0,
            _ => 0.0,
        },
        size,
        done: if state == State::Downloading {
            (size - 1).max(0)
        } else {
            size
        },
        added: slot["completed"]
            .as_i64()
            .and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()),
        problem: (state == State::Failed).then(|| {
            if reason.is_empty() {
                "SABnzbd marked the download as failed without a reason".to_owned()
            } else {
                format!("SABnzbd: {reason}")
            }
        }),
        may_move: state == State::Completed
            && storage
                .as_deref()
                .is_some_and(|path| is_named_after(path, text("name"))),
        content: storage,
        ..Item::default()
    })
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Whether a folder belongs to one download alone. Otherwise others can have their files in it too.
pub fn is_named_after(path: &str, title: &str) -> bool {
    let wanted = letters(title);
    let names: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .rev()
        .take(2)
        .collect();
    names
        .first()
        .is_some_and(|name| crate::import::is_audio(std::path::Path::new(name)))
        || !wanted.is_empty() && names.iter().any(|name| letters(name).starts_with(&wanted))
}

fn slots<'a>(answer: &'a Value, name: &str) -> Result<&'a Vec<Value>> {
    answer[name]["slots"]
        .as_array()
        .ok_or_else(|| Error::bad("SABnzbd gave an answer that Listenarr does not understand."))
}

pub async fn list(client: &Client, which: Which<'_>) -> Result<Listing> {
    let queue = ask(client, &[("mode", "queue")]).await?;
    let speed = &queue["queue"]["kbpersec"];
    #[allow(clippy::cast_possible_truncation)]
    let speed = (number(speed) * 1024.0) as i64;
    let all = slots(&queue, "queue")?;
    let is_whole = queue["queue"]["noofslots"]
        .as_u64()
        .is_none_or(|count| count == all.len() as u64);
    let mut listing = Listing {
        items: Vec::new(),
        is_complete: is_whole,
    };
    for slot in all {
        let category = slot["cat"].as_str().unwrap_or_default();
        let Some(item) = in_queue(slot, speed) else {
            listing.is_complete = false;
            continue;
        };
        if which.has(&item.id)
            && (matches!(which, Which::Only(_)) || has_category(client, category))
        {
            listing.items.push(item);
        }
    }
    match which {
        Which::All => {
            let history = ask(client, &[("mode", "history"), ("limit", "30")]).await?;
            for slot in slots(&history, "history")? {
                let category = slot["category"].as_str().unwrap_or_default();
                let item = in_history(slot).filter(|item| {
                    has_category(client, category)
                        && !listing.items.iter().any(|known| known.id == item.id)
                });
                listing.items.extend(item);
            }
        }
        Which::Only(ids) => {
            let missing: Vec<&str> = ids
                .iter()
                .map(String::as_str)
                .filter(|id| {
                    !listing
                        .items
                        .iter()
                        .any(|item| item.id.eq_ignore_ascii_case(id))
                })
                .collect();
            for some in missing.chunks(MOST / 2) {
                let history = ask(
                    client,
                    &[
                        ("mode", "history"),
                        ("limit", &MOST.to_string()),
                        ("nzo_ids", &some.join(",")),
                    ],
                )
                .await?;
                listing.items.extend(
                    slots(&history, "history")?
                        .iter()
                        .filter_map(in_history)
                        .filter(|item| which.has(&item.id)),
                );
            }
        }
    }
    Ok(listing)
}

pub async fn remove(client: &Client, id: &str, with_files: bool) -> Result<()> {
    let files = if with_files { "1" } else { "0" };
    for mode in ["queue", "history"] {
        ask(
            client,
            &[
                ("mode", mode),
                ("name", "delete"),
                ("value", id),
                ("del_files", files),
            ],
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_lists() {
        let slot = serde_json::json!({ "nzo_id": "SABnzbd_nzo_a", "filename": "A Book", "status": "Downloading", "mb": "100.0",
            "mbleft": "25.0", "percentage": "75", "timeleft": "0:01:30", "labels": [] });
        let item = in_queue(&slot, 5).unwrap();
        assert_eq!(
            (item.state, item.size, item.done, item.seconds_left),
            (State::Downloading, 104_857_600, 78_643_200, Some(90))
        );
        let locked =
            serde_json::json!({ "nzo_id": "b", "status": "Paused", "labels": ["ENCRYPTED"] });
        assert_eq!(in_queue(&locked, 0).unwrap().state, State::Failed);
        let done = serde_json::json!({ "nzo_id": "c", "name": "A Book", "status": "Completed", "bytes": 10, "storage": "D:\\done\\A Book" });
        let item = in_history(&done).unwrap();
        assert!(item.may_move && item.state == State::Completed && item.content.is_some());
        let failed = serde_json::json!({ "nzo_id": "d", "name": "x", "status": "Failed", "fail_message": "Too many missing articles" });
        assert_eq!(
            in_history(&failed).unwrap().problem.as_deref(),
            Some("SABnzbd: Too many missing articles")
        );
        assert_eq!(seconds("1 day 1:00:00"), Some(90_000));
        assert!(!is_named_after("D:\\done", "A Book"));
    }
}
