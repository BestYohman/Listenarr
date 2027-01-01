//! Telling people what happens, over the services they chose.

use axum::{Json, extract::State};
use reqwest::{Url, header};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    App, Shared,
    error::{Error, Result},
    http,
    settings::{Settings, Webhook},
};

/// The word in the settings, and the one for people.
pub const TRIGGERS: [(&str, &str); 7] = [
    ("book-added", "A book is added"),
    ("book-downloading", "A download starts"),
    ("book-available", "A release is found"),
    ("book-completed", "A book is in the library"),
    ("Failed", "A download fails"),
    ("Moved", "A book is moved"),
    ("System", "Listenarr has something to say"),
];

pub const KINDS: [&str; 7] = [
    "Discord",
    "NTFY",
    "Pushbullet",
    "Pushover",
    "Slack",
    "Telegram",
    "Zapier",
];

/// What is told about a book.
#[derive(Clone, Debug, Default)]
pub struct News {
    pub title: String,
    pub author: String,
    pub narrator: String,
    pub publisher: String,
    pub year: String,
    pub image: Option<String>,
    /// The release, the reason or what else is worth saying.
    pub more: String,
}

fn words(trigger: &str, news: &News) -> String {
    let book = if news.author.is_empty() {
        news.title.clone()
    } else {
        format!("{} by {}", news.title, news.author)
    };
    let text = match trigger {
        "book-added" => format!("Added: {book}"),
        "book-downloading" => format!("Downloading: {book}"),
        "book-available" => format!("Found: {book}"),
        "book-completed" => format!("In your library: {book}"),
        "Failed" => format!("The download failed: {book}"),
        "Moved" => format!("Moved: {book}"),
        _ => news.title.clone(),
    };
    if news.more.is_empty() {
        text
    } else {
        format!("{text}\n{}", news.more)
    }
}

fn query(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

pub fn check(hook: &Webhook) -> Result<()> {
    if hook.url.trim().is_empty() {
        return Err(Error::bad("Give the webhook address of the service."));
    }
    if hook.url.starts_with("pushbullet://") {
        return Ok(());
    }
    let url =
        Url::parse(hook.url.trim()).map_err(|_| Error::bad("The address is not complete."))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::bad("The address must start with https://."));
    }
    let needs = |names: &[&str]| {
        names
            .iter()
            .find(|name| query(&url, name).is_none())
            .map_or(Ok(()), |name| {
                Err(Error::bad(format!("The address needs {name}= at the end.")))
            })
    };
    match url.host_str().unwrap_or_default() {
        "api.pushover.net" => needs(&["token", "user"]),
        "api.telegram.org" => needs(&["chat_id"]),
        _ => Ok(()),
    }
}

/// Which service it is shows in its address, as in the C# version.
async fn send(hook: &Webhook, trigger: &str, news: &News) -> Result<()> {
    let text = words(trigger, news);
    let client = &*http::CLIENT;
    let (url, token) = match hook.url.strip_prefix("pushbullet://") {
        Some(token) => (
            "https://api.pushbullet.com/v2/pushes",
            Some(token.to_owned()),
        ),
        None => (hook.url.trim(), None),
    };
    let url = Url::parse(url).map_err(|_| Error::bad("The address is not complete."))?;
    let mut plain = url.clone();
    plain.set_query(None);
    let host = url.host_str().unwrap_or_default();
    let request = if (host.ends_with("discord.com") || host.ends_with("discordapp.com"))
        && url.path().starts_with("/api/webhooks")
    {
        client.post(url.clone()).json(&discord(&text, news))
    } else if host.contains("ntfy") || hook.kind.eq_ignore_ascii_case("ntfy") {
        // Only plain letters are allowed in a header, so the words are in the body.
        client
            .post(url.clone())
            .header("Title", "Listenarr")
            .header("Tags", "books")
            .body(text)
    } else if host == "api.pushover.net" {
        let field = |name| query(&url, name).unwrap_or_default();
        client.post(plain).form(&[
            ("token", field("token")),
            ("user", field("user")),
            ("title", "Listenarr".to_owned()),
            ("message", text),
        ])
    } else if host == "api.telegram.org" {
        client.post(plain).json(&json!({ "chat_id": query(&url, "chat_id"), "text": text, "disable_notification": true }))
    } else if host == "api.pushbullet.com" {
        let token = token
            .or_else(|| query(&url, "token"))
            .or_else(|| query(&url, "access_token"))
            .unwrap_or_default();
        client
            .post(plain)
            .bearer_auth(token)
            .json(&json!({ "type": "note", "title": "Listenarr", "body": text }))
    } else if host == "hooks.slack.com" {
        client.post(url.clone()).json(&json!({ "text": text }))
    } else {
        client.post(url.clone()).json(&json!({
            "event": trigger,
            "content": text,
            "title": news.title,
            "author": news.author,
            "timestamp": crate::json::utc_date(&crate::dates::now()),
        }))
    };
    let response = request.header(header::ACCEPT, "*/*").send().await?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(Error::bad(http::explain_status(response.status())))
    }
}

fn discord(text: &str, news: &News) -> Value {
    let short = |text: &str, most: usize| text.chars().take(most).collect::<String>();
    let fields: Vec<Value> = [("Author", &news.author), ("Narrated by", &news.narrator), ("Publisher", &news.publisher), ("Year", &news.year)]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| json!({ "name": name, "value": short(value, 1000), "inline": name != "Author" }))
        .collect();
    let mut message = json!({ "username": "Listenarr", "content": short(text, 1900), "allowed_mentions": { "parse": [] } });
    if !fields.is_empty() {
        let mut embed = json!({ "title": short(&news.title, 250), "fields": fields });
        if let Some(image) = news
            .image
            .as_deref()
            .filter(|image| image.starts_with("http"))
        {
            embed["thumbnail"] = json!({ "url": image });
        }
        message["embeds"] = json!([embed]);
    }
    message
}

pub async fn test(_app: &App, hook: &Webhook) -> Result<()> {
    check(hook)?;
    let news = News {
        title: "Listenarr can reach you here.".to_owned(),
        ..News::default()
    };
    send(hook, "System", &news).await
}

/// Tells everyone who wants to know. Nobody waits for it, and a service that is away stops nothing.
pub fn tell(app: &Shared, trigger: &'static str, news: News) {
    let app = app.clone();
    tokio::spawn(async move {
        let settings = match Settings::load(&app.db).await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(
                    "Nobody was told about \"{}\": {}",
                    news.title,
                    error.message()
                );
                return;
            }
        };
        let mut hooks: Vec<Webhook> = settings
            .webhooks
            .iter()
            .flatten()
            .filter(|hook| hook.is_enabled)
            .cloned()
            .collect();
        if !settings.webhook_url.trim().is_empty()
            && !hooks.iter().any(|hook| hook.url == settings.webhook_url)
        {
            hooks.push(Webhook {
                name: "Webhook".to_owned(),
                url: settings.webhook_url.clone(),
                triggers: settings.enabled_notification_triggers.clone(),
                ..Webhook::default()
            });
        }
        for hook in hooks.iter().filter(|hook| {
            hook.triggers
                .iter()
                .any(|known| known.eq_ignore_ascii_case(trigger))
        }) {
            if let Err(error) = send(hook, trigger, &news).await {
                tracing::warn!("{} did not take the news: {}", hook.name, error.message());
            }
        }
    });
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ask {
    webhook_url: Option<String>,
    webhook_id: Option<String>,
}

pub async fn test_now(State(app): State<Shared>, Json(ask): Json<Ask>) -> Result<Json<Value>> {
    let settings = Settings::load(&app.db).await?;
    let known = settings
        .webhooks
        .iter()
        .flatten()
        .find(|hook| Some(&hook.id) == ask.webhook_id.as_ref())
        .cloned();
    let hook = known.unwrap_or_else(|| Webhook {
        url: ask.webhook_url.unwrap_or(settings.webhook_url),
        ..Webhook::default()
    });
    test(&app, &hook).await?;
    Ok(Json(
        json!({ "success": true, "message": "Test notification sent" }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_addresses() {
        let hook = |url: &str| Webhook {
            url: url.into(),
            ..Webhook::default()
        };
        assert!(check(&hook("https://discord.com/api/webhooks/1/x")).is_ok());
        assert!(check(&hook("https://api.telegram.org/bot1/sendMessage")).is_err());
        assert!(check(&hook("https://api.telegram.org/bot1/sendMessage?chat_id=5")).is_ok());
        assert!(check(&hook("file:///etc/passwd")).is_err());
        assert!(check(&hook("")).is_err());
    }

    #[test]
    fn says_what_happened() {
        let news = News {
            title: "Dune".into(),
            author: "Frank Herbert".into(),
            more: "MP3".into(),
            ..News::default()
        };
        assert_eq!(
            words("book-completed", &news),
            "In your library: Dune by Frank Herbert\nMP3"
        );
        assert_eq!(
            discord("x", &news)["embeds"][0]["fields"][0]["value"],
            "Frank Herbert"
        );
    }
}
