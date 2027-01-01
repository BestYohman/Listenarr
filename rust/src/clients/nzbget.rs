//! NZBGet.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::{
    Client,
    work::{HTTP, Item, Listing, State, Which, has_category},
};
use crate::{
    error::{Error, Result},
    http,
};

fn problem(client: &Client, text: &str) -> Error {
    Error::bad(format!("{}: {text}", client.name))
}

async fn call(client: &Client, method: &str, params: Value) -> Result<Value> {
    let mut request = HTTP
        .post(format!("{}/jsonrpc", client.address()))
        .json(&json!({ "method": method, "params": params, "id": 1 }));
    if !client.username.is_empty() {
        request = request.basic_auth(&client.username, Some(&client.password));
    }
    let response = request
        .send()
        .await
        .map_err(|error| problem(client, &http::explain(&error)))?;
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
    if let Some(error) = answer["error"]["message"].as_str() {
        return Err(problem(client, error));
    }
    Ok(answer["result"].take())
}

pub async fn test(client: &Client) -> Result<String> {
    let version = call(client, "version", json!([])).await?;
    Ok(format!(
        "It works. NZBGet {} answered.",
        version.as_str().unwrap_or_default()
    ))
}

pub async fn add(client: &Client, nzb: &str, title: &str) -> Result<String> {
    let priority = match client
        .setting("recentPriority")
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "force" => 900,
        "veryhigh" => 100,
        "high" => 50,
        "low" => -50,
        "verylow" => -100,
        _ => 0,
    };
    let name = format!("{}.nzb", crate::naming::safe(title));
    let category = client.category().unwrap_or_default();
    let params = json!([
        name,
        STANDARD.encode(nzb),
        category,
        priority,
        false,
        false,
        "",
        0,
        "SCORE",
        []
    ]);
    let id = call(client, "append", params)
        .await?
        .as_i64()
        .filter(|id| *id > 0);
    id.map(|id| id.to_string())
        .ok_or_else(|| problem(client, "It did not take the download."))
}

/// Sizes come in two halves of 32 bits.
fn size(item: &Value, name: &str) -> i64 {
    let half = |end: &str| item[format!("{name}{end}")].as_i64().unwrap_or(0) & 0xFFFF_FFFF;
    half("Hi") << 32 | half("Lo")
}

#[allow(clippy::cast_precision_loss)]
fn in_queue(group: &Value, rate: i64) -> Option<Item> {
    let id = group["NZBID"].as_i64().filter(|id| *id > 0)?;
    let text = |name: &str| group[name].as_str().unwrap_or_default();
    let (total, left) = (size(group, "FileSize"), size(group, "RemainingSize"));
    let state = match text("Status") {
        "QUEUED" => State::Queued,
        "PAUSED" => State::Paused,
        // Also everything that happens after the last part has arrived.
        _ => State::Downloading,
    };
    let speed = if text("Status") == "DOWNLOADING" {
        rate
    } else {
        0
    };
    Some(Item {
        id: id.to_string(),
        title: text("NZBName").to_owned(),
        state,
        progress: if total > 0 {
            ((total - left) as f64 * 100.0 / total as f64).clamp(0.0, 99.0)
        } else {
            0.0
        },
        size: total,
        done: (total - left).clamp(0, (total - 1).max(0)),
        speed,
        seconds_left: (speed > 0).then(|| left / speed),
        ..Item::default()
    })
}

fn in_history(entry: &Value) -> Option<Item> {
    let id = entry["NZBID"]
        .as_i64()
        .filter(|id| *id > 0)
        .or_else(|| entry["ID"].as_i64())?;
    let text = |name: &str| entry[name].as_str().unwrap_or_default();
    let status = text("Status");
    let is_done = status.starts_with("SUCCESS")
        || status.starts_with("WARNING") && text("UnpackStatus") != "FAILURE";
    let content = [text("FinalDir"), text("DestDir")]
        .into_iter()
        .find(|path| !path.is_empty())
        .map(str::to_owned);
    let total = size(entry, "FileSize");
    let reason = match status {
        "FAILURE/UNPACK" => "The files could not be unpacked",
        "FAILURE/PAR" => "The files are damaged and could not be repaired",
        "FAILURE/HEALTH" | "DELETED/HEALTH" => "Too many parts of it are missing on Usenet",
        "FAILURE/MOVE" => "The finished files could not be moved. The disk may be full",
        "DELETED/DUPE" => "NZBGet has this download already",
        "DELETED/MANUAL" => "It was deleted in NZBGet",
        "WARNING/PASSWORD" | "FAILURE/PASSWORD" => {
            "The files are encrypted, and the password is missing or wrong"
        }
        _ => "",
    };
    Some(Item {
        id: id.to_string(),
        title: text("Name").to_owned(),
        state: if is_done {
            State::Completed
        } else {
            State::Failed
        },
        progress: if is_done { 100.0 } else { 0.0 },
        size: total,
        done: total,
        added: entry["HistoryTime"]
            .as_i64()
            .and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()),
        problem: (!is_done).then(|| {
            if reason.is_empty() {
                format!("NZBGet: {status}")
            } else {
                reason.to_owned()
            }
        }),
        may_move: is_done
            && content
                .as_deref()
                .is_some_and(|path| super::sabnzbd::is_named_after(path, text("Name"))),
        content,
        ..Item::default()
    })
}

pub async fn list(client: &Client, which: Which<'_>) -> Result<Listing> {
    let strange = || {
        problem(
            client,
            "It gave an answer that Listenarr does not understand.",
        )
    };
    let groups = call(client, "listgroups", json!([0])).await?;
    let history = call(client, "history", json!([false])).await?;
    let rate = call(client, "status", json!([])).await?["DownloadRate"]
        .as_i64()
        .unwrap_or(0);
    let mut items = Vec::new();
    let is_wanted = |id: &str, entry: &Value| {
        which.has(id)
            && (matches!(which, Which::Only(_))
                || has_category(client, entry["Category"].as_str().unwrap_or_default()))
    };
    for group in groups.as_array().ok_or_else(strange)? {
        items.extend(in_queue(group, rate).filter(|item| is_wanted(&item.id, group)));
    }
    for entry in history.as_array().ok_or_else(strange)? {
        items.extend(in_history(entry).filter(|item| is_wanted(&item.id, entry)));
    }
    Ok(Listing {
        items,
        is_complete: true,
    })
}

pub async fn remove(client: &Client, id: &str, with_files: bool) -> Result<()> {
    let number: i64 = id
        .parse()
        .map_err(|_| problem(client, "This is not one of its downloads."))?;
    let commands = if with_files {
        ["GroupFinalDelete", "HistoryFinalDelete"]
    } else {
        ["GroupDelete", "HistoryDelete"]
    };
    for command in commands {
        if call(client, "editqueue", json!([command, "", [number]])).await? == true {
            return Ok(());
        }
    }
    let is_gone = list(client, Which::Only(&[id.to_owned()]))
        .await?
        .items
        .is_empty();
    if is_gone {
        Ok(())
    } else {
        Err(problem(client, "The download could not be removed."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_lists() {
        let group = json!({ "NZBID": 7, "NZBName": "A Book", "Status": "DOWNLOADING", "FileSizeLo": 1000, "FileSizeHi": 1,
            "RemainingSizeLo": 1000, "RemainingSizeHi": 0 });
        let item = in_queue(&group, 100).unwrap();
        assert_eq!((item.size, item.done), (4_294_968_296, 4_294_967_296));
        assert_eq!(item.seconds_left, Some(10));
        let done = json!({ "NZBID": 7, "Name": "A Book", "Status": "SUCCESS/ALL", "DestDir": "/done/A Book", "FinalDir": "" });
        assert!(in_history(&done).unwrap().may_move);
        let failed = json!({ "NZBID": 7, "Name": "A Book", "Status": "FAILURE/HEALTH" });
        assert_eq!(in_history(&failed).unwrap().state, State::Failed);
    }
}
