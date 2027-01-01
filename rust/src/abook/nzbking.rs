//! NZBKing, where posts are found that the open sites do not have. It works with the feed key and the sign-in of the
//! account, and stays below the limits of both. A question whether this is a person is never answered here.

use std::{
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use regex::Regex;
use reqwest::{Method, RequestBuilder, Response, StatusCode, header, multipart::Form};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::finder::read_size;
use crate::{
    App,
    dates::Moment,
    error::{Error, Result},
    http,
    search::torznab,
    secrets::{Purpose, Secrets},
};

/// A key that runs out is deleted, so this stays below what comes back in a day.
pub const MOST_SEARCHES_A_DAY: usize = 24;
const MOST_SEARCHES: f64 = 100.0;
pub const MOST_DOWNLOADS_A_DAY: usize = 30;
pub const MOST_DOWNLOADS_FOR_A_RELEASE: usize = 2;
const COOKIE: &str = "__Host-nzbking";
const DAY: Duration = Duration::from_secs(24 * 3600);
const HOUR: Duration = Duration::from_secs(3600);
const SHORT: Duration = Duration::from_secs(30 * 60);
const LONG: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    feed_key: String,
    user_name: String,
    password: String,
    cookie: String,
    searches: f64,
    searches_at: Option<Moment>,
    key_refused: bool,
    sign_in_refused: bool,
    paused_until: Option<Moment>,
    paused_because: Option<String>,
    searched: Vec<Moment>,
    downloads: Vec<Moment>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            feed_key: String::new(),
            user_name: String::new(),
            password: String::new(),
            cookie: String::new(),
            searches: MOST_SEARCHES,
            searches_at: None,
            key_refused: false,
            sign_in_refused: false,
            paused_until: None,
            paused_because: None,
            searched: Vec::new(),
            downloads: Vec::new(),
        }
    }
}

fn recent(times: &[Moment]) -> usize {
    let now = Moment::now();
    times.iter().filter(|at| at.is_within(DAY, now)).count()
}

impl State {
    fn is_set_up(&self) -> bool {
        !self.feed_key.is_empty() && !self.user_name.is_empty() && !self.password.is_empty()
    }

    /// One comes back every hour.
    fn searches_left(&self, now: Moment) -> f64 {
        let back = self.searches_at.map_or(0.0, |at| {
            ((now.0 - at.0).as_seconds_f64() / 3600.0).max(0.0)
        });
        (self.searches + back).min(MOST_SEARCHES)
    }

    fn reason_not_to_download(&self) -> Option<String> {
        if self.sign_in_refused {
            return Some("NZBKing did not accept your name and password. Enter them again in Settings, Indexers.".into());
        }
        if self.paused_until.is_some_and(|until| until > Moment::now()) {
            return self.paused_because.clone();
        }
        (recent(&self.downloads) >= MOST_DOWNLOADS_A_DAY)
            .then(|| format!("Listenarr gets at most {MOST_DOWNLOADS_A_DAY} NZB files a day from NZBKing. Try again later."))
    }

    fn reason_to_wait(&self) -> Option<String> {
        if self.key_refused {
            return Some("NZBKing no longer accepts your feed key. Make a new one there and enter it in Settings, Indexers.".into());
        }
        if recent(&self.searched) >= MOST_SEARCHES_A_DAY {
            return Some(format!(
                "Listenarr searches NZBKing at most {MOST_SEARCHES_A_DAY} times a day, so that your key never runs out. Try again later."
            ));
        }
        self.reason_not_to_download()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub has_feed_key: bool,
    pub user_name: String,
    pub has_password: bool,
    pub searches_left: i64,
    pub searches_today: usize,
    pub most_searches_a_day: usize,
    pub downloads_today: usize,
    pub most_downloads_a_day: usize,
    pub problem: Option<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub feed_key: Option<String>,
    pub user_name: Option<String>,
    pub password: Option<String>,
}

pub struct NzbKing {
    file: PathBuf,
    secrets: Secrets,
    state: Mutex<Option<State>>,
    sign_in: tokio::sync::Mutex<()>,
}

/// A post that was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    pub id: String,
    pub size: i64,
}

impl NzbKing {
    pub fn new(file: PathBuf, secrets: Secrets) -> Self {
        Self {
            file,
            secrets,
            state: Mutex::default(),
            sign_in: tokio::sync::Mutex::default(),
        }
    }

    fn load(&self) -> State {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return State::default();
        };
        self.secrets
            .show(text.trim(), Purpose::Kept)
            .and_then(|text| Ok(serde_json::from_str(&text)?))
            .unwrap_or_else(|error| {
                tracing::error!("The settings of NZBKing could not be read: {error}");
                State::default()
            })
    }

    fn state(&self) -> State {
        self.state
            .lock()
            .unwrap()
            .get_or_insert_with(|| self.load())
            .clone()
    }

    fn change(&self, work: impl FnOnce(&mut State)) -> State {
        let mut known = self.state.lock().unwrap();
        let state = known.get_or_insert_with(|| self.load());
        work(state);
        let saved = serde_json::to_string(state)
            .map_err(anyhow::Error::from)
            .and_then(|text| self.secrets.hide(&text, Purpose::Kept))
            .and_then(|text| crate::config::write_whole(&self.file, &text));
        if let Err(error) = saved {
            tracing::error!("The settings of NZBKing could not be saved: {error}");
        }
        state.clone()
    }

    pub fn is_set_up(&self) -> bool {
        self.state().is_set_up()
    }

    pub fn reason_to_wait(&self) -> Option<String> {
        self.state().reason_to_wait()
    }

    #[allow(clippy::cast_possible_truncation)]
    pub fn status(&self) -> Status {
        let state = self.state();
        Status {
            has_feed_key: !state.feed_key.is_empty(),
            has_password: !state.password.is_empty(),
            searches_left: state.searches_left(Moment::now()) as i64,
            searches_today: recent(&state.searched),
            most_searches_a_day: MOST_SEARCHES_A_DAY,
            downloads_today: recent(&state.downloads),
            most_downloads_a_day: MOST_DOWNLOADS_A_DAY,
            problem: state.is_set_up().then(|| state.reason_to_wait()).flatten(),
            user_name: state.user_name,
        }
    }

    /// An empty key or password keeps the one that is saved.
    pub fn save(&self, new: &Account) {
        let clean = |text: &Option<String>| text.as_deref().unwrap_or_default().trim().to_owned();
        let (key, name) = (clean(&new.feed_key), clean(&new.user_name));
        let password = new.password.clone().unwrap_or_default();
        self.change(|state| {
            if !key.is_empty() && key != state.feed_key {
                state.feed_key = key;
                state.searches = MOST_SEARCHES;
                state.searches_at = None;
                state.key_refused = false;
            }
            if name != state.user_name || !password.is_empty() && password != state.password {
                state.cookie = String::new();
                state.sign_in_refused = false;
            }
            state.user_name = name;
            if !password.is_empty() {
                state.password = password;
            }
        });
    }

    fn pause(&self, wait: Duration, reason: impl Into<String>) -> Error {
        let reason = reason.into();
        let until = Moment::now() + wait.max(SHORT);
        self.change(|state| {
            state.paused_until = Some(until);
            state.paused_because = Some(reason.clone());
        });
        Error::bad(reason)
    }

    /// The cookie that the site gives, which is new now and then.
    fn keep_cookie(&self, response: &Response) -> Option<String> {
        let (_, value) = cookies(response)
            .into_iter()
            .find(|(name, value)| name == COOKIE && !value.is_empty())?;
        if value != self.state().cookie {
            self.change(|state| state.cookie.clone_from(&value));
        }
        Some(value)
    }
}

fn cookies(response: &Response) -> Vec<(String, String)> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next()?.split_once('='))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect()
}

fn with_cookies(request: RequestBuilder, cookies: &str) -> RequestBuilder {
    if cookies.is_empty() {
        request
    } else {
        request.header(header::COOKIE, cookies)
    }
}

async fn open(request: RequestBuilder) -> Result<Response> {
    Ok(request.timeout(Duration::from_secs(60)).send().await?)
}

/// Opens an address, and follows it only to the same site. A cookie stays with the site that gave it.
async fn get(app: &App, mut url: url::Url, cookies: &str) -> Result<Response> {
    let sites = &app.abook.sites;
    for hop in 0.. {
        let response = open(with_cookies(http::STAY.get(url.clone()), cookies)).await?;
        let next = response
            .headers()
            .get(header::LOCATION)
            .and_then(|next| next.to_str().ok())
            .and_then(|next| url.join(next).ok());
        match next.filter(|_| hop < 2 && response.status().is_redirection()) {
            Some(next)
                if [&sites.nzbking, &sites.nzbking_feed]
                    .iter()
                    .filter_map(|site| url::Url::parse(site).ok())
                    .any(|site| site.origin() == next.origin())
                    && !next.path().to_lowercase().starts_with("/signin")
                    && (next.origin() == url.origin() || cookies.is_empty()) =>
            {
                url = next;
            }
            _ => return Ok(response),
        }
    }
    unreachable!()
}

fn address(site: &str, path: &str) -> Result<url::Url> {
    url::Url::parse(&format!("{site}{path}"))
        .map_err(|_| Error::bad("The address is not complete."))
}

pub async fn find_problem(app: &App) -> Option<String> {
    let own = &app.abook.nzbking;
    if !own.is_set_up() {
        return Some("Enter your feed key, name and password first, and save them.".into());
    }
    if let Some(reason) = own.reason_to_wait() {
        return Some(reason);
    }
    let result = async {
        sign_in(app, &own.state().cookie).await?;
        read_feed(app, "linux").await
    };
    match result.await {
        Ok((0, _)) => Some(
            "You are signed in, but the feed was empty for a common word. Check the key.".into(),
        ),
        Ok(_) => None,
        Err(error) => Some(error.message().to_owned()),
    }
}

pub async fn search(app: &App, words: &str) -> Result<Vec<Post>> {
    match app.abook.nzbking.reason_to_wait() {
        Some(reason) => Err(Error::bad(reason)),
        None => Ok(read_feed(app, words).await?.1),
    }
}

async fn read_feed(app: &App, words: &str) -> Result<(usize, Vec<Post>)> {
    let own = &app.abook.nzbking;
    let now = Moment::now();
    // Counted before it is asked, so that one that fails counts too.
    let state = own.change(|state| {
        state.searches = (state.searches_left(now) - 1.0).max(0.0);
        state.searches_at = Some(now);
        state.searched.retain(|at| at.is_within(DAY, now));
        state.searched.push(now);
    });
    let mut url = address(&app.abook.sites.nzbking_feed, "/rss/search/")?;
    url.query_pairs_mut()
        .append_pair("q", words)
        .append_pair("key", &state.feed_key);
    let response = get(app, url, "").await?;
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        // That is how it says that there is no such key any more.
        let state = own.change(|state| state.key_refused = true);
        return Err(Error::bad(state.reason_to_wait().unwrap_or_default()));
    }
    if !response.status().is_success() {
        return Err(own.pause(
            SHORT,
            format!(
                "NZBKing answered the search with an error ({}).",
                response.status().as_u16()
            ),
        ));
    }
    let bytes = http::read(response, 16 << 20).await?;
    parse(&String::from_utf8_lossy(&bytes))
        .filter(|(entries, posts)| *entries == 0 || !posts.is_empty())
        .ok_or_else(|| {
            own.pause(
                SHORT,
                "NZBKing gave an answer to the search that Listenarr does not understand.",
            )
        })
}

/// How many entries the feed has, and the posts in them.
fn parse(text: &str) -> Option<(usize, Vec<Post>)> {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)/(?:details|nzb):([A-Za-z0-9._-]{3,200})(?:[/?#"'\s<]|$)"#).unwrap()
    });
    let text = text.trim_start_matches(['\u{FEFF}', ' ', '\r', '\n']);
    let document = torznab::open(text)?;
    if !["rss", "feed", "RDF"].contains(&document.root_element().tag_name().name()) {
        return None;
    }
    let mut entries = 0;
    let mut posts: Vec<Post> = Vec::new();
    for entry in document
        .descendants()
        .filter(|node| ["item", "entry"].contains(&node.tag_name().name()))
    {
        entries += 1;
        let words: Vec<String> = entry
            .descendants()
            .flat_map(|node| {
                node.attributes()
                    .map(|attribute| attribute.value().to_owned())
                    .chain(node.text().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .map(|word| crate::text::decode(&word))
            .map(|word| {
                urlencoding::decode(&word.clone()).map_or(word, std::borrow::Cow::into_owned)
            })
            .collect();
        let Some(id) = words
            .iter()
            .find_map(|word| Some(ID.captures(word)?[1].to_owned()))
        else {
            continue;
        };
        let said = entry
            .descendants()
            .flat_map(|node| node.attributes())
            .filter(|attribute| ["length", "size"].contains(&attribute.name()))
            .filter_map(|attribute| attribute.value().parse().ok());
        let size = said
            .chain(words.iter().map(|word| read_size(word)))
            .max()
            .unwrap_or(0);
        if !posts.iter().any(|post| post.id == id) {
            posts.push(Post { id, size });
        }
    }
    Some((entries, posts))
}

pub async fn download(app: &App, id: &str) -> Result<Vec<u8>> {
    let own = &app.abook.nzbking;
    if let Some(reason) = own.state().reason_not_to_download() {
        return Err(Error::bad(reason));
    }
    for attempt in 1.. {
        let mut cookie = own.state().cookie;
        if cookie.is_empty() {
            cookie = sign_in(app, "").await?;
        }
        let url = address(
            &app.abook.sites.nzbking,
            &format!("/nzb:{}/", urlencoding::encode(id)),
        )?;
        let response = get(app, url, &format!("{COOKIE}={cookie}")).await?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(own.pause(
                http::retry_after(&response).unwrap_or(HOUR),
                "Your NZBKing allowance is used up for now.",
            ));
        }
        own.keep_cookie(&response);
        let status = response.status();
        let is_page = response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|kind| kind.to_str().unwrap_or_default().contains("html"));
        let bytes = http::read(response, 100 << 20).await?;
        let is_signed_out = status.is_redirection()
            || matches!(status.as_u16(), 401 | 403)
            || is_page && super::nzb::Nzb::read(&bytes).is_none();
        if !is_signed_out {
            if !status.is_success() {
                return Err(Error::bad(format!(
                    "NZBKing: {}",
                    http::explain_status(status)
                )));
            }
            let now = Moment::now();
            own.change(|state| {
                state.downloads.retain(|at| at.is_within(DAY, now));
                state.downloads.push(now);
            });
            return Ok(bytes);
        }
        if attempt == 2 {
            break;
        }
        sign_in(app, &cookie).await?;
    }
    Err(own.pause(LONG, "NZBKing wants something Listenarr may not do for you. Open nzbking.com, sign in, and see what it asks."))
}

fn check_busy(own: &NzbKing, response: &Response) -> Result<()> {
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        let wait = http::retry_after(response).unwrap_or(HOUR);
        return Err(own.pause(
            wait,
            "NZBKing asks Listenarr to wait before it signs in again.",
        ));
    }
    if !response.status().is_success() {
        return Err(own.pause(
            SHORT,
            format!(
                "NZBKing answered the sign-in with an error ({}).",
                response.status().as_u16()
            ),
        ));
    }
    Ok(())
}

/// Signs in, unless another download did so meanwhile. `worn` is the cookie that does not work any more.
async fn sign_in(app: &App, worn: &str) -> Result<String> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?is)<input\b[^>]*\bname=["']?csrfmiddlewaretoken\b[^>]*>"#).unwrap()
    });
    static VALUE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?is)\bvalue=["']?([^"'\s>]+)"#).unwrap());
    let own = &app.abook.nzbking;
    let _turn = own.sign_in.lock().await;
    let state = own.state();
    if !state.cookie.is_empty() && state.cookie != worn {
        return Ok(state.cookie);
    }
    let site = &app.abook.sites.nzbking;
    let page = get(app, address(site, "/signin.html")?, "").await?;
    check_busy(own, &page)?;
    let known = cookies(&page)
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    let html = String::from_utf8_lossy(&http::read(page, 4 << 20).await?).into_owned();
    let Some(token) = TOKEN
        .find(&html)
        .and_then(|input| Some(VALUE.captures(input.as_str())?[1].to_owned()))
    else {
        return Err(own.pause(
            LONG,
            "Listenarr does not understand NZBKing's sign-in page. Open nzbking.com and see whether it asks for something.",
        ));
    };
    let form = Form::new()
        .text("csrfmiddlewaretoken", token)
        .text("currenturl", "")
        .text("user", state.user_name)
        .text("current-password", state.password);
    let request = http::STAY
        .request(Method::POST, address(site, "/signin/")?)
        .header(header::ORIGIN, site.as_str())
        .header(header::REFERER, format!("{site}/signin.html"))
        .header("X-Requested-With", "XMLHttpRequest")
        .multipart(form);
    let answer = open(with_cookies(request, &known)).await?;
    check_busy(own, &answer)?;
    let cookie = own.keep_cookie(&answer);
    let said: Value =
        serde_json::from_slice(&http::read(answer, 1 << 20).await?).unwrap_or_default();
    match said["status"].as_i64() {
        Some(0 | 1) => cookie.ok_or_else(|| own.pause(LONG, "NZBKing accepted the sign-in, but started no session.")),
        Some(3) => Err(own.pause(SHORT, "Signing in to NZBKing does not work at the moment.")),
        Some(_) => {
            let state = own.change(|state| state.sign_in_refused = true);
            Err(Error::bad(state.reason_to_wait().unwrap_or_default()))
        }
        None => Err(own.pause(
            LONG,
            "Listenarr does not understand NZBKing's answer to the sign-in. Open nzbking.com and see whether it asks for something.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_feed() {
        let feed = r#"<?xml version="1.0"?><rss><channel><item><title>x 320 MB</title>
            <link>https://nzbking.com/details:abc123/</link><enclosure url="https://nzbking.com/nzb:abc123/" length="400000000"/></item>
            <item><title>y</title><description>&lt;a href="/details:def456/"&gt;1.5 GB&lt;/a&gt;</description></item></channel></rss>"#;
        let (entries, posts) = parse(feed).unwrap();
        assert_eq!(entries, 2);
        assert_eq!(
            posts[0],
            Post {
                id: "abc123".into(),
                size: 400_000_000
            }
        );
        assert_eq!(
            posts[1],
            Post {
                id: "def456".into(),
                size: 1_610_612_736
            }
        );
        assert!(parse("<html><body>Are you a robot?</body></html>").is_none());
        assert_eq!(parse("<rss><channel></channel></rss>").unwrap().0, 0);
    }
}
