//! Talking to the download clients: one way for all five of them.

use std::{sync::LazyLock, time::Duration};

use reqwest::{Client as Http, redirect::Policy};
use serde::Serialize;

use super::{Client, deluge, nzbget, qbittorrent, sabnzbd, transmission};
use crate::error::{Error, Result};

/// For programs in the home network. They keep their sign-ins in cookies, which are sent by hand.
pub static HTTP: LazyLock<Http> = LazyLock::new(|| {
    Http::builder()
        .user_agent(crate::http::AGENT.as_str())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(2)
        .redirect(Policy::none())
        .build()
        .unwrap_or_default()
});

/// Ready to be given to a client.
pub enum Parcel {
    Torrent {
        hash: String,
        /// The file, or else a magnet link.
        file: Option<Vec<u8>>,
        magnet: Option<String>,
        title: String,
    },
    Nzb {
        text: String,
        title: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
}

/// A download as its client sees it. The paths are the ones of the client.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub state: State,
    /// From 0 to 100.
    pub progress: f64,
    pub size: i64,
    pub done: i64,
    /// Bytes in a second.
    pub speed: i64,
    pub seconds_left: Option<i64>,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub ratio: Option<f64>,
    pub added: Option<time::OffsetDateTime>,
    /// Nobody shares any of it.
    pub is_stalled: bool,
    pub problem: Option<String>,
    /// The folder that everything of this client is in.
    pub folder: Option<String>,
    /// The file or folder of this download.
    pub content: Option<String>,
    /// Its files, where the client says which.
    pub files: Vec<String>,
    /// The client is done with the files, so they can be moved instead of copied.
    pub may_move: bool,
}

#[derive(Debug, Default)]
pub struct Listing {
    pub items: Vec<Item>,
    /// Nothing was left out, so what is not in it is not there.
    pub is_complete: bool,
}

/// What of a client is asked for.
#[derive(Clone, Copy, Debug)]
pub enum Which<'a> {
    /// Everything in the category of the audiobooks.
    All,
    /// These, whatever their category is.
    Only(&'a [String]),
}

impl Which<'_> {
    pub fn has(&self, id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.iter().any(|known| known.eq_ignore_ascii_case(id)),
        }
    }
}

pub fn has_category(client: &Client, category: &str) -> bool {
    client
        .category()
        .is_none_or(|own| own.eq_ignore_ascii_case(category))
}

fn unknown(client: &Client) -> Error {
    Error::bad(format!(
        "Listenarr does not know how to talk to \"{}\".",
        client.kind
    ))
}

pub async fn test(client: &Client) -> Result<String> {
    match client.kind.to_lowercase().as_str() {
        "sabnzbd" => sabnzbd::test(client).await,
        "nzbget" => nzbget::test(client).await,
        "qbittorrent" => qbittorrent::test(client).await,
        "transmission" => transmission::test(client).await,
        "deluge" => deluge::test(client).await,
        _ => Err(unknown(client)),
    }
}

/// The number that the client has for it now.
pub async fn add(client: &Client, parcel: &Parcel) -> Result<String> {
    match (client.kind.to_lowercase().as_str(), parcel) {
        ("sabnzbd", Parcel::Nzb { text, title }) => sabnzbd::add(client, text, title).await,
        ("nzbget", Parcel::Nzb { text, title }) => nzbget::add(client, text, title).await,
        (
            "qbittorrent",
            Parcel::Torrent {
                hash,
                file,
                magnet,
                title,
            },
        ) => qbittorrent::add(client, hash, file.as_deref(), magnet.as_deref(), title).await,
        ("transmission", Parcel::Torrent { file, magnet, .. }) => {
            transmission::add(client, file.as_deref(), magnet.as_deref()).await
        }
        (
            "deluge",
            Parcel::Torrent {
                hash,
                file,
                magnet,
                title,
            },
        ) => deluge::add(client, hash, file.as_deref(), magnet.as_deref(), title).await,
        ("sabnzbd" | "nzbget", _) => Err(Error::bad(format!(
            "{} cannot download torrents.",
            client.name
        ))),
        ("qbittorrent" | "transmission" | "deluge", _) => Err(Error::bad(format!(
            "{} cannot download from Usenet.",
            client.name
        ))),
        _ => Err(unknown(client)),
    }
}

pub async fn list(client: &Client, which: Which<'_>) -> Result<Listing> {
    if matches!(which, Which::Only([])) {
        return Ok(Listing {
            items: Vec::new(),
            is_complete: true,
        });
    }
    match client.kind.to_lowercase().as_str() {
        "sabnzbd" => sabnzbd::list(client, which).await,
        "nzbget" => nzbget::list(client, which).await,
        "qbittorrent" => qbittorrent::list(client, which).await,
        "transmission" => transmission::list(client, which).await,
        "deluge" => deluge::list(client, which).await,
        _ => Err(unknown(client)),
    }
}

pub async fn one(client: &Client, id: &str) -> Result<Option<Item>> {
    Ok(list(client, Which::Only(&[id.to_owned()]))
        .await?
        .items
        .into_iter()
        .next())
}

/// Also fine when it is not there any more.
pub async fn remove(client: &Client, id: &str, with_files: bool) -> Result<()> {
    match client.kind.to_lowercase().as_str() {
        "sabnzbd" => sabnzbd::remove(client, id, with_files).await,
        "nzbget" => nzbget::remove(client, id, with_files).await,
        "qbittorrent" => qbittorrent::remove(client, id, with_files).await,
        "transmission" => transmission::remove(client, id, with_files).await,
        "deluge" => deluge::remove(client, id, with_files).await,
        _ => Err(unknown(client)),
    }
}

/// Puts it into the category for books that are in the library, if there is one.
pub async fn mark_imported(client: &Client, id: &str) -> Result<()> {
    let Some(category) = client.setting("postImportCategory") else {
        return Ok(());
    };
    match client.kind.to_lowercase().as_str() {
        "qbittorrent" => qbittorrent::set_category(client, id, &category).await,
        "deluge" => deluge::set_category(client, id, &category).await,
        "transmission" => transmission::set_category(client, id, &category).await,
        "sabnzbd" | "nzbget" => Ok(()),
        _ => Err(unknown(client)),
    }
}

/// Puts a name behind a folder, in the way of the computer that the client runs on.
pub fn join(folder: &str, name: &str) -> String {
    let is_windows = folder.contains('\\') || folder.get(1..2) == Some(":");
    let sign = if is_windows { '\\' } else { '/' };
    let name = if is_windows {
        name.replace('/', "\\")
    } else {
        name.to_owned()
    };
    format!(
        "{}{sign}{}",
        folder.trim_end_matches(['/', '\\']),
        name.trim_start_matches(sign)
    )
}

/// The one file or folder that holds all files of a torrent.
pub fn content_of(folder: &str, files: &[String]) -> Option<String> {
    let first = files.first()?;
    if files.len() == 1 && !first.contains(['/', '\\']) {
        return Some(join(folder, first));
    }
    let top = first.split(['/', '\\']).next()?;
    let has_top = files.iter().all(|file| {
        file.split_once(['/', '\\'])
            .is_some_and(|(start, _)| start == top)
    });
    Some(if has_top {
        join(folder, top)
    } else {
        folder.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_like_the_other_computer() {
        assert_eq!(
            join("H:\\Downloads\\", "A Book/01.mp3"),
            "H:\\Downloads\\A Book\\01.mp3"
        );
        assert_eq!(join("/data", "A Book/01.mp3"), "/data/A Book/01.mp3");
        let files = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            content_of("/data", &files(&["Book.m4b"])).as_deref(),
            Some("/data/Book.m4b")
        );
        assert_eq!(
            content_of("/data", &files(&["Book/1.mp3", "Book/2.mp3"])).as_deref(),
            Some("/data/Book")
        );
        assert_eq!(
            content_of("/data", &files(&["1.mp3", "2.mp3"])).as_deref(),
            Some("/data")
        );
    }
}
