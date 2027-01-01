//! Something that can be downloaded.

use serde::Serialize;
use time::OffsetDateTime;

use crate::{dates, http::hide_keys};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Kind {
    #[default]
    Torrent,
    Usenet,
    /// Plain files, such as those of the Internet Archive.
    #[serde(rename = "DDL")]
    Direct,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Torrent => "Torrent",
            Self::Usenet => "Usenet",
            Self::Direct => "DDL",
        }
    }
}

/// One file of a release that is downloaded without another program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub url: String,
    pub name: String,
    pub size: i64,
    pub is_archive: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Release {
    pub id: String,
    pub title: String,
    /// What is compared with the book, where that is not the title.
    pub name: Option<String>,
    /// Who wrote it, for people to read.
    pub author: Option<String>,
    /// Names that the indexer itself keeps.
    pub authors: Vec<String>,
    pub narrator: Option<String>,
    pub size: i64,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub grabs: i64,
    pub files: i64,
    pub published: Option<OffsetDateTime>,
    pub quality: Option<String>,
    pub format: Option<String>,
    pub language: Option<String>,
    /// Not guessed from the title.
    pub language_is_certain: bool,
    pub kind: Kind,
    pub magnet: Option<String>,
    /// Where the torrent or NZB file is. It can have a key in it, so it never goes to a page.
    pub url: Option<String>,
    /// The page of the release.
    pub page: Option<String>,
    pub parts: Vec<Part>,
    pub indexer: i64,
    pub indexer_name: String,
    pub implementation: String,
}

fn known(text: Option<&str>) -> Option<&str> {
    text.map(str::trim)
        .filter(|text| !text.is_empty() && !text.eq_ignore_ascii_case("unknown"))
}

impl Release {
    pub fn quality(&self) -> Option<&str> {
        known(self.quality.as_deref())
    }

    pub fn format(&self) -> Option<&str> {
        known(self.format.as_deref())
    }

    pub fn language(&self) -> Option<&str> {
        known(self.language.as_deref())
    }

    pub fn has_link(&self) -> bool {
        self.magnet.is_some() || self.url.is_some() || !self.parts.is_empty()
    }

    /// Everything that is not a secret.
    pub fn answer(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "title": self.title,
            "artist": self.author,
            "narrator": self.narrator,
            "size": self.size,
            "seeders": self.seeders,
            "leechers": self.leechers,
            "grabs": self.grabs,
            "files": self.files,
            "publishedDate": self.published.map(|at| crate::json::utc_date(&dates::stored(at))),
            "quality": self.quality,
            "format": self.format,
            "language": self.language,
            "downloadType": self.kind,
            "resultUrl": self.page.as_deref().map(hide_keys),
            "source": self.indexer_name,
            "indexerId": self.indexer,
            "indexerImplementation": self.implementation,
        })
    }

    /// Names the release, so that it is known again. The blocklist of both versions has these.
    pub fn identity(&self) -> Option<String> {
        let hash = self.magnet.as_deref().and_then(hash_of);
        let url = self
            .url
            .as_deref()
            .or(self.magnet.as_deref())
            .or(self.page.as_deref());
        identity(hash.as_deref(), url, Some(&self.title), Some(self.size))
    }
}

/// The hash in a magnet link, in the 40 letters and digits that clients use.
pub fn hash_of(magnet: &str) -> Option<String> {
    let start = magnet.to_lowercase().find("xt=urn:btih:")? + "xt=urn:btih:".len();
    let hash = magnet[start..].split('&').next().unwrap_or_default();
    Some(urlencoding::decode(hash).map_or_else(|_| hash.to_owned(), std::borrow::Cow::into_owned))
        .filter(|hash| !hash.is_empty())
}

/// Hashes are also written in 32 letters, which are the same 20 bytes.
pub fn normal_hash(hash: &str) -> String {
    let hash = hash.trim();
    if hash.len() == 32 && !hash.chars().all(|letter| letter.is_ascii_hexdigit()) {
        let mut bits = 0u64;
        let mut count = 0;
        let mut hex = String::new();
        for letter in hash.to_ascii_uppercase().bytes() {
            let value = match letter {
                b'A'..=b'Z' => letter - b'A',
                b'2'..=b'7' => letter - b'2' + 26,
                _ => return hash.to_lowercase(),
            };
            bits = bits << 5 | u64::from(value);
            count += 5;
            while count >= 8 {
                count -= 8;
                hex.push_str(&format!("{:02x}", (bits >> count) & 0xFF));
            }
        }
        return hex;
    }
    hash.to_lowercase()
}

/// As in `ReleaseIdentity.cs`.
pub fn identity(
    hash: Option<&str>,
    url: Option<&str>,
    title: Option<&str>,
    size: Option<i64>,
) -> Option<String> {
    use sha2::Digest;
    let digest = |text: &str| {
        sha2::Sha256::digest(text.as_bytes())
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    if let Some(hash) = hash.filter(|hash| !hash.trim().is_empty()) {
        return Some(format!("btih:{}", normal_hash(hash)));
    }
    if let Some(thread) = url.and_then(crate::abook::read_id) {
        return Some(format!("abook:{thread}"));
    }
    let title = title
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if !title.is_empty() {
        let size = size.map_or_else(|| "?".to_owned(), |size| size.to_string());
        return Some(format!("name:{}", digest(&format!("{title}|{size}"))));
    }
    url.map(str::trim)
        .filter(|url| !url.is_empty())
        .map(|url| format!("url:{}", digest(&url.to_lowercase())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_releases() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let magnet = format!("magnet:?xt=urn:btih:{}&dn=x", hash.to_uppercase());
        assert_eq!(
            hash_of(&magnet).as_deref().map(normal_hash).as_deref(),
            Some(hash)
        );
        // The same 20 bytes in the other way of writing.
        assert_eq!(normal_hash("AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH"), hash);
        assert_eq!(
            identity(None, Some("https://abook.link/d/42"), Some("x"), Some(1)).as_deref(),
            Some("abook:42")
        );
        let name = identity(None, None, Some("A  Quiet Harbor"), Some(10)).unwrap();
        assert!(name.starts_with("name:") && name.len() == 37, "{name}");
        assert_eq!(identity(None, None, None, None), None);
    }
}
