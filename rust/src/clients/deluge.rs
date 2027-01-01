//! Deluge, over its web page.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::header;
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

static SESSIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

fn problem(client: &Client, text: &str) -> Error {
    Error::bad(format!("{}: {text}", client.name))
}

/// The answer, or the number of the error with its words.
async fn call_once(
    client: &Client,
    method: &str,
    params: &Value,
) -> Result<std::result::Result<Value, (i64, String)>> {
    let address = format!("{}/json", client.address());
    let cookie = SESSIONS.lock().unwrap().get(&address).cloned();
    let mut request = HTTP
        .post(&address)
        .json(&json!({ "method": method, "params": params, "id": 1 }));
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let response = request
        .send()
        .await
        .map_err(|error| problem(client, &http::explain(&error)))?;
    if !response.status().is_success() {
        return Err(problem(client, &http::explain_status(response.status())));
    }
    let new = response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|new| new.to_str().ok()?.split(';').next().map(str::to_owned));
    if let Some(new) = new {
        SESSIONS.lock().unwrap().insert(address, new);
    }
    let bytes = http::read(response, 64 << 20).await?;
    let mut answer: Value = serde_json::from_slice(&bytes).map_err(|_| {
        problem(
            client,
            "It gave an answer that Listenarr does not understand.",
        )
    })?;
    Ok(match &answer["error"] {
        Value::Null => Ok(answer["result"].take()),
        error => Err((
            error["code"].as_i64().unwrap_or(0),
            error["message"]
                .as_str()
                .unwrap_or("It did not say why.")
                .to_owned(),
        )),
    })
}

async fn sign_in(client: &Client) -> Result<()> {
    if call_once(client, "auth.login", &json!([client.password])).await? != Ok(Value::Bool(true)) {
        return Err(problem(client, "It does not accept the password."));
    }
    // The web page is a program of its own, which has to be connected to the one that downloads.
    if call_once(client, "web.connected", &json!([])).await? != Ok(Value::Bool(true)) {
        let hosts = call_once(client, "web.get_hosts", &json!([]))
            .await?
            .unwrap_or_default();
        let host = hosts[0][0].as_str().ok_or_else(|| {
            problem(
                client,
                "Its web page is not connected to Deluge. Connect it there.",
            )
        })?;
        if let Err((_, text)) = call_once(client, "web.connect", &json!([host])).await? {
            return Err(problem(client, &text));
        }
    }
    Ok(())
}

async fn call(client: &Client, method: &str, params: Value) -> Result<Value> {
    let mut answer = call_once(client, method, &params).await?;
    // 1 stands for a session that has ended, and 2 for a method that is not there without a connection.
    if matches!(answer, Err((1 | 2, _))) {
        sign_in(client).await?;
        answer = call_once(client, method, &params).await?;
    }
    answer.map_err(|(_, text)| problem(client, text.lines().next().unwrap_or_default()))
}

pub async fn test(client: &Client) -> Result<String> {
    SESSIONS
        .lock()
        .unwrap()
        .remove(&format!("{}/json", client.address()));
    sign_in(client).await?;
    let version = call(client, "daemon.info", json!([]))
        .await
        .unwrap_or_default();
    Ok(format!(
        "It works. Deluge {} answered.",
        version.as_str().unwrap_or_default()
    ))
}

pub async fn add(
    client: &Client,
    hash: &str,
    file: Option<&[u8]>,
    magnet: Option<&str>,
    title: &str,
) -> Result<String> {
    let mut options = json!({ "add_paused": client.setting("initialState").is_some_and(|state| state.eq_ignore_ascii_case("pause")) });
    if !client.download_path.trim().is_empty() {
        options["download_location"] = client.download_path.clone().into();
    }
    let id = if let Some(file) = file {
        let name = format!("{}.torrent", crate::naming::safe(title));
        call(
            client,
            "core.add_torrent_file",
            json!([name, STANDARD.encode(file), options]),
        )
        .await?
    } else {
        call(client, "core.add_torrent_magnet", json!([magnet, options])).await?
    };
    // It answers with nothing when it has the torrent already.
    let id = id.as_str().map(str::to_owned).ok_or_else(|| {
        problem(
            client,
            &format!("It did not take the torrent {hash}. It may have it already."),
        )
    })?;
    if let Some(category) = client.category() {
        set_category(client, &id, &category).await?;
    }
    Ok(id)
}

const FIELDS: [&str; 17] = [
    "hash",
    "name",
    "state",
    "progress",
    "total_wanted",
    "total_wanted_done",
    "download_payload_rate",
    "eta",
    "num_seeds",
    "total_seeds",
    "num_peers",
    "ratio",
    "time_added",
    "message",
    "save_path",
    "label",
    "is_finished",
];

#[allow(clippy::cast_possible_truncation)]
fn item(id: &str, torrent: &Value) -> Item {
    let number = |name: &str| torrent[name].as_f64().map(|number| number as i64);
    let progress = torrent["progress"].as_f64().unwrap_or(0.0);
    let is_done = torrent["is_finished"] == true;
    let name = torrent["state"].as_str().unwrap_or_default();
    let state = match name {
        "Seeding" | "Paused" | "Queued" if is_done => State::Completed,
        "Paused" | "Error" => State::Paused,
        "Queued" => State::Queued,
        _ => State::Downloading,
    };
    let speed = number("download_payload_rate").unwrap_or(0);
    let folder = torrent["save_path"]
        .as_str()
        .filter(|path| !path.is_empty())
        .map(str::to_owned);
    let files: Vec<String> = torrent["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| file["path"].as_str().map(str::to_owned))
        .collect();
    Item {
        id: id.to_owned(),
        title: torrent["name"].as_str().unwrap_or_default().to_owned(),
        state,
        progress,
        size: number("total_wanted").unwrap_or(0),
        done: number("total_wanted_done").unwrap_or(0),
        speed,
        seconds_left: number("eta").filter(|eta| *eta > 0),
        seeders: number("total_seeds")
            .filter(|seeds| *seeds >= 0)
            .or_else(|| number("num_seeds")),
        leechers: number("num_peers"),
        ratio: torrent["ratio"].as_f64().filter(|ratio| *ratio >= 0.0),
        added: number("time_added").and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()),
        is_stalled: name == "Downloading" && speed == 0 && number("num_seeds").unwrap_or(0) == 0,
        problem: (name == "Error").then(|| {
            format!(
                "Deluge: {}",
                torrent["message"].as_str().unwrap_or_default()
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
        may_move: is_done && name == "Paused",
        folder,
    }
}

pub async fn list(client: &Client, which: Which<'_>) -> Result<Listing> {
    let mut fields = FIELDS.to_vec();
    let filter = match which {
        Which::Only(ids) => {
            fields.push("files");
            json!({ "id": ids.iter().map(|id| id.to_lowercase()).collect::<Vec<_>>() })
        }
        Which::All => json!({}),
    };
    let answer = call(client, "core.get_torrents_status", json!([filter, fields])).await?;
    let torrents = answer.as_object().ok_or_else(|| {
        problem(
            client,
            "It gave an answer that Listenarr does not understand.",
        )
    })?;
    let category = client.category();
    let items = torrents
        .iter()
        .filter(|(id, _)| which.has(id))
        .filter(|(_, torrent)| {
            matches!(which, Which::Only(_))
                || category.as_deref().is_none_or(|own| {
                    torrent["label"]
                        .as_str()
                        .is_some_and(|label| label.eq_ignore_ascii_case(own))
                })
        })
        .map(|(id, torrent)| item(id, torrent))
        .collect();
    Ok(Listing {
        items,
        is_complete: true,
    })
}

pub async fn remove(client: &Client, id: &str, with_files: bool) -> Result<()> {
    match call(
        client,
        "core.remove_torrent",
        json!([id.to_lowercase(), with_files]),
    )
    .await
    {
        Err(error)
            if list(client, Which::Only(&[id.to_owned()]))
                .await
                .is_ok_and(|listing| !listing.items.is_empty()) =>
        {
            Err(error)
        }
        _ => Ok(()),
    }
}

/// Labels are a plugin. Without it, there are no categories.
pub async fn set_category(client: &Client, id: &str, category: &str) -> Result<()> {
    let label = category.to_lowercase();
    let known = call(client, "label.get_labels", json!([]))
        .await
        .map_err(|_| {
            problem(
                client,
                "Switch its plugin \"Label\" on, or leave the category empty.",
            )
        })?;
    if !known
        .as_array()
        .is_some_and(|known| known.iter().any(|known| *known == label))
    {
        call(client, "label.add", json!([label])).await?;
    }
    call(client, "label.set_torrent", json!([id, label]))
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_torrent() {
        let torrent = json!({ "name": "A Book", "state": "Seeding", "progress": 100.0, "total_wanted": 10, "total_wanted_done": 10,
            "is_finished": true, "save_path": "/data", "files": [{ "path": "A Book.m4b" }], "total_seeds": 5 });
        let item = item("ab", &torrent);
        assert_eq!((item.state, item.seeders), (State::Completed, Some(5)));
        assert_eq!(item.content.as_deref(), Some("/data/A Book.m4b"));
    }
}
