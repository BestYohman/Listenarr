//! qBittorrent.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use reqwest::{
    RequestBuilder, Response, StatusCode, header,
    multipart::{Form, Part},
};
use serde_json::Value;
use time::OffsetDateTime;

use super::{
    Client,
    work::{HTTP, Item, Listing, State, Which, content_of, join},
};
use crate::{
    error::{Error, Result},
    http,
};

/// The sign-ins, by address and name. qBittorrent shuts out who signs in too often.
static SESSIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

fn problem(client: &Client, text: &str) -> Error {
    Error::bad(format!("{}: {text}", client.name))
}

fn session_key(client: &Client) -> String {
    format!(
        "{}\n{}\n{}",
        client.address(),
        client.username,
        client.password
    )
}

async fn sign_in(client: &Client) -> Result<String> {
    let base = client.address();
    let response = HTTP
        .post(format!("{base}/api/v2/auth/login"))
        .header(header::REFERER, &base)
        .form(&[
            ("username", &client.username),
            ("password", &client.password),
        ])
        .send()
        .await
        .map_err(|error| problem(client, &http::explain(&error)))?;
    let status = response.status();
    let cookie = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|cookie| cookie.to_str().ok()?.split(';').next())
        .map(str::to_owned)
        .collect::<Vec<_>>()
        .join("; ");
    if status == StatusCode::FORBIDDEN {
        return Err(problem(
            client,
            "It does not let Listenarr sign in for now, because of too many wrong passwords.",
        ));
    }
    if status == StatusCode::NOT_FOUND {
        return Err(problem(client, "There is no qBittorrent at this address."));
    }
    let answer = response.text().await.unwrap_or_default();
    if !status.is_success()
        || answer.trim() == "Fails."
        || cookie.is_empty() && status != StatusCode::NO_CONTENT && answer.trim() != "Ok."
    {
        return Err(problem(client, "It does not accept the name and password."));
    }
    SESSIONS
        .lock()
        .unwrap()
        .insert(session_key(client), cookie.clone());
    Ok(cookie)
}

/// Signs in only when it has to. Inside the home network it often does not.
async fn send(client: &Client, request: impl Fn() -> RequestBuilder) -> Result<Response> {
    let base = client.address();
    let with = |cookie: &str| {
        let request = request().header(header::REFERER, &base);
        if cookie.is_empty() {
            request
        } else {
            request.header(header::COOKIE, cookie)
        }
    };
    let explain = |error: reqwest::Error| problem(client, &http::explain(&error));
    let known = SESSIONS
        .lock()
        .unwrap()
        .get(&session_key(client))
        .cloned()
        .unwrap_or_default();
    let response = with(&known).send().await.map_err(explain)?;
    if !matches!(
        response.status(),
        StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED
    ) {
        return Ok(response);
    }
    if client.username.is_empty() && client.password.is_empty() {
        return Err(problem(client, "It wants a name and password."));
    }
    let cookie = sign_in(client).await?;
    with(&cookie).send().await.map_err(explain)
}

async fn get(client: &Client, path: &str, query: &[(&str, &str)]) -> Result<Value> {
    let response = send(client, || {
        HTTP.get(format!("{}/api/v2/{path}", client.address()))
            .query(query)
    })
    .await?;
    if !response.status().is_success() {
        return Err(problem(client, &http::explain_status(response.status())));
    }
    let bytes = http::read(response, 64 << 20).await?;
    serde_json::from_slice(&bytes).map_err(|_| {
        problem(
            client,
            "It gave an answer that Listenarr does not understand.",
        )
    })
}

async fn post(client: &Client, path: &str, fields: &[(&str, &str)]) -> Result<Response> {
    send(client, || {
        HTTP.post(format!("{}/api/v2/{path}", client.address()))
            .form(fields)
    })
    .await
}

async fn post_checked(client: &Client, path: &str, fields: &[(&str, &str)]) -> Result<()> {
    let status = post(client, path, fields).await?.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(problem(client, &http::explain_status(status)))
    }
}

pub async fn test(client: &Client) -> Result<String> {
    SESSIONS.lock().unwrap().remove(&session_key(client));
    let response = send(client, || {
        HTTP.get(format!("{}/api/v2/app/version", client.address()))
    })
    .await?;
    if !response.status().is_success() {
        return Err(problem(client, &http::explain_status(response.status())));
    }
    let version = response.text().await.unwrap_or_default();
    if version.len() > 30 || version.contains('<') {
        return Err(problem(client, "Something else answers at this address."));
    }
    Ok(format!(
        "It works. qBittorrent {} answered.",
        version.trim()
    ))
}

pub async fn add(
    client: &Client,
    hash: &str,
    file: Option<&[u8]>,
    magnet: Option<&str>,
    title: &str,
) -> Result<String> {
    let has = |hash: &str| {
        let hash = hash.to_lowercase();
        async move {
            Ok::<_, Error>(
                get(client, "torrents/info", &[("hashes", &hash)])
                    .await?
                    .as_array()
                    .is_some_and(|all| !all.is_empty()),
            )
        }
    };
    // One that is there for another reason is not taken over, as it would be removed after the import.
    if has(hash).await? {
        return Err(problem(client, "It has this torrent already."));
    }
    let setting = |name: &str| client.setting(name).unwrap_or_default().to_lowercase();
    let mut fields: Vec<(&str, String)> = Vec::new();
    if !client.download_path.trim().is_empty() {
        fields.push(("savepath", client.download_path.clone()));
    }
    fields.extend(client.category().map(|category| ("category", category)));
    fields.extend(client.setting("tags").map(|tags| ("tags", tags)));
    let initial = setting("initialState");
    let stopped = match initial.as_str() {
        "pause" => Some("true"),
        "start" => Some("false"),
        _ => None,
    };
    if let Some(stopped) = stopped {
        // The same for version 5 and for the ones before.
        fields.extend([
            ("stopped", stopped.to_owned()),
            ("paused", stopped.to_owned()),
        ]);
    }
    if setting("sequentialOrder") == "true" {
        fields.push(("sequentialDownload", "true".to_owned()));
    }
    if setting("firstAndLastFirst") == "true" {
        fields.push(("firstLastPiecePrio", "true".to_owned()));
    }
    match setting("contentLayout").as_str() {
        "original" => fields.push(("contentLayout", "Original".to_owned())),
        "subfolder" => fields.push(("contentLayout", "Subfolder".to_owned())),
        "nosubfolder" => fields.push(("contentLayout", "NoSubfolder".to_owned())),
        _ => {}
    }
    let name = format!("{}.torrent", crate::naming::safe(title));
    let response = send(client, || {
        let mut form = fields.iter().fold(Form::new(), |form, (name, value)| {
            form.text((*name).to_owned(), value.clone())
        });
        if let Some(file) = file {
            form = form.part(
                "torrents",
                Part::bytes(file.to_vec()).file_name(name.clone()),
            );
        } else {
            form = form.text("urls", magnet.unwrap_or_default().to_owned());
        }
        HTTP.post(format!("{}/api/v2/torrents/add", client.address()))
            .multipart(form)
    })
    .await?;
    let status = response.status();
    let answer = response.text().await.unwrap_or_default();
    if status == StatusCode::CONFLICT || answer.trim() == "Fails." {
        return Err(problem(client, "It did not take the torrent."));
    }
    if !status.is_success() {
        return Err(problem(client, &http::explain_status(status)));
    }
    if initial == "forcestart" {
        let _ = post(
            client,
            "torrents/setForceStart",
            &[("hashes", hash), ("value", "true")],
        )
        .await;
    }
    Ok(hash.to_owned())
}

fn state(name: &str, progress: f64) -> State {
    match name {
        "uploading" | "stalledUP" | "checkingUP" | "forcedUP" | "queuedUP" | "pausedUP"
        | "stoppedUP"
            if progress >= 100.0 =>
        {
            State::Completed
        }
        "pausedDL" | "stoppedDL" | "pausedUP" | "stoppedUP" | "error" | "missingFiles" => {
            State::Paused
        }
        "queuedDL" | "queuedUP" => State::Queued,
        _ => State::Downloading,
    }
}

/// Without limits, a torrent is shared for ever, and the client never stops it itself.
struct Limits {
    ratio: Option<f64>,
    minutes: Option<i64>,
}

fn is_shared_enough(torrent: &Value, limits: &Limits) -> bool {
    let ratio = torrent["ratio"].as_f64().unwrap_or(0.0);
    let seconds = torrent["seeding_time"].as_i64().unwrap_or(0);
    // -2 stands for what is set for all torrents, and -1 for no limit.
    let most_ratio = match torrent["ratio_limit"].as_f64().unwrap_or(-2.0) {
        own if own >= 0.0 => Some(own),
        own if own <= -2.0 => limits.ratio,
        _ => None,
    };
    let most_minutes = match torrent["seeding_time_limit"].as_i64().unwrap_or(-2) {
        own if own >= 0 => Some(own),
        own if own <= -2 => limits.minutes,
        _ => None,
    };
    most_ratio.is_none() && most_minutes.is_none()
        || most_ratio.is_some_and(|most| most - ratio <= 0.001)
        || most_minutes.is_some_and(|most| seconds >= most * 60)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn item(torrent: &Value, limits: &Limits) -> Option<Item> {
    let id = torrent["hash"]
        .as_str()
        .filter(|hash| !hash.is_empty())?
        .to_owned();
    let number = |name: &str| torrent[name].as_i64();
    let name = torrent["state"].as_str().unwrap_or_default();
    let progress = (torrent["progress"].as_f64().unwrap_or(0.0) * 100.0).clamp(0.0, 100.0);
    let size = number("size").unwrap_or(0);
    // "downloaded" also counts parts that were thrown away again.
    let done = number("amount_left")
        .filter(|left| *left >= 0)
        .map_or((size as f64 * progress / 100.0) as i64, |left| {
            (size - left).max(0)
        });
    let is_settled = !matches!(
        name,
        "moving" | "checkingDL" | "checkingResumeData" | "error" | "missingFiles"
    );
    let state = state(name, progress);
    let folder = torrent["save_path"]
        .as_str()
        .filter(|path| !path.is_empty())
        .map(str::to_owned);
    Some(Item {
        title: torrent["name"].as_str().unwrap_or_default().to_owned(),
        state,
        progress,
        size,
        done: if is_settled { done } else { done.min((size - 1).max(0)) },
        speed: number("dlspeed").unwrap_or(0),
        seconds_left: number("eta").filter(|eta| (1..8_640_000).contains(eta)),
        seeders: number("num_seeds"),
        leechers: number("num_leechs"),
        ratio: torrent["ratio"].as_f64(),
        added: number("added_on").and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()),
        is_stalled: matches!(name, "metaDL" | "forcedMetaDL" | "stalledDL"),
        problem: match name {
            "error" => Some("qBittorrent has stopped this torrent because of an error, often a full disk. Fix it there and it will carry on.".into()),
            "missingFiles" => Some("qBittorrent cannot find this torrent's files. Check that the disk they are on is connected.".into()),
            _ => None,
        },
        content: torrent["content_path"].as_str().filter(|path| !path.is_empty()).map(str::to_owned),
        may_move: matches!(name, "pausedUP" | "stoppedUP") && is_shared_enough(torrent, limits),
        folder,
        files: Vec::new(),
        id,
    })
}

pub async fn list(client: &Client, which: Which<'_>) -> Result<Listing> {
    let ids = match which {
        Which::Only(ids) => ids
            .iter()
            .map(|id| id.to_lowercase())
            .collect::<Vec<_>>()
            .join("|"),
        Which::All => String::new(),
    };
    let category = client.category().unwrap_or_default();
    let query: &[(&str, &str)] = match which {
        Which::Only(_) => &[("hashes", &ids)],
        Which::All if category.is_empty() => &[],
        Which::All => &[("category", &category)],
    };
    let torrents = get(client, "torrents/info", query).await?;
    let torrents = torrents.as_array().ok_or_else(|| {
        problem(
            client,
            "It gave an answer that Listenarr does not understand.",
        )
    })?;
    let has_done = torrents
        .iter()
        .any(|torrent| torrent["progress"] == 1 || torrent["progress"] == 1.0);
    let limits = if has_done {
        let all = get(client, "app/preferences", &[]).await?;
        let is_on = |name: &str| all[name] == true;
        Limits {
            ratio: all["max_ratio"]
                .as_f64()
                .filter(|ratio| is_on("max_ratio_enabled") && *ratio > 0.0),
            minutes: all["max_seeding_time"]
                .as_i64()
                .filter(|minutes| is_on("max_seeding_time_enabled") && *minutes > 0),
        }
    } else {
        Limits {
            ratio: None,
            minutes: None,
        }
    };
    let mut listing = Listing {
        items: Vec::new(),
        is_complete: true,
    };
    for torrent in torrents {
        let Some(mut item) = item(torrent, &limits) else {
            listing.is_complete = false;
            continue;
        };
        if !which.has(&item.id) {
            continue;
        }
        // Which files it has only matters for the import.
        if let (Which::Only(_), State::Completed, Some(folder)) =
            (which, item.state, item.folder.clone())
        {
            let files = get(client, "torrents/files", &[("hash", &item.id)]).await?;
            let names: Vec<String> = files
                .as_array()
                .into_iter()
                .flatten()
                .filter(|file| file["priority"] != 0)
                .filter_map(|file| file["name"].as_str().map(str::to_owned))
                .collect();
            item.content = content_of(&folder, &names).or(item.content);
            item.files = names.iter().map(|name| join(&folder, name)).collect();
        }
        listing.items.push(item);
    }
    Ok(listing)
}

pub async fn remove(client: &Client, id: &str, with_files: bool) -> Result<()> {
    let files = if with_files { "true" } else { "false" };
    post_checked(
        client,
        "torrents/delete",
        &[("hashes", &id.to_lowercase()), ("deleteFiles", files)],
    )
    .await
}

pub async fn set_category(client: &Client, id: &str, category: &str) -> Result<()> {
    let fields = [
        ("hashes", id.to_lowercase()),
        ("category", category.to_owned()),
    ];
    let fields = fields
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));
    if post(client, "torrents/setCategory", &fields)
        .await?
        .status()
        == StatusCode::CONFLICT
    {
        // It does not know the category yet.
        post_checked(client, "torrents/createCategory", &[("category", category)]).await?;
        return post_checked(client, "torrents/setCategory", &fields).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_torrent() {
        let none = Limits {
            ratio: None,
            minutes: None,
        };
        let torrent = serde_json::json!({ "hash": "ab", "name": "A Book", "state": "stalledDL", "progress": 0.5, "size": 100,
            "amount_left": 40, "eta": 8_640_000, "save_path": "H:\\Downloads", "num_seeds": 0 });
        let read = item(&torrent, &none).unwrap();
        assert_eq!(
            (read.state, read.done, read.seconds_left, read.is_stalled),
            (State::Downloading, 60, None, true)
        );
        for (name, progress, expected) in [
            ("stalledUP", 1.0, State::Completed),
            ("stoppedUP", 1.0, State::Completed),
            ("stoppedDL", 0.3, State::Paused),
            ("queuedDL", 0.0, State::Queued),
            ("moving", 1.0, State::Downloading),
            ("error", 1.0, State::Paused),
        ] {
            let torrent = serde_json::json!({ "hash": "ab", "state": name, "progress": progress });
            assert_eq!(item(&torrent, &none).unwrap().state, expected, "{name}");
        }
    }

    #[test]
    fn knows_when_it_was_shared_enough() {
        let global = Limits {
            ratio: Some(1.0),
            minutes: Some(60),
        };
        let torrent = |ratio: f64, seconds: i64, own: f64| serde_json::json!({ "ratio": ratio, "seeding_time": seconds, "ratio_limit": own, "seeding_time_limit": -2 });
        assert!(!is_shared_enough(&torrent(0.5, 60, -2.0), &global));
        assert!(is_shared_enough(&torrent(1.0, 60, -2.0), &global));
        assert!(is_shared_enough(&torrent(0.5, 3600, -2.0), &global));
        assert!(!is_shared_enough(&torrent(1.5, 60, 2.0), &global));
        assert!(is_shared_enough(
            &torrent(0.0, 0, -2.0),
            &Limits {
                ratio: None,
                minutes: None
            }
        ));
    }
}
