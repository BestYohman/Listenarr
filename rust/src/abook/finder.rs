//! Finding the files of an unlocked book on Usenet.

use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use serde_json::Value;

use super::{Errand, Step, nzb::Nzb, nzbking, pause};
use crate::{
    App,
    error::{Error, Result},
    http,
};

/// With this much of it, no other site is asked.
const GOOD_ENOUGH: f64 = 0.98;

macro_rules! regex {
    ($pattern:expr) => {{
        static REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        &*REGEX
    }};
}

struct Post {
    /// An address, or a number for NZBKing.
    link: String,
    size: i64,
    is_complete: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    NzbIndex,
    Binsearch,
    NzbKing,
}

impl Site {
    fn name(self) -> &'static str {
        match self {
            Self::NzbIndex => "NZBIndex",
            Self::Binsearch => "Binsearch",
            Self::NzbKing => "NZBKing",
        }
    }

    fn most_downloads(self) -> usize {
        if self == Self::NzbKing {
            nzbking::MOST_DOWNLOADS_FOR_A_RELEASE
        } else {
            3
        }
    }

    async fn search(self, app: &App, words: &str) -> Result<Vec<Post>> {
        match self {
            Self::NzbIndex => nzb_index(app, words).await,
            Self::Binsearch => binsearch(app, words).await,
            Self::NzbKing => {
                let posts = nzbking::search(app, words).await?;
                Ok(posts
                    .into_iter()
                    .map(|post| Post {
                        link: post.id,
                        size: post.size,
                        is_complete: false,
                    })
                    .collect())
            }
        }
    }

    async fn download(self, app: &App, link: &str) -> Result<Vec<u8>> {
        if self == Self::NzbKing {
            nzbking::download(app, link).await
        } else {
            get(link).await
        }
    }
}

pub struct Outcome {
    pub nzb: Option<Nzb>,
    pub searched_for: String,
    pub report: String,
    /// Sites that did not answer, so that the files may still be there.
    pub unanswered: Option<String>,
}

/// Before anything is unlocked: whether the files could be looked for at all.
pub fn reason_to_wait(app: &App) -> Option<String> {
    app.abook
        .nzbking
        .is_set_up()
        .then(|| app.abook.nzbking.reason_to_wait())
        .flatten()
}

/// Posters put the name of the site before or after the words that the post is found by.
pub fn clean(words: &str) -> String {
    let text = crate::text::decode(words);
    let text = text
        .trim()
        .trim_matches(['"', '\'', '\u{201C}', '\u{201D}'])
        .trim();
    let clean = regex!(r"(?i)^(?:www\.)?abook[.\s]?(?:link|ws)[\s\p{Pd}:|_]+").replace(text, "");
    let clean = regex!(r"(?i)[\s._\p{Pd}]+abook(?:[.\s]?(?:link|ws))?$")
        .replace(&clean, "")
        .trim()
        .to_owned();
    if clean.chars().any(char::is_alphanumeric) {
        clean
    } else {
        text.to_owned()
    }
}

async fn get(url: &str) -> Result<Vec<u8>> {
    let response = http::CLIENT
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await?
        .error_for_status()?;
    http::read(response, 100 << 20).await
}

async fn nzb_index(app: &App, words: &str) -> Result<Vec<Post>> {
    let site = &app.abook.sites.nzb_index;
    let answer: Value = serde_json::from_slice(
        &get(&format!(
            "{site}/api/search?max=25&sort=sizedesc&q={}",
            urlencoding::encode(words)
        ))
        .await?,
    )
    .unwrap_or_default();
    let posts = answer["data"]["content"]
        .as_array()
        .filter(|_| answer["error"] != true);
    let posts = posts.ok_or_else(|| Error::bad("NZBIndex gave no list."))?;
    Ok(posts
        .iter()
        .filter_map(|post| {
            let id = post["id"].as_str().filter(|id| {
                id.len() == 36
                    && id
                        .chars()
                        .all(|letter| letter == '-' || letter.is_ascii_hexdigit())
            })?;
            Some(Post {
                link: format!("{site}/api/download/{id}.nzb"),
                size: post["size"].as_i64().unwrap_or(0),
                is_complete: post["complete"] == true,
            })
        })
        .collect())
}

async fn binsearch(app: &App, words: &str) -> Result<Vec<Post>> {
    let site = &app.abook.sites.binsearch;
    let page = get(&format!("{site}/search?q={}", urlencoding::encode(words))).await?;
    binsearch_posts(&String::from_utf8_lossy(&page), site)
        .ok_or_else(|| Error::bad("Binsearch gave no list."))
}

fn binsearch_posts(page: &str, site: &str) -> Option<Vec<Post>> {
    let link = regex!(
        r#"(?i)<a\b[^>]*\bhref=["']?[^"'\s>]*/details/([A-Za-z0-9+_%=-]{8,100})(?:[?#][^"'\s>]*)?["'\s>]"#
    );
    let tag = regex!(r"<[^>]*>");
    let rows = regex!(r"(?i)</tr>");
    let posts: Vec<Post> = rows
        .split(page)
        .filter_map(|row| {
            let id = link.captures(row)?[1].to_owned();
            let text = crate::text::decode(&tag.replace_all(row, " "));
            Some(Post {
                link: format!("{site}/nzb?mode=files&{id}=on&name=release.nzb"),
                size: read_size(&text),
                is_complete: false,
            })
        })
        .collect();
    (!posts.is_empty() || regex!(r#"(?i)<input\b[^>]*\bname=["']?q\b"#).is_match(page))
        .then_some(posts)
}

/// The last size that a text has in it.
#[allow(clippy::cast_possible_truncation)]
pub fn read_size(text: &str) -> i64 {
    let Some(found) = regex!(r"(?i)([0-9]{1,6}(?:\.[0-9]{1,3})?)\s?([KMGT])i?B")
        .captures_iter(text)
        .last()
    else {
        return 0;
    };
    let power = match found[2].to_uppercase().as_str() {
        "K" => 1,
        "M" => 2,
        "G" => 3,
        _ => 4,
    };
    (found[1].parse::<f64>().unwrap_or(0.0) * 1024f64.powi(power)) as i64
}

pub async fn find(app: &App, errand: Errand, words: &str, expected_size: i64) -> Outcome {
    let wanted = clean(words);
    let mut sites = vec![Site::NzbIndex, Site::Binsearch];
    if app.abook.nzbking.is_set_up() {
        sites.insert(
            if errand.nzbking_first { 0 } else { sites.len() },
            Site::NzbKing,
        );
    }
    let (mut unanswered, mut report) = (Vec::new(), Vec::new());
    let (mut has_answer, mut may_answer_later) = (false, false);
    let mut best: Option<Nzb> = None;
    for site in sites {
        let mut count = 0;
        let result: Result<Vec<String>> = async {
            let mut posts = site.search(app, &wanted).await?;
            posts.sort_by_key(|post| std::cmp::Reverse((post.is_complete, post.size)));
            posts.dedup_by(|a, b| a.link == b.link);
            count = posts.len();
            let mut problems = Vec::new();
            for post in posts.iter().take(site.most_downloads()) {
                pause(app, errand, Step::DownloadFiles).await;
                let Some(nzb) = Nzb::read(&site.download(app, &post.link).await?) else {
                    problems.push("no list of files".to_owned());
                    continue;
                };
                match nzb.problem(&wanted, expected_size) {
                    Some(problem) => problems.push(problem),
                    None if best
                        .as_ref()
                        .is_none_or(|best| nzb.completeness > best.completeness) =>
                    {
                        best = Some(nzb)
                    }
                    None => {}
                }
            }
            Ok(problems)
        }
        .await;
        match result {
            Ok(problems) => {
                has_answer = true;
                report.push(if count == 0 {
                    format!("{}: nothing found.", site.name())
                } else {
                    format!(
                        "{}: {count} found, not usable: {}.",
                        site.name(),
                        problems.join("; ")
                    )
                });
            }
            Err(error) => {
                unanswered.push(site.name());
                report.push(if site == Site::NzbKing {
                    format!("NZBKing: {}", error.message())
                } else {
                    format!("{}: could not be searched.", site.name())
                });
                // A site that shuts Listenarr out will not answer later either.
                may_answer_later |= count > 0
                    || !error.message().contains("(HTTP 401)")
                        && !error.message().contains("(HTTP 403)");
            }
        }
        if best
            .as_ref()
            .is_some_and(|best| best.completeness >= GOOD_ENOUGH)
        {
            break;
        }
    }
    let is_settled = best.is_some() || has_answer && !may_answer_later;
    Outcome {
        nzb: best,
        searched_for: wanted,
        report: report.join(" "),
        unanswered: (!is_settled).then(|| unanswered.join(" and ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_the_words() {
        for (words, expected) in [
            ("abook.link - Made-Up 42", "Made-Up 42"),
            ("abook.ws- Made-Up 42", "Made-Up 42"),
            ("\u{201C}Made-Up 42 - abook.link\u{201D}", "Made-Up 42"),
            ("Made-Up &amp; 42", "Made-Up & 42"),
            ("abook.link", "abook.link"),
        ] {
            assert_eq!(clean(words), expected);
        }
    }

    #[test]
    fn reads_the_page_of_binsearch() {
        let page = r#"<form><input name="q"></form><table><tr><th>Subject</th></tr>
            <tr><td><a href="/details/AbCdEf123456?x=1">Made-Up 42</a></td><td>size: 512.5&nbsp;MB</td></tr></table>"#;
        let posts = binsearch_posts(page, "https://binsearch.info").unwrap();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0].link,
            "https://binsearch.info/nzb?mode=files&AbCdEf123456=on&name=release.nzb"
        );
        assert_eq!(posts[0].size, 537_395_200);
        assert!(binsearch_posts("<html>Busy</html>", "").is_none());
    }
}
