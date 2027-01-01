//! MyAnonamouse, which is searched with the session that an account makes for an app.

use reqwest::{Response, header};
use serde_json::Value;
use time::{PrimitiveDateTime, macros::format_description};

use super::{
    Problem,
    release::{Kind, Release},
    words,
};
use crate::{
    App, http,
    indexers::{self, Indexer},
    json::find,
    matching::languages,
};

/// The audiobook categories.
const CATEGORIES: [&str; 36] = [
    "39", "49", "50", "83", "51", "97", "40", "41", "106", "42", "52", "98", "54", "55", "43",
    "99", "84", "44", "56", "45", "57", "85", "87", "119", "88", "58", "59", "46", "47", "53",
    "89", "100", "108", "48", "111", "0",
];

pub fn session(indexer: &Indexer) -> Option<String> {
    ["mam_id", "mamId", "mam"]
        .iter()
        .find_map(|name| indexer.word(name))
}

/// The site gives a new session now and then, and the old one stops working.
pub async fn keep_session(app: &App, indexer: &Indexer, response: &Response) {
    let new = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|cookie| cookie.to_str().ok())
        .find_map(|cookie| cookie.trim().strip_prefix("mam_id=")?.split(';').next())
        .map(|value| value.trim_matches('"').to_owned())
        .filter(|value| !value.is_empty() && value != "deleted");
    if let Some(new) = new.filter(|new| session(indexer).as_ref() != Some(new))
        && let Err(error) = indexers::set_setting(&app.db, indexer.id, "mam_id", &new).await
    {
        tracing::warn!(
            "The new session of {} could not be saved: {}",
            indexer.name,
            error.message()
        );
    }
}

/// An address with this cookie is never followed to another site.
pub async fn get(
    app: &App,
    indexer: &Indexer,
    url: &str,
    query: &[(String, String)],
) -> Result<Response, Problem> {
    let session = session(indexer).ok_or_else(|| {
        Problem::new("It has no session yet. Enter the one that MyAnonamouse made for Listenarr.")
    })?;
    let response = http::STAY
        .get(url)
        .query(query)
        .header(header::COOKIE, format!("mam_id={session}"))
        .header(
            header::ACCEPT,
            "application/json, application/x-bittorrent, */*;q=0.1",
        )
        .send()
        .await
        .map_err(|error| Problem::new(http::explain(&error)))?;
    keep_session(app, indexer, &response).await;
    match response.status().as_u16() {
        200..=299 => Ok(response),
        429 => Err(Problem {
            text: "It asks Listenarr to slow down.".into(),
            rest: Some(http::retry_after(&response)),
        }),
        401 | 403 => Err(Problem::new(
            "It does not accept the session. Make a new one there, for the address of this computer.",
        )),
        300..=399 => Err(Problem::new(
            "It wants a sign-in. The session may have ended.",
        )),
        code => Err(Problem::new(format!("It answered with an error ({code})."))),
    }
}

fn base(indexer: &Indexer) -> &str {
    indexer.url.trim_end_matches('/')
}

pub async fn search(
    app: &App,
    indexer: &Indexer,
    query: &str,
    most: u32,
) -> Result<Vec<Release>, Problem> {
    let options = indexer.setting("mam_options").unwrap_or(Value::Null);
    let option = |name: &str| {
        find(&options, name)
            .cloned()
            .or_else(|| indexer.setting(name))
    };
    let ticked = |name: &str, otherwise: bool| {
        option(name)
            .and_then(|value| value.as_bool())
            .unwrap_or(otherwise)
    };
    let choice = |name: &str| {
        option(name)
            .and_then(|value| value.as_str().map(str::to_lowercase))
            .unwrap_or_default()
    };
    let mut ask: Vec<(String, String)> = [
        ("tor[text]", query),
        ("tor[searchIn]", "torrents"),
        ("tor[main_cat][]", "13"),
        ("tor[browse_lang][]", "1"),
        ("tor[browseFlagsHideVsShow]", "0"),
        ("tor[sortType]", "default"),
        ("tor[startNumber]", "0"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into();
    ask.extend(CATEGORIES.map(|category| ("tor[cat][]".to_owned(), category.to_owned())));
    ask.push(("tor[perpage]".to_owned(), most.to_string()));
    for (name, is_on) in [
        ("title", true),
        ("author", true),
        ("narrator", true),
        ("series", ticked("searchInSeries", true)),
        ("description", ticked("searchInDescription", false)),
        ("filenames", ticked("searchInFilenames", true)),
        ("filetype", true),
    ] {
        ask.push((format!("tor[srchIn][{name}]"), is_on.to_string()));
    }
    let filter = match choice("filter").as_str() {
        "active" => "active",
        "freeleech" => "fl",
        "freeleechorvip" => "fl-VIP",
        "vip" => "VIP",
        "notvip" => "nVIP",
        _ => "all",
    };
    ask.push(("tor[searchType]".to_owned(), filter.to_owned()));
    let wedge = choice("freeleechWedge");
    if !wedge.is_empty() {
        ask.push(("tor[freeleechWedge]".to_owned(), wedge));
    }
    let response = get(
        app,
        indexer,
        &format!("{}/tor/js/loadSearchJSONbasic.php", base(indexer)),
        &ask,
    )
    .await?;
    let bytes = http::read(response, 32 << 20)
        .await
        .map_err(|error| Problem::new(error.message()))?;
    let answer: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Problem::new("It gave an answer that Listenarr does not understand."))?;
    parse(&answer, indexer)
}

pub fn parse(answer: &Value, indexer: &Indexer) -> Result<Vec<Release>, Problem> {
    if let Some(items) = find(answer, "data").and_then(Value::as_array) {
        return Ok(items
            .iter()
            .filter_map(|item| release(item, indexer))
            .collect());
    }
    // This is also how it says that nothing was found.
    match find(answer, "error").and_then(Value::as_str) {
        Some(text) if text.to_lowercase().contains("nothing returned") => Ok(Vec::new()),
        Some(text) => Err(Problem::new(format!(
            "It answered: {}",
            http::hide_keys(text)
        ))),
        None => Err(Problem::new(
            "It gave an answer that Listenarr does not understand.",
        )),
    }
}

/// `{"12": "Ada Lowell"}`, written as text.
fn names(item: &Value, field: &str) -> Vec<String> {
    let known = match item.get(field) {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
        Some(other) => other.clone(),
        None => Value::Null,
    };
    let Value::Object(known) = known else {
        return Vec::new();
    };
    known
        .values()
        .filter_map(Value::as_str)
        .map(crate::text::decode)
        .filter(|name| !name.trim().is_empty())
        .collect()
}

fn release(item: &Value, indexer: &Indexer) -> Option<Release> {
    let text = |names: &[&str]| {
        names
            .iter()
            .filter_map(|name| find(item, name))
            .map(|value| {
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned)
            })
            .map(|text| text.trim().to_owned())
            .find(|text| !text.is_empty() && text != "null")
    };
    let number = |names: &[&str]| text(names).and_then(|text| text.parse::<i64>().ok());
    let id = text(&["id"])?;
    let mut title = crate::text::decode(&text(&["title", "name"])?);
    let tags = text(&["tags"]).unwrap_or_default();
    let description = text(&["description"]).unwrap_or_default();
    let field = text(&["filetype", "format"]).unwrap_or_default();
    let declared = words::format(&field).or_else(|| words::format(&tags));
    let format = declared
        .or_else(|| words::format(&description))
        .or_else(|| words::format(&title));
    let quality = words::quality(&tags, format)
        .or_else(|| words::bitrate(&field, format))
        .or_else(|| words::quality(&description, format))
        .or_else(|| words::quality(&title, format))
        .or_else(|| words::quality_of_format(&field));
    let code = match text(&["lang_code", "language_code", "lang", "language"]) {
        Some(code) if code == "1" => Some("English".to_owned()),
        Some(code) => languages::from_code(&code)
            .or_else(|| languages::in_text(&code))
            .map(str::to_owned),
        None => None,
    };
    let guess = || languages::in_text(&format!("{title} {tags} {description}")).map(str::to_owned);
    let language_is_certain = code.is_some();
    let language = code.or_else(guess);
    let url = text(&["downloadUrl"]).unwrap_or_else(|| match text(&["dl"]) {
        Some(hash) => format!(
            "{}/tor/download.php/{}",
            base(indexer),
            urlencoding::encode(&hash)
        ),
        None => format!(
            "{}/tor/download.php?tid={}",
            base(indexer),
            urlencoding::encode(&id)
        ),
    });
    let authors = names(item, "author_info");
    let readers = names(item, "narrator_info");
    // The name of the file often says more, such as "[M4B 64kbps]".
    if let Some(more) = text(&["fileName"])
        .as_deref()
        .and_then(|name| name.find(" [").map(|at| name[at..].to_owned()))
    {
        let more = more
            .rsplit_once('.')
            .map_or(more.as_str(), |(start, _)| start);
        if !title.ends_with(']') && !title.contains(more) {
            title.push_str(more);
        }
    }
    Some(Release {
        page: Some(format!("{}/t/{}", base(indexer), urlencoding::encode(&id))),
        id,
        title,
        author: Some(authors.join(", ")).filter(|author| !author.is_empty()),
        authors,
        narrator: Some(readers.join(", ")).filter(|reader| !reader.is_empty()),
        size: text(&["size"])
            .and_then(|size| words::size(&size, 1000.0))
            .unwrap_or(0),
        seeders: Some(number(&["seeders"]).unwrap_or(0)),
        leechers: number(&["leechers"]),
        grabs: number(&["times_completed", "grabs", "snatches"]).unwrap_or(0),
        files: number(&["numfiles", "files"]).unwrap_or(0),
        published: text(&["added"])
            .and_then(|at| {
                PrimitiveDateTime::parse(
                    &at,
                    format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
                )
                .ok()
            })
            .map(PrimitiveDateTime::assume_utc),
        quality,
        format: format.map(str::to_owned),
        language,
        language_is_certain,
        kind: Kind::Torrent,
        url: Some(url),
        indexer: indexer.id,
        indexer_name: indexer.name.clone(),
        implementation: indexer.implementation.clone(),
        ..Release::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let indexer = Indexer {
            id: 1,
            name: "MAM".into(),
            url: "https://www.example.net".into(),
            ..Indexer::default()
        };
        let answer = serde_json::json!({ "data": [{
            "id": 1234, "title": "A Quiet Harbor &amp; More", "author_info": "{\"5\": \"Ada Lowell\"}",
            "narrator_info": "{\"6\": \"Nora Reed\"}", "size": "881.4 MiB", "seeders": 12, "leechers": 1, "dl": "abc+d",
            "added": "2026-10-02 08:00:00", "lang_code": "ENG", "filetype": "m4b", "tags": "fantasy, 64kbps",
            "times_completed": "77", "numfiles": 3 }] });
        let found = parse(&answer, &indexer).unwrap();
        let [release] = found.as_slice() else {
            panic!("{found:?}")
        };
        assert_eq!(release.title, "A Quiet Harbor & More");
        assert_eq!(release.authors, ["Ada Lowell"]);
        assert_eq!(release.narrator.as_deref(), Some("Nora Reed"));
        assert_eq!(release.quality.as_deref(), Some("AAC 64kbps"));
        assert_eq!(
            (release.seeders, release.grabs, release.size),
            (Some(12), 77, 924_214_886)
        );
        assert_eq!(
            release.url.as_deref(),
            Some("https://www.example.net/tor/download.php/abc%2Bd")
        );
        assert!(release.language_is_certain);
        let nothing = serde_json::json!({ "error": "Nothing returned, out of 0" });
        assert!(parse(&nothing, &indexer).unwrap().is_empty());
        assert!(parse(&serde_json::json!({ "error": "No access" }), &indexer).is_err());
    }
}
