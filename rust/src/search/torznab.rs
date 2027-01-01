//! Newznab and Torznab: how Usenet sites, and torrent sites behind Prowlarr or Jackett, are searched.

use std::time::Duration;

use reqwest::{RequestBuilder, Response};
use roxmltree::{Document, Node, ParsingOptions};
use time::{OffsetDateTime, format_description::well_known::Rfc2822};

use super::{
    Problem,
    release::{Kind, Release},
    words,
};
use crate::{dates, http, indexers::Indexer, matching::languages};

const NO_LIST: &str = "Its answer is not a list of releases. Check its address in the settings.";

fn address(indexer: &Indexer) -> String {
    let url = indexer.url.trim_end_matches('/');
    if url.to_lowercase().ends_with("/api") {
        url.to_owned()
    } else {
        format!("{url}/api")
    }
}

fn with_key(request: RequestBuilder, indexer: &Indexer) -> RequestBuilder {
    match indexer
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        Some(key) => request.query(&[("apikey", key)]),
        None => request,
    }
}

async fn read(response: Result<Response, reqwest::Error>) -> Result<String, Problem> {
    let response = response.map_err(|error| Problem::new(http::explain(&error)))?;
    match response.status().as_u16() {
        200..=299 => {}
        429 => {
            return Err(Problem {
                text: "It asks Listenarr to slow down.".into(),
                rest: Some(http::retry_after(&response)),
            });
        }
        401 | 403 => return Err(Problem::new("It does not accept the API key.")),
        code => return Err(Problem::new(format!("It answered with an error ({code})."))),
    }
    let bytes = http::read(response, 32 << 20)
        .await
        .map_err(|error| Problem::new(error.message()))?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{FEFF}')
        .to_owned())
}

pub fn open(text: &str) -> Option<Document<'_>> {
    Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: true,
            ..ParsingOptions::default()
        },
    )
    .ok()
}

pub async fn search(indexer: &Indexer, query: &str) -> Result<Vec<Release>, Problem> {
    let mut request = http::CLIENT
        .get(address(indexer))
        .query(&[
            ("t", "search"),
            ("q", query),
            ("limit", "100"),
            ("extended", "1"),
        ])
        .timeout(Duration::from_secs(60));
    if let Some(categories) = indexer
        .categories
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        request = request.query(&[("cat", categories)]);
    }
    parse(
        &read(with_key(request, indexer).send().await).await?,
        indexer,
    )
}

/// Asks for one release, which shows whether the address and the key are right.
pub async fn test(indexer: &Indexer) -> Result<String, Problem> {
    let request = http::CLIENT
        .get(address(indexer))
        .query(&[("t", "search"), ("limit", "1"), ("offset", "0")])
        .timeout(Duration::from_secs(30));
    let text = read(with_key(request, indexer).send().await).await?;
    let found = parse(&text, indexer)?.len();
    Ok(if found == 0 {
        "It works, but has nothing new right now.".into()
    } else {
        "It works.".into()
    })
}

fn child<'a>(item: Node<'a, '_>, name: &str) -> Option<&'a str> {
    item.children()
        .find(|node| node.has_tag_name(name))?
        .text()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn published(text: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(text, &Rfc2822)
        .ok()
        .or_else(|| dates::read(text))
}

pub fn parse(text: &str, indexer: &Indexer) -> Result<Vec<Release>, Problem> {
    let document = open(text).ok_or_else(|| Problem::new(NO_LIST))?;
    let root = document.root_element();
    let Some(channel) = root.children().find(|node| node.has_tag_name("channel")) else {
        let error = document
            .descendants()
            .find(|node| node.tag_name().name().eq_ignore_ascii_case("error"));
        return Err(error.map_or_else(
            || Problem::new(NO_LIST),
            |error| {
                let code = error.attribute("code").unwrap_or_default();
                let text = error
                    .attribute("description")
                    .or_else(|| error.text())
                    .map(str::trim)
                    .unwrap_or_default();
                let text = if text.is_empty() {
                    format!("error {code}")
                } else {
                    http::hide_keys(text)
                };
                let text = match indexer.api_key.as_deref().filter(|key| key.len() > 4) {
                    Some(key) => text.replace(key, "hidden"),
                    None => text,
                };
                // 500 and 501 are for a key that was used as often as it may be today.
                let rest = matches!(code, "429" | "500" | "501").then_some(None);
                Problem {
                    text: format!("It answered: {text}"),
                    rest,
                }
            },
        ));
    };
    let items = channel.children().filter(|node| node.has_tag_name("item"));
    Ok(items.filter_map(|item| release(item, indexer)).collect())
}

fn release(item: Node, indexer: &Indexer) -> Option<Release> {
    let is_usenet = !indexer.is_torrent();
    let title = child(item, "title").unwrap_or("Unknown").to_owned();
    let mut release = Release {
        id: child(item, "guid").map_or_else(crate::settings::new_id, str::to_owned),
        published: child(item, "pubDate").and_then(published),
        kind: if is_usenet {
            Kind::Usenet
        } else {
            Kind::Torrent
        },
        indexer: indexer.id,
        indexer_name: indexer.name.clone(),
        implementation: indexer.implementation.clone(),
        ..Release::default()
    };
    let mut peers = None;
    for attribute in item
        .children()
        .filter(|node| node.tag_name().name() == "attr")
    {
        let (Some(name), Some(value)) = (
            attribute.attribute("name"),
            attribute.attribute("value").map(str::trim),
        ) else {
            continue;
        };
        let number = || value.parse::<i64>().ok();
        match name.to_lowercase().as_str() {
            _ if value.is_empty() => {}
            "size" => release.size = words::size(value, 1024.0).unwrap_or(0).max(release.size),
            "seeders" => release.seeders = number(),
            "peers" => peers = number(),
            "leechers" => release.leechers = number(),
            "magneturl" => release.magnet = Some(value.to_owned()),
            "filetype" | "format" => {
                release.format = words::format(value).map(str::to_owned).or(release.format);
                if release.quality.is_none() {
                    release.quality =
                        words::bitrate(value, release.format.as_deref()).or_else(|| {
                            (release.format.as_deref() == Some("M4B")).then(|| "M4B".to_owned())
                        });
                }
            }
            "lang_code" | "language_code" | "lang" | "language" => {
                let language = if value == "1" {
                    Some("English")
                } else {
                    languages::from_code(value).or_else(|| languages::in_text(value))
                };
                if let Some(language) = language {
                    release.language = Some(language.to_owned());
                    release.language_is_certain = true;
                }
            }
            "grabs" | "snatches" | "snatched" | "numgrabs" | "num_grabs" | "grab_count" => {
                release.grabs = number().unwrap_or(0).max(release.grabs);
            }
            "files" => release.files = number().unwrap_or(0),
            "usenetdate" => {
                let at =
                    number().and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok());
                release.published = at.or_else(|| published(value)).or(release.published);
            }
            _ => {}
        }
    }
    if let Some(enclosure) = item.children().find(|node| node.has_tag_name("enclosure")) {
        release.url = enclosure
            .attribute("url")
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned);
        if release.size == 0 {
            release.size = enclosure
                .attribute("length")
                .and_then(|length| words::size(length, 1024.0))
                .unwrap_or(0);
        }
    }
    if let Some(link) = child(item, "link") {
        if link.starts_with("magnet:") {
            if !is_usenet && release.magnet.is_none() {
                release.magnet = Some(link.to_owned());
            }
        } else if url::Url::parse(link).is_ok() {
            if release.url.is_none() {
                release.url = Some(link.to_owned());
            }
            // A link with a key in it is the download, and not a page.
            if http::hide_keys(link) == link && release.url.as_deref() != Some(link) {
                release.page = Some(link.to_owned());
            }
        }
    }
    // Some put the page of the release where others have nothing but a number.
    release.page = release.page.or_else(|| {
        [child(item, "comments"), child(item, "guid")]
            .into_iter()
            .flatten()
            .find(|link| {
                (link.starts_with("http://") || link.starts_with("https://"))
                    && http::hide_keys(link) == *link
            })
            .map(|link| link.split('#').next().unwrap_or(link).to_owned())
    });
    // Some links to a torrent are a magnet link with another name.
    if let Some(magnet) = release.url.take_if(|url| url.starts_with("magnet:")) {
        release.magnet.get_or_insert(magnet);
    }
    let both = format!("{title} {}", child(item, "description").unwrap_or_default());
    let declared = release.format.is_some();
    if !declared {
        release.format = words::format(&both).map(str::to_owned);
    }
    if release.quality.is_none() {
        let guess = words::quality(&both, release.format.as_deref());
        let is_other =
            declared && matches!(guess.as_deref(), Some("FLAC" | "M4B")) && guess != release.format;
        release.quality = if is_other {
            words::bitrate(&both, release.format.as_deref())
        } else {
            guess
        };
    }
    if release.language.is_none() {
        release.language = languages::in_text(&both).map(str::to_owned);
    }
    if release.leechers.is_none() {
        release.leechers = peers
            .zip(release.seeders)
            .map(|(peers, seeders)| (peers - seeders).max(0));
    }
    release.title = title;
    release.has_link().then_some(release)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indexer(kind: &str) -> Indexer {
        Indexer {
            id: 3,
            name: "Test".into(),
            kind: kind.into(),
            api_key: Some("topsecret".into()),
            ..Indexer::default()
        }
    }

    #[test]
    fn reads_a_usenet_list() {
        let text = r#"<?xml version="1.0"?><rss xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/"><channel>
            <item><title>Ada Lowell - A Quiet Harbor (German) 64kbps M4B</title>
              <guid isPermaLink="true">https://example.org/details/1</guid>
              <link>https://example.org/getnzb/1.nzb&amp;i=1&amp;r=topsecret</link>
              <pubDate>Tue, 01 Dec 2026 10:00:00 +0000</pubDate>
              <enclosure url="https://example.org/getnzb/1.nzb&amp;r=topsecret" length="250000000" type="application/x-nzb"/>
              <newznab:attr name="grabs" value="12"/><newznab:attr name="usenetdate" value="Mon, 30 Nov 2026 10:00:00 +0000"/>
            </item></channel></rss>"#;
        let found = parse(text, &indexer("Usenet")).unwrap();
        let [release] = found.as_slice() else {
            panic!("{found:?}")
        };
        assert_eq!(release.kind, Kind::Usenet);
        assert_eq!((release.size, release.grabs), (250_000_000, 12));
        assert_eq!(release.quality.as_deref(), Some("AAC 64kbps"));
        assert_eq!(release.language.as_deref(), Some("German"));
        assert_eq!(
            release.page.as_deref(),
            Some("https://example.org/details/1")
        );
        assert_eq!(
            dates::stored(release.published.unwrap()).get(..10),
            Some("2026-11-30")
        );
        assert!(!release.answer().to_string().contains("topsecret"));
    }

    #[test]
    fn reads_a_torrent_list() {
        let text = r#"<rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel><item><title>A Quiet Harbor</title>
            <guid>7</guid><size>1</size><link>http://localhost:9696/4/download?apikey=topsecret&amp;link=abc</link>
            <torznab:attr name="seeders" value="4"/><torznab:attr name="peers" value="6"/>
            <torznab:attr name="size" value="1.5 GB"/></item><item><title>No link</title></item></channel></rss>"#;
        let found = parse(text, &indexer("Torrent")).unwrap();
        let [release] = found.as_slice() else {
            panic!("{found:?}")
        };
        assert_eq!(
            (release.seeders, release.leechers, release.size),
            (Some(4), Some(2), 1_610_612_736)
        );
        assert!(release.url.is_some() && release.page.is_none());
    }

    #[test]
    fn says_what_is_wrong() {
        let problem = parse(
            r#"<error code="100" description="Bad key topsecret"/>"#,
            &indexer("Usenet"),
        )
        .unwrap_err();
        assert_eq!(problem.text, "It answered: Bad key hidden");
        assert!(problem.rest.is_none());
        assert_eq!(
            parse("<html></html>", &indexer("Usenet")).unwrap_err().text,
            NO_LIST
        );
        assert!(
            parse(
                r#"<error code="500" description="Limit reached"/>"#,
                &indexer("Usenet")
            )
            .unwrap_err()
            .rest
            .is_some()
        );
    }
}
