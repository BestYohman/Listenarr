//! Transmission.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::StatusCode;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::{
    Client,
    work::{HTTP, Item, Listing, State, Which, content_of, join},
};
use crate::{
    error::{Error, Result},
    http,
};

const SESSION: &str = "X-Transmission-Session-Id";
static SESSIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

fn problem(client: &Client, text: &str) -> Error {
    Error::bad(format!("{}: {text}", client.name))
}

fn address(client: &Client) -> String {
    let base = client.address();
    if client.setting("urlBase").is_some() {
        format!("{base}/rpc")
    } else {
        format!("{base}/transmission/rpc")
    }
}

async fn call(client: &Client, method: &str, arguments: Value) -> Result<Value> {
    let address = address(client);
    for attempt in 0..2 {
        let session = SESSIONS
            .lock()
            .unwrap()
            .get(&address)
            .cloned()
            .unwrap_or_default();
        let mut request = HTTP
            .post(&address)
            .header(SESSION, session)
            .json(&json!({ "method": method, "arguments": arguments }));
        if !client.username.is_empty() {
            request = request.basic_auth(&client.username, Some(&client.password));
        }
        let response = request
            .send()
            .await
            .map_err(|error| problem(client, &http::explain(&error)))?;
        // That is how it gives the number of a new session.
        if response.status() == StatusCode::CONFLICT && attempt == 0 {
            let new = response
                .headers()
                .get(SESSION)
                .and_then(|new| new.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            SESSIONS.lock().unwrap().insert(address.clone(), new);
            continue;
        }
        if !response.status().is_success() {
            return Err(problem(client, &http::explain_status(response.status())));
        }
        let bytes = http::read(response, 64 << 20).await?;
        let mut answer: Value = serde_json::from_slice(&bytes).map_err(|_| {
            problem(
                client,
                "It gave an answer that Listenarr does not understand.",
            )
        })?;
        return match answer["result"].as_str() {
            Some("success") => Ok(answer["arguments"].take()),
            other => Err(problem(client, other.unwrap_or("It gave no answer."))),
        };
    }
    Err(problem(client, "It does not start a session."))
}

pub async fn test(client: &Client) -> Result<String> {
    let session = call(client, "session-get", json!({ "fields": ["version"] })).await?;
    Ok(format!(
        "It works. Transmission {} answered.",
        session["version"].as_str().unwrap_or_default()
    ))
}

pub async fn add(client: &Client, file: Option<&[u8]>, magnet: Option<&str>) -> Result<String> {
    let mut arguments = match (file, magnet) {
        (Some(file), _) => json!({ "metainfo": STANDARD.encode(file) }),
        (None, magnet) => json!({ "filename": magnet }),
    };
    if !client.download_path.trim().is_empty() {
        arguments["download-dir"] = client.download_path.clone().into();
    }
    if let Some(category) = client.category() {
        arguments["labels"] = json!([category]);
    }
    if client
        .setting("initialState")
        .is_some_and(|state| state.eq_ignore_ascii_case("pause"))
    {
        arguments["paused"] = true.into();
    }
    let answer = call(client, "torrent-add", arguments).await?;
    if answer.get("torrent-duplicate").is_some() {
        return Err(problem(client, "It has this torrent already."));
    }
    answer["torrent-added"]["hashString"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| problem(client, "It did not take the torrent."))
}

const FIELDS: [&str; 20] = [
    "hashString",
    "name",
    "status",
    "percentDone",
    "sizeWhenDone",
    "leftUntilDone",
    "rateDownload",
    "eta",
    "peersSendingToUs",
    "peersGettingFromUs",
    "uploadRatio",
    "addedDate",
    "error",
    "errorString",
    "downloadDir",
    "labels",
    "isFinished",
    "isStalled",
    "metadataPercentComplete",
    "trackerStats",
];

fn item(torrent: &Value) -> Option<Item> {
    let id = torrent["hashString"]
        .as_str()
        .filter(|hash| !hash.is_empty())?
        .to_owned();
    let number = |name: &str| torrent[name].as_i64();
    let progress = torrent["percentDone"].as_f64().unwrap_or(0.0) * 100.0;
    let (size, left) = (
        number("sizeWhenDone").unwrap_or(0),
        number("leftUntilDone").unwrap_or(0),
    );
    let is_done = size > 0
        && left == 0
        && torrent["metadataPercentComplete"]
            .as_f64()
            .is_none_or(|part| part >= 1.0);
    let code = number("status").unwrap_or(0);
    let state = match code {
        // Stopped, and seeding.
        0 | 5 | 6 if is_done => State::Completed,
        0 => State::Paused,
        3 => State::Queued,
        _ => State::Downloading,
    };
    let seeds = torrent["trackerStats"]
        .as_array()
        .and_then(|trackers| {
            trackers
                .iter()
                .filter_map(|tracker| tracker["seederCount"].as_i64())
                .max()
        })
        .filter(|seeds| *seeds >= 0);
    let folder = torrent["downloadDir"]
        .as_str()
        .filter(|path| !path.is_empty())
        .map(str::to_owned);
    let files: Vec<String> = torrent["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| file["name"].as_str().map(str::to_owned))
        .collect();
    Some(Item {
        title: torrent["name"].as_str().unwrap_or_default().to_owned(),
        state,
        progress,
        size,
        done: (size - left).max(0),
        speed: number("rateDownload").unwrap_or(0),
        seconds_left: number("eta").filter(|eta| *eta > 0),
        seeders: seeds.or_else(|| number("peersSendingToUs")),
        leechers: number("peersGettingFromUs"),
        ratio: torrent["uploadRatio"]
            .as_f64()
            .filter(|ratio| *ratio >= 0.0),
        added: number("addedDate").and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()),
        is_stalled: state == State::Downloading && (torrent["isStalled"] == true || size == 0),
        // 1 and 2 only mean that a tracker did not answer.
        problem: (number("error") == Some(3)).then(|| {
            format!(
                "Transmission: {}",
                torrent["errorString"].as_str().unwrap_or_default()
            )
        }),
        content: folder.as_deref().and_then(|folder| {
            content_of(folder, &files)
                .or_else(|| torrent["name"].as_str().map(|name| join(folder, name)))
        }),
        files: folder
            .as_deref()
            .map(|folder| files.iter().map(|file| join(folder, file)).collect())
            .unwrap_or_default(),
        may_move: is_done && code == 0 && torrent["isFinished"] == true,
        folder,
        id,
    })
}

pub async fn list(client: &Client, which: Which<'_>) -> Result<Listing> {
    let mut fields = FIELDS.to_vec();
    let mut arguments = json!({});
    if let Which::Only(ids) = which {
        arguments["ids"] = json!(ids);
        fields.push("files");
    }
    arguments["fields"] = json!(fields);
    let answer = call(client, "torrent-get", arguments).await?;
    let torrents = answer["torrents"].as_array().ok_or_else(|| {
        problem(
            client,
            "It gave an answer that Listenarr does not understand.",
        )
    })?;
    let category = client.category();
    let is_ours = |torrent: &Value| match (&which, &category) {
        (Which::Only(_), _) | (_, None) => true,
        (Which::All, Some(category)) => torrent["labels"].as_array().is_some_and(|labels| {
            labels.iter().any(|label| {
                label
                    .as_str()
                    .is_some_and(|label| label.eq_ignore_ascii_case(category))
            })
        }),
    };
    let items = torrents
        .iter()
        .filter(|torrent| is_ours(torrent))
        .filter_map(item)
        .filter(|item| which.has(&item.id))
        .collect();
    Ok(Listing {
        items,
        is_complete: true,
    })
}

pub async fn remove(client: &Client, id: &str, with_files: bool) -> Result<()> {
    call(
        client,
        "torrent-remove",
        json!({ "ids": [id], "delete-local-data": with_files }),
    )
    .await
    .map(drop)
}

pub async fn set_category(client: &Client, id: &str, category: &str) -> Result<()> {
    call(
        client,
        "torrent-set",
        json!({ "ids": [id], "labels": [category] }),
    )
    .await
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_torrent() {
        let done = json!({ "hashString": "ab", "name": "A Book", "status": 6, "percentDone": 1.0, "sizeWhenDone": 10, "leftUntilDone": 0,
            "downloadDir": "/data", "files": [{ "name": "A Book/1.mp3" }, { "name": "A Book/2.mp3" }] });
        let item = item(&done).unwrap();
        assert_eq!(item.state, State::Completed);
        assert_eq!(item.content.as_deref(), Some("/data/A Book"));
        assert_eq!(item.files, ["/data/A Book/1.mp3", "/data/A Book/2.mp3"]);
        assert!(!item.may_move);
        // Without its list of files it has no size yet.
        let magnet = json!({ "hashString": "ab", "status": 4, "percentDone": 0.0, "sizeWhenDone": 0, "leftUntilDone": 0, "metadataPercentComplete": 0.0 });
        let item = super::item(&magnet).unwrap();
        assert!(item.state == State::Downloading && item.is_stalled);
    }
}
