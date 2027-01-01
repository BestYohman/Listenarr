//! The Discord bot: people ask for a book with a command, choose it from a list, and it is added and searched.

use std::{sync::Mutex, time::Duration};

use axum::{Json, extract::State};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{sync::Notify, time::Instant};
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::{
    App, Shared, catalog,
    catalog::{
        Book,
        add::{Added, Metadata, Request, add},
    },
    error::{Error, Result},
    http, profiles,
    settings::Settings,
};

const API: &str = "https://discord.com/api/v10";
/// Only the person who asked sees it.
const PRIVATE: i64 = 64;

pub struct Bot {
    state: Mutex<String>,
    bell: Notify,
}

impl Default for Bot {
    fn default() -> Self {
        Self {
            state: Mutex::new("off".to_owned()),
            bell: Notify::new(),
        }
    }
}

impl Bot {
    /// The settings changed.
    pub fn again(&self) {
        self.bell.notify_one();
    }

    fn say(&self, state: impl Into<String>) {
        *self.state.lock().unwrap() = state.into();
    }
}

pub fn state(app: &App) -> String {
    app.discord.state.lock().unwrap().clone()
}

fn filled(text: Option<&String>) -> Option<String> {
    text.map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

pub fn check(settings: &Settings) -> Result<()> {
    if !settings.discord_bot_enabled {
        return Ok(());
    }
    if filled(settings.discord_bot_token.as_ref()).is_none()
        || filled(settings.discord_application_id.as_ref()).is_none()
    {
        return Err(Error::bad(
            "The bot needs its application ID and its token.",
        ));
    }
    let is_number = |text: Option<&String>| {
        filled(text).is_none_or(|text| text.chars().all(|letter| letter.is_ascii_digit()))
    };
    if ![
        &settings.discord_application_id,
        &settings.discord_guild_id,
        &settings.discord_channel_id,
    ]
    .into_iter()
    .all(|id| is_number(id.as_ref()))
    {
        return Err(Error::bad("The IDs of Discord only have digits."));
    }
    let word = |text: Option<&String>| {
        filled(text).is_none_or(|text| {
            text.chars().count() <= 32
                && text.chars().all(|letter| {
                    letter.is_lowercase() || letter.is_ascii_digit() || matches!(letter, '-' | '_')
                })
        })
    };
    if !word(settings.discord_command_group_name.as_ref())
        || !word(settings.discord_command_subcommand_name.as_ref())
    {
        return Err(Error::bad(
            "A command has small letters, digits and dashes, and no spaces.",
        ));
    }
    Ok(())
}

async fn call(
    method: reqwest::Method,
    path: &str,
    token: Option<&str>,
    body: &Value,
) -> Result<Value> {
    let mut request = http::CLIENT
        .request(method, format!("{API}/{path}"))
        .json(body);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bot {token}"));
    }
    let response = request
        .send()
        .await
        .map_err(|error| Error::bad(format!("Discord: {}", http::explain(&error))))?;
    let status = response.status();
    let bytes = http::read(response, 4 << 20).await?;
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if status.is_success() {
        return Ok(answer);
    }
    Err(Error::bad(match status.as_u16() {
        401 => "Discord does not accept the token of the bot.".to_owned(),
        _ => format!(
            "Discord: {}",
            answer["message"]
                .as_str()
                .map_or_else(|| http::explain_status(status), str::to_owned)
        ),
    }))
}

/// Tells Discord which command there is.
async fn register(settings: &Settings, token: &str) -> Result<()> {
    let application = filled(settings.discord_application_id.as_ref()).unwrap_or_default();
    let (group, word) = commands(settings);
    let body = json!([{
        "name": group, "type": 1, "description": "Request commands",
        "options": [{ "type": 1, "name": word, "description": "Request an audiobook by title",
            "options": [{ "type": 3, "name": "title", "description": "Title to search for", "required": true }] }],
    }]);
    let path = match filled(settings.discord_guild_id.as_ref()) {
        Some(guild) => format!("applications/{application}/guilds/{guild}/commands"),
        None => format!("applications/{application}/commands"),
    };
    call(reqwest::Method::PUT, &path, Some(token), &body)
        .await
        .map(|_| ())
}

fn commands(settings: &Settings) -> (String, String) {
    (
        filled(settings.discord_command_group_name.as_ref())
            .unwrap_or_else(|| "request".to_owned()),
        filled(settings.discord_command_subcommand_name.as_ref())
            .unwrap_or_else(|| "audiobook".to_owned()),
    )
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(most - 1).collect::<String>())
    }
}

fn list(books: &[Book], region: &str) -> Value {
    let options: Vec<Value> = books
        .iter()
        .take(25)
        .map(|book| json!({ "label": short(&book.title, 100), "value": format!("{}|{region}", book.asin), "description": short(&book.author(), 100) }))
        .collect();
    json!({
        "content": "Select a result from the list below:",
        "components": [{ "type": 1, "components": [{ "type": 3, "custom_id": "pick", "placeholder": "Choose a book", "options": options }] }],
    })
}

/// A book with what can be chosen about it. The choices are in the buttons themselves, so nothing has to be remembered.
fn details(book: &Book, region: &str, profiles: &[(i64, String)], chosen: i64) -> Value {
    let names = |people: &[catalog::Person]| {
        short(
            &people
                .iter()
                .map(|person| person.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            1000,
        )
    };
    let mut fields = vec![json!({ "name": "Author", "value": names(&book.authors) })];
    if !book.narrators.is_empty() {
        fields.push(json!({ "name": "Narrator", "value": names(&book.narrators) }));
    }
    if let Some(series) = book.series.first() {
        fields.push(json!({ "name": "Series", "value": short(&series.name, 1000) }));
    }
    if let Some(year) = book.released.as_deref().and_then(|date| date.get(..4)) {
        fields.push(json!({ "name": "Year", "value": year }));
    }
    fields.retain(|field| {
        field["value"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    });
    let about =
        crate::text::paragraphs(book.description.as_deref().unwrap_or_default()).join("\n\n");
    let mut embed = json!({ "title": short(&book.title, 250), "description": short(&about, 700), "fields": fields, "url": book.link() });
    if let Some(image) = &book.image {
        embed["thumbnail"] = json!({ "url": image });
    }
    let options: Vec<Value> =
        profiles.iter().take(25).map(|(id, name)| json!({ "label": short(name, 100), "value": format!("{}|{region}|{id}", book.asin), "default": *id == chosen })).collect();
    let mut rows = Vec::new();
    if options.len() > 1 {
        rows.push(json!({ "type": 1, "components": [{ "type": 3, "custom_id": "profile", "placeholder": "Quality profile", "options": options }] }));
    }
    rows.push(json!({ "type": 1, "components": [
        { "type": 2, "style": 3, "label": "Request", "custom_id": format!("request|{}|{region}|{chosen}", book.asin) },
        { "type": 2, "style": 2, "label": "Cancel", "custom_id": "cancel" },
    ] }));
    json!({ "content": "", "embeds": [embed], "components": rows })
}

async fn all_profiles(app: &App) -> Result<(Vec<(i64, String)>, i64)> {
    let mut all: Vec<(i64, String)> = profiles::all(&app.db)
        .await?
        .into_iter()
        .map(|(id, profile)| (id, profile.name))
        .collect();
    all.sort_by_key(|(_, name)| name.to_lowercase());
    let chosen = profiles::default_id(&app.db)
        .await?
        .or_else(|| all.first().map(|(id, _)| *id))
        .unwrap_or(0);
    Ok((all, chosen))
}

/// What is answered to one click or command.
async fn answer(app: &Shared, event: &Value) -> Result<Value> {
    let data = &event["data"];
    let plain = |text: String| json!({ "content": text, "embeds": [], "components": [] });
    if event["type"] == 2 {
        let title = data["options"][0]["options"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| option["name"] == "title");
        let title = title
            .and_then(|option| option["value"].as_str())
            .unwrap_or_default();
        let region = catalog::region(app, None).await?;
        let language = Settings::load(&app.db).await?.default_search_language;
        let books = catalog::search(app, title, &region, Some(&language)).await?;
        return Ok(if books.is_empty() {
            plain("No results found.".into())
        } else {
            list(&books, &region)
        });
    }
    let custom = data["custom_id"].as_str().unwrap_or_default();
    let value = data["values"][0].as_str().unwrap_or(custom);
    let parts: Vec<&str> = value.trim_start_matches("request|").split('|').collect();
    if custom == "cancel" {
        return Ok(plain("Cancelled.".into()));
    }
    let (Some(asin), Some(region)) = (
        parts.first().and_then(|asin| catalog::asin(asin)),
        parts.get(1),
    ) else {
        return Ok(plain("This is too old. Use the command again.".into()));
    };
    let region = catalog::audible::region(region);
    let (book, _) = catalog::by_asin(app, &asin, &region)
        .await?
        .ok_or_else(|| Error::not_found("The details of this book could not be loaded."))?;
    let (profiles, default) = all_profiles(app).await?;
    let chosen = parts
        .get(2)
        .and_then(|id| id.parse().ok())
        .filter(|id| profiles.iter().any(|(known, _)| known == id))
        .unwrap_or(default);
    if !custom.starts_with("request|") {
        return Ok(details(&book, &region, &profiles, chosen));
    }
    let who = event["member"]["user"]["username"]
        .as_str()
        .or_else(|| event["user"]["username"].as_str())
        .unwrap_or("somebody");
    let request = Request {
        metadata: Metadata::from(&book),
        quality_profile_id: Some(chosen),
        auto_search: true,
        source: "Discord",
        message: Some(format!(
            "Audiobook '{}' requested by {who} on Discord",
            book.title
        )),
        ..Request::default()
    };
    Ok(plain(match add(app, &request).await? {
        Added::New(_) => format!(
            "Request submitted! Added {} by {}.",
            book.title,
            book.author()
        ),
        Added::Known(_) => format!("{} is in the library already.", book.title),
    }))
}

async fn handle(app: Shared, settings: Settings, event: Value) {
    let (Some(id), Some(token)) = (event["id"].as_str(), event["token"].as_str()) else {
        return;
    };
    let respond = format!("interactions/{id}/{token}/callback");
    let channel = filled(settings.discord_channel_id.as_ref());
    if let Some(channel) = channel.filter(|channel| event["channel_id"].as_str() != Some(channel)) {
        let text = format!("This bot is configured to only respond in <#{channel}>.");
        let _ = call(
            reqwest::Method::POST,
            &respond,
            None,
            &json!({ "type": 4, "data": { "content": text, "flags": PRIVATE } }),
        )
        .await;
        return;
    }
    // Discord waits three seconds, and searching can take longer. So it is told first that an answer is coming.
    let first = if event["type"] == 2 {
        json!({ "type": 5, "data": { "flags": PRIVATE } })
    } else {
        json!({ "type": 6 })
    };
    if let Err(error) = call(reqwest::Method::POST, &respond, None, &first).await {
        tracing::warn!("{}", error.message());
        return;
    }
    let text = answer(&app, &event).await.unwrap_or_else(
        |error| json!({ "content": error.message(), "embeds": [], "components": [] }),
    );
    let application = filled(settings.discord_application_id.as_ref()).unwrap_or_default();
    if let Err(error) = call(
        reqwest::Method::PATCH,
        &format!("webhooks/{application}/{token}/messages/@original"),
        None,
        &text,
    )
    .await
    {
        tracing::warn!("{}", error.message());
    }
}

/// Stays connected until something goes wrong. Says whether it is worth trying again.
async fn listen(app: &Shared, settings: &Settings, token: &str) -> Result<()> {
    let broken = |_| Error::bad("The connection to Discord broke.");
    let (socket, _) = tokio::time::timeout(
        Duration::from_secs(30),
        connect_async("wss://gateway.discord.gg/?v=10&encoding=json"),
    )
    .await
    .map_err(|_| Error::bad("Discord does not answer."))?
    .map_err(|_| Error::bad("Discord could not be reached."))?;
    let (mut out, mut input) = socket.split();
    let mut last = Value::Null;
    let mut every = Duration::from_secs(40);
    let mut next = Instant::now() + every;
    let mut is_heard = true;
    loop {
        let message = tokio::select! {
            () = app.discord.bell.notified() => {
                let _ = out.close().await;
                app.discord.bell.notify_one();
                return Ok(());
            }
            () = tokio::time::sleep_until(next) => {
                if !is_heard {
                    return Err(Error::bad("Discord went silent."));
                }
                is_heard = false;
                next = Instant::now() + every;
                out.send(Message::text(json!({ "op": 1, "d": last }).to_string())).await.map_err(broken)?;
                continue;
            }
            message = input.next() => message,
        };
        let text = match message {
            Some(Ok(Message::Text(text))) => text,
            Some(Ok(Message::Close(reason))) => {
                let code = reason.map_or(0, |reason| u16::from(reason.code));
                return Err(Error::bad(match code {
                    4004 => "Discord does not accept the token of the bot.".to_owned(),
                    4014 => "Discord does not allow this bot what it asks for.".to_owned(),
                    _ => format!("Discord closed the connection ({code})."),
                }));
            }
            Some(Ok(_)) => continue,
            Some(Err(_)) | None => return Err(Error::bad("The connection to Discord broke.")),
        };
        let Ok(event) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if !event["s"].is_null() {
            last = event["s"].clone();
        }
        match event["op"].as_i64() {
            Some(10) => {
                every = Duration::from_millis(
                    event["d"]["heartbeat_interval"]
                        .as_u64()
                        .unwrap_or(41_250)
                        .max(5_000),
                );
                next = Instant::now() + every / 2;
                let hello = json!({ "op": 2, "d": { "token": token, "intents": 0,
                    "properties": { "os": std::env::consts::OS, "browser": "listenarr", "device": "listenarr" } } });
                out.send(Message::text(hello.to_string()))
                    .await
                    .map_err(broken)?;
            }
            Some(11) => is_heard = true,
            Some(1) => next = Instant::now(),
            Some(7 | 9) => return Err(Error::bad("Discord wants a new connection.")),
            Some(0) if event["t"] == "READY" => {
                let name = event["d"]["user"]["username"]
                    .as_str()
                    .unwrap_or("the bot")
                    .to_owned();
                tracing::info!("Connected to Discord as {name}");
                app.discord.say(format!("connected as {name}"));
            }
            Some(0) if event["t"] == "INTERACTION_CREATE" => {
                tokio::spawn(handle(app.clone(), settings.clone(), event["d"].clone()));
            }
            _ => {}
        }
    }
}

/// Runs as long as Listenarr does, and connects when the settings want it.
pub async fn run(app: Shared) {
    let mut wait = Duration::from_secs(5);
    loop {
        let settings = Settings::load(&app.db).await.unwrap_or_default();
        let token = filled(settings.discord_bot_token.as_ref())
            .filter(|_| settings.discord_bot_enabled && check(&settings).is_ok());
        let Some(token) = token else {
            app.discord.say("off");
            app.discord.bell.notified().await;
            continue;
        };
        app.discord.say("connecting");
        let result = match register(&settings, &token).await {
            Ok(()) => listen(&app, &settings, &token).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(()) => wait = Duration::from_secs(5),
            Err(error) => {
                tracing::warn!("{}", error.message());
                app.discord
                    .say(format!("not connected. {}", error.message()));
                let is_refused = error.message().contains("token");
                wait = if is_refused {
                    Duration::from_secs(6 * 3600)
                } else {
                    (wait * 2).min(Duration::from_secs(900))
                };
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    () = app.discord.bell.notified() => wait = Duration::from_secs(5),
                }
            }
        }
    }
}

pub async fn bot_status(State(app): State<Shared>) -> Json<Value> {
    let state = state(&app);
    Json(json!({ "success": true, "isRunning": state.starts_with("connected"), "status": state }))
}

async fn switch(app: &Shared, on: bool) -> Result<Json<Value>> {
    let mut settings = Settings::load(&app.db).await?;
    settings.discord_bot_enabled = on;
    check(&settings)?;
    settings.save(&app.db).await?;
    app.discord.again();
    Ok(Json(
        json!({ "success": true, "message": if on { "The bot is starting." } else { "The bot stops." }, "status": if on { "running" } else { "stopped" } }),
    ))
}

pub async fn switch_on(State(app): State<Shared>) -> Result<Json<Value>> {
    switch(&app, true).await
}

pub async fn switch_off(State(app): State<Shared>) -> Result<Json<Value>> {
    switch(&app, false).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_choice_in_the_buttons() {
        let book = Book {
            asin: "B0TEST0001".into(),
            title: "A Book".into(),
            authors: vec![catalog::Person {
                asin: None,
                name: "Jo Inkwell".into(),
            }],
            ..Book::default()
        };
        let shown = details(&book, "uk", &[(1, "Any".into()), (2, "Good".into())], 2);
        assert_eq!(
            shown["components"][1]["components"][0]["custom_id"],
            "request|B0TEST0001|uk|2"
        );
        assert_eq!(
            shown["components"][0]["components"][0]["options"][1]["default"],
            true
        );
        assert_eq!(
            list(&[book], "uk")["components"][0]["components"][0]["options"][0]["value"],
            "B0TEST0001|uk"
        );
        let settings = |group: &str| Settings {
            discord_bot_enabled: true,
            discord_bot_token: Some("t".into()),
            discord_application_id: Some("1".into()),
            discord_command_group_name: Some(group.into()),
            ..Settings::default()
        };
        assert!(check(&settings("request")).is_ok() && check(&settings("Two Words")).is_err());
    }
}
