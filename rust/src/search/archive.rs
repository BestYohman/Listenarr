//! The Internet Archive, for the free recordings of LibriVox. Its files are downloaded by Listenarr itself.

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::Value;

use super::{
    Problem,
    release::{Kind, Part, Release},
};
use crate::{
    dates, http,
    indexers::Indexer,
    matching::{is_name, languages},
};

/// Every recording costs a request of its own.
const MOST_ITEMS: usize = 20;
const MOST_FILES: usize = 500;

async fn get(url: &str, query: &[(&str, &str)]) -> Result<Value, Problem> {
    let response = http::CLIENT
        .get(url)
        .query(query)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| Problem::new(http::explain(&error)))?;
    let bytes = http::read(response, 32 << 20)
        .await
        .map_err(|error| Problem::new(error.message()))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| Problem::new("It gave an answer that Listenarr does not understand."))
}

fn collection(indexer: &Indexer) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-Za-z0-9_-]+$").unwrap());
    indexer
        .word("collection")
        .filter(|name| NAME.is_match(name))
        .unwrap_or_else(|| "librivoxaudio".to_owned())
}

fn first(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(list) => list.iter().find_map(|item| first(Some(item))),
        _ => None,
    }
}

pub async fn test(indexer: &Indexer) -> Result<String, Problem> {
    let answer = find(&format!("collection:{}", collection(indexer)), 1).await?;
    Ok(if answer.is_empty() {
        "It works, but this collection has nothing in it.".into()
    } else {
        "It works.".into()
    })
}

async fn find(query: &str, most: usize) -> Result<Vec<Value>, Problem> {
    let rows = most.to_string();
    let fields = [
        ("q", query),
        ("fl", "identifier,title,creator,date"),
        ("rows", &rows),
        ("output", "json"),
    ];
    let answer = get("https://archive.org/advancedsearch.php", &fields).await?;
    answer["response"]["docs"]
        .as_array()
        .cloned()
        .ok_or_else(|| Problem::new("It gave an answer that Listenarr does not understand."))
}

pub async fn search(
    indexer: &Indexer,
    query: &str,
    with_archives: bool,
) -> Result<Vec<Release>, Problem> {
    let mut releases = Vec::new();
    for item in find(
        &format!("collection:{} AND ({query})", collection(indexer)),
        MOST_ITEMS,
    )
    .await?
    {
        let (Some(id), Some(title)) = (first(item.get("identifier")), first(item.get("title")))
        else {
            continue;
        };
        let Ok(details) = get(
            &format!("https://archive.org/metadata/{}", urlencoding::encode(&id)),
            &[],
        )
        .await
        else {
            continue;
        };
        releases.extend(recordings(
            &item,
            &id,
            &title,
            &details,
            with_archives,
            indexer,
        ));
    }
    Ok(releases)
}

/// The way that the files of a recording are made: what it is called there and here.
const KINDS: [(&str, &str); 5] = [
    ("M4B", "M4B"),
    ("128Kbps MP3", "MP3 128kbps"),
    ("VBR MP3", "MP3 VBR"),
    ("64Kbps MP3", "MP3 64kbps"),
    ("Ogg Vorbis", "OGG Vorbis"),
];

/// Which of them a file is, and whether it is all of them in one.
fn classify(name: &str, format: &str) -> Option<(usize, bool)> {
    let extension = name
        .rsplit_once('.')
        .map(|(_, end)| end.to_lowercase())
        .unwrap_or_default();
    let format = format.to_lowercase();
    if extension == "m4b" || format.contains("apple audiobook") {
        return Some((0, false));
    }
    let is_archive = extension == "zip";
    if !is_archive
        && !(extension == "mp3" && format.contains("mp3")
            || extension == "ogg" && format.contains("ogg"))
    {
        return None;
    }
    let is_mp3 = format.contains("mp3");
    let kind = if format.contains("128") && is_mp3 {
        1
    } else if format.contains("vbr") && (is_mp3 || is_archive) {
        2
    } else if format.contains("64") && is_mp3 {
        3
    } else if format.contains("ogg") {
        4
    } else {
        return None;
    };
    Some((kind, is_archive))
}

fn recordings(
    item: &Value,
    id: &str,
    title: &str,
    details: &Value,
    with_archives: bool,
    indexer: &Indexer,
) -> Vec<Release> {
    let files: Vec<(usize, Part)> = details["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let name = file["name"].as_str()?;
            let (kind, is_archive) = classify(name, file["format"].as_str()?)?;
            let path: Vec<_> = name
                .split('/')
                .filter(|part| !part.is_empty())
                .map(urlencoding::encode)
                .collect();
            Some((
                kind,
                Part {
                    url: format!(
                        "https://archive.org/download/{}/{}",
                        urlencoding::encode(id),
                        path.join("/")
                    ),
                    name: name.rsplit('/').next().unwrap_or(name).to_owned(),
                    size: first(file.get("size"))
                        .and_then(|size| size.parse().ok())
                        .unwrap_or(0),
                    is_archive,
                },
            ))
        })
        .collect();
    let certain = match &details["metadata"]["language"] {
        Value::String(text) => languages::several(text),
        Value::Array(list) => list
            .iter()
            .filter_map(Value::as_str)
            .flat_map(languages::several)
            .collect(),
        _ => Vec::new(),
    };
    let authors: Vec<String> = match item.get("creator") {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(|name| name.trim().to_owned())
            .collect(),
        Some(Value::String(name)) => vec![name.trim().to_owned()],
        _ => Vec::new(),
    };
    let authors: Vec<String> = authors.into_iter().filter(|name| is_name(name)).collect();
    let page = format!("https://archive.org/details/{}", urlencoding::encode(id));
    let mut found = Vec::new();
    for (kind, (format, quality)) in KINDS.iter().enumerate() {
        let mut parts: Vec<Part> = files
            .iter()
            .filter(|(of, part)| *of == kind && !part.is_archive)
            .map(|(_, part)| part.clone())
            .collect();
        parts.sort_by_key(|part| part.name.to_lowercase());
        if kind == 0 {
            parts.sort_by_key(|part| std::cmp::Reverse(part.size));
            parts.truncate(1);
        }
        let tracks = parts.len();
        let archive = files
            .iter()
            .filter(|(of, part)| *of == kind && part.is_archive && with_archives)
            .max_by_key(|(_, part)| part.size);
        let size = match archive {
            Some((_, archive)) if archive.size > 0 => archive.size,
            _ => parts.iter().map(|part| part.size).sum(),
        };
        if let Some((_, archive)) = archive {
            parts = vec![archive.clone()];
        }
        if parts.is_empty() || parts.len() > MOST_FILES {
            continue;
        }
        found.push(Release {
            id: format!("{id}:{format}"),
            title: title.to_owned(),
            author: Some(authors.join(", ")).filter(|author| !author.is_empty()),
            authors: authors.clone(),
            size,
            files: i64::try_from(tracks.max(1)).unwrap_or(1),
            published: first(item.get("date")).as_deref().and_then(dates::read),
            quality: Some((*quality).to_owned()),
            format: Some((*format).to_owned()),
            language: certain
                .first()
                .cloned()
                .or_else(|| languages::in_text(title).map(str::to_owned)),
            language_is_certain: !certain.is_empty(),
            kind: Kind::Direct,
            page: Some(page.clone()),
            url: Some(parts[0].url.clone()),
            parts,
            indexer: indexer.id,
            indexer_name: indexer.name.clone(),
            implementation: indexer.implementation.clone(),
            ..Release::default()
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_the_files() {
        let item = serde_json::json!({ "creator": ["Ada Lowell"], "date": "2009-04-01T00:00:00Z" });
        let details = serde_json::json!({ "metadata": { "language": "eng" }, "files": [
            { "name": "b 02.mp3", "format": "64Kbps MP3", "size": "20" }, { "name": "b 01.mp3", "format": "64Kbps MP3", "size": "10" },
            { "name": "b.zip", "format": "64Kbps MP3 ZIP", "size": "29" }, { "name": "b.m4b", "format": "LibriVox Apple Audiobook", "size": "50" },
            { "name": "cover.jpg", "format": "JPEG", "size": "1" } ] });
        let found = recordings(
            &item,
            "quiet harbor",
            "A Quiet Harbor",
            &details,
            false,
            &Indexer::default(),
        );
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[1]
                .parts
                .iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>(),
            ["b 01.mp3", "b 02.mp3"]
        );
        assert_eq!(
            (found[1].size, found[1].quality.as_deref()),
            (30, Some("MP3 64kbps"))
        );
        assert_eq!(
            found[1].parts[0].url,
            "https://archive.org/download/quiet%20harbor/b%2001.mp3"
        );
        let zipped = recordings(
            &item,
            "q",
            "A Quiet Harbor",
            &details,
            true,
            &Indexer::default(),
        );
        assert!(
            zipped[1].parts.len() == 1 && zipped[1].parts[0].is_archive && zipped[1].size == 29
        );
        assert_eq!(found[0].language.as_deref(), Some("english"));
    }
}
