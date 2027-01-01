//! Torrent files and magnet links.

use reqwest::header;
use sha1::{Digest, Sha1};

use super::Refused;
use crate::{
    App, http,
    search::{
        mam,
        release::{self, Release},
    },
};

/// What a client needs to start a torrent.
pub struct Torrent {
    pub hash: String,
    pub file: Option<Vec<u8>>,
    pub magnet: Option<String>,
}

/// Where a value of the format of torrents ends.
fn end_of(bytes: &[u8], start: usize, depth: usize) -> Option<usize> {
    if depth > 64 {
        return None;
    }
    match bytes.get(start)? {
        b'i' => Some(start + bytes[start..].iter().position(|byte| *byte == b'e')? + 1),
        b'l' | b'd' => {
            let mut at = start + 1;
            while *bytes.get(at)? != b'e' {
                at = end_of(bytes, at, depth + 1)?;
            }
            Some(at + 1)
        }
        b'0'..=b'9' => text_at(bytes, start).map(|(_, end)| end),
        _ => None,
    }
}

fn text_at(bytes: &[u8], start: usize) -> Option<(&[u8], usize)> {
    let sign = start
        + bytes
            .get(start..)?
            .iter()
            .take(12)
            .position(|byte| *byte == b':')?;
    let length: usize = std::str::from_utf8(&bytes[start..sign])
        .ok()?
        .parse()
        .ok()?;
    let end = (sign + 1).checked_add(length)?;
    Some((bytes.get(sign + 1..end)?, end))
}

/// The value of a name in the dictionary that starts at `start`.
fn value_of<'a>(bytes: &'a [u8], start: usize, wanted: &[u8]) -> Option<&'a [u8]> {
    if *bytes.get(start)? != b'd' {
        return None;
    }
    let mut at = start + 1;
    while *bytes.get(at)? != b'e' {
        let (name, value) = text_at(bytes, at)?;
        let end = end_of(bytes, value, 0)?;
        if name == wanted {
            return Some(&bytes[value..end]);
        }
        at = end;
    }
    None
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The number that everybody knows a torrent by, or nothing when this is no torrent.
pub fn hash(file: &[u8]) -> Option<String> {
    let info = value_of(file, 0, b"info")?;
    if value_of(info, 0, b"pieces").is_some() {
        return Some(hex(&Sha1::digest(info)));
    }
    // The newer kind has another sum, and clients only use its first 20 bytes.
    value_of(info, 0, b"file tree").map(|_| hex(&sha2::Sha256::digest(info)[..20]))
}

fn from_magnet(magnet: &str) -> Option<Torrent> {
    let hash = release::normal_hash(&release::hash_of(magnet)?);
    (hash.len() == 40).then(|| Torrent {
        hash,
        file: None,
        magnet: Some(magnet.to_owned()),
    })
}

pub async fn fetch(app: &App, release: &Release) -> Result<Torrent, Refused> {
    const MOST: usize = 32 << 20;
    let Some(url) = release.url.as_deref() else {
        let magnet = release.magnet.as_deref().and_then(from_magnet);
        return magnet
            .ok_or_else(|| Refused::gone("This release has no torrent that Listenarr can use."));
    };
    let response = if release.implementation == "MyAnonamouse" {
        let indexer = crate::indexers::one(&app.db, release.indexer)
            .await
            .map_err(|error| Refused::later(error.message()))?;
        mam::get(app, &indexer, url, &[])
            .await
            .map_err(|problem| Refused::later(format!("{}: {}", indexer.name, problem.text)))?
    } else {
        let mut url = url::Url::parse(url)
            .map_err(|_| Refused::gone("The address of the torrent is not complete."))?;
        let mut hops = 0;
        loop {
            let response = http::STAY
                .get(url.clone())
                .send()
                .await
                .map_err(|error| Refused::later(http::explain(&error)))?;
            if !response.status().is_redirection() {
                break response;
            }
            let next = response
                .headers()
                .get(header::LOCATION)
                .and_then(|next| next.to_str().ok())
                .unwrap_or_default();
            if next.starts_with("magnet:") {
                return from_magnet(next).ok_or_else(|| {
                    Refused::gone("This release has no torrent that Listenarr can use.")
                });
            }
            hops += 1;
            url = url
                .join(next)
                .ok()
                .filter(|_| hops < 6)
                .ok_or_else(|| Refused::later("The address of the torrent leads nowhere."))?;
        }
    };
    let status = response.status();
    if !status.is_success() {
        let text = format!(
            "The torrent could not be fetched. {}",
            http::explain_status(status)
        );
        return Err(if matches!(status.as_u16(), 404 | 410) {
            Refused::gone(text)
        } else {
            Refused::later(text)
        });
    }
    let file = http::read(response, MOST)
        .await
        .map_err(|error| Refused::later(error.message()))?;
    match hash(&file) {
        Some(hash) => Ok(Torrent {
            hash,
            file: Some(file),
            magnet: None,
        }),
        // Without a file, the magnet link that came along may still do.
        None => release
            .magnet
            .as_deref()
            .and_then(from_magnet)
            .ok_or_else(|| {
                Refused::later(format!(
                    "{} did not give a torrent. The sign-in there may have ended.",
                    release.indexer_name
                ))
            }),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A small torrent with one file.
    pub fn torrent(name: &str) -> Vec<u8> {
        let info = format!(
            "d6:lengthi10e4:name{}:{name}12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae",
            name.len()
        );
        format!("d8:announce23:http://t.example/a/b/c/4:info{info}e").into_bytes()
    }

    #[test]
    fn works_out_the_hash() {
        let file = torrent("A Book.m4b");
        let info = "d6:lengthi10e4:name10:A Book.m4b12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae";
        assert_eq!(hash(&file), Some(hex(&Sha1::digest(info.as_bytes()))));
        for broken in [
            &b"<html>"[..],
            b"d4:infod",
            b"d4:info99999999999:xe",
            b"",
            b"dddddd",
        ] {
            assert_eq!(hash(broken), None);
        }
        assert!(
            from_magnet("magnet:?xt=urn:btih:0123456789ABCDEF0123456789abcdef01234567&dn=x")
                .is_some()
        );
        assert!(from_magnet("magnet:?xt=urn:btih:short").is_none());
    }
}
