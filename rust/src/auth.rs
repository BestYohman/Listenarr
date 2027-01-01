//! Who may see what. Accounts and sessions are those of the C# version, so a sign-in works in both.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Form, Json,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use time::OffsetDateTime;

use crate::{
    App, Shared, dates,
    db::get,
    error::{Error, Result},
    pages,
};

const COOKIE: &str = "listenarr_session";
const ROUNDS: u32 = 100_000;
const MOST_FAILURES: u32 = 5;
const BLOCKED_FOR: Duration = Duration::from_secs(10 * 60);
const SESSION: Duration = Duration::from_secs(8 * 60 * 60);
const REMEMBERED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Who asks. Without a sign-in this is nobody in particular, who may still see everything.
#[derive(Clone, Debug, PartialEq)]
pub enum Visitor {
    User { name: String, is_admin: bool },
    ApiKey,
    Nobody,
}

/// Where somebody signs in from, and with which name.
type Who = (IpAddr, String);

/// Wrong passwords: how many, and until when the next one has to wait.
#[derive(Default)]
pub struct Attempts(Mutex<HashMap<Who, (u32, Option<Instant>)>>);

impl Visitor {
    /// Without a sign-in, whoever is here may do everything.
    pub fn is_admin(&self) -> bool {
        !matches!(
            self,
            Self::User {
                is_admin: false,
                ..
            }
        )
    }
}

impl Attempts {
    fn seconds_to_wait(&self, who: &Who) -> Option<u64> {
        let attempts = self.0.lock().unwrap();
        let until = attempts.get(who)?.1?;
        let left = until.checked_duration_since(Instant::now())?;
        Some(left.as_secs() + 1)
    }

    fn failed(&self, who: Who) {
        let mut attempts = self.0.lock().unwrap();
        // Names can be made up without end, so what is over is forgotten.
        if attempts.len() > 1000 {
            attempts.retain(|_, (_, until)| until.is_some_and(|until| until > Instant::now()));
        }
        let (failures, until) = attempts.entry(who).or_default();
        *failures += 1;
        if *failures >= MOST_FAILURES {
            *until = Some(Instant::now() + BLOCKED_FOR);
        }
    }

    fn worked(&self, who: &Who) {
        self.0.lock().unwrap().remove(who);
    }
}

fn hash_of(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

fn is_password(password: &str, stored: &str) -> bool {
    let Some((salt, hash)) = stored.split_once(':') else {
        return false;
    };
    let (Ok(salt), Ok(hash)) = (STANDARD.decode(salt), STANDARD.decode(hash)) else {
        return false;
    };
    if hash.is_empty() {
        return false;
    }
    let mut computed = vec![0; hash.len()];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, ROUNDS, &mut computed);
    computed.ct_eq(&hash).into()
}

pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(name)?.strip_prefix('='))
        .filter(|token| !token.is_empty())
}

async fn visitor(app: &App, headers: &HeaderMap) -> Result<Visitor> {
    if let Some(key) = app.config.api_key() {
        let given = headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok())
            .or_else(|| {
                let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
                let (kind, key) = value.split_once(' ')?;
                kind.eq_ignore_ascii_case("ApiKey").then(|| key.trim())
            });
        if given.is_some_and(|given| given.as_bytes().ct_eq(key.as_bytes()).into()) {
            return Ok(Visitor::ApiKey);
        }
    }
    let Some(token) = cookie(headers, COOKIE) else {
        return Ok(Visitor::Nobody);
    };
    let session =
        sqlx::query("SELECT Username, IsAdmin, ExpiresAt FROM UserSessions WHERE TokenHash = ?")
            .bind(hash_of(token))
            .fetch_optional(&app.db)
            .await?;
    Ok(session
        .filter(|session| is_in_future(&get::<String>(session, "ExpiresAt")))
        .map_or(Visitor::Nobody, |session| Visitor::User {
            name: get(&session, "Username"),
            is_admin: get(&session, "IsAdmin"),
        }))
}

fn is_in_future(text: &str) -> bool {
    dates::read(text).is_some_and(|at| at > OffsetDateTime::now_utc())
}

/// What anyone may open: the sign-in itself, and what its page is made of.
fn is_open(path: &str) -> bool {
    path == "/login"
        || path == "/favicon.ico"
        || path.starts_with("/assets/")
        || [
            "/api/v1/account/",
            "/api/v1/configuration/bootstrap",
            "/api/v1/system/ready",
        ]
        .iter()
        .any(|open| path.starts_with(open))
}

/// A page of another site may not send anything in the user's name.
fn is_from_here(request: &Request) -> bool {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return true;
    }
    let text = |name| {
        request
            .headers()
            .get(name)
            .and_then(|value: &HeaderValue| value.to_str().ok())
    };
    match (text(header::ORIGIN), text(header::HOST)) {
        (Some(origin), Some(host)) => origin
            .split_once("://")
            .is_some_and(|(_, from)| from == host),
        // Programs send no origin, and browsers always do.
        (None, _) => true,
        _ => false,
    }
}

pub async fn guard(State(app): State<Shared>, mut request: Request, next: Next) -> Response {
    let visitor = match visitor(&app, request.headers()).await {
        Ok(visitor) => visitor,
        Err(error) => return error.into_response(),
    };
    if visitor != Visitor::ApiKey && !is_from_here(&request) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "message": "Sent from another site" })),
        )
            .into_response();
    }
    let path = request.uri().path().to_owned();
    if app.config.requires_sign_in() && visitor == Visitor::Nobody && !is_open(&path) {
        return if path.starts_with("/api/") {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "message": "Authentication required" })),
            )
                .into_response()
        } else {
            let wanted = request
                .uri()
                .path_and_query()
                .map_or("/", |path| path.as_str());
            Redirect::to(&format!("/login?returnTo={}", urlencoding::encode(wanted)))
                .into_response()
        };
    }
    let only_reads = matches!(*request.method(), Method::GET | Method::HEAD)
        || is_open(&path)
        || path == "/logout";
    let refusal = if only_reads {
        None
    } else if app.look {
        Some("This one only shows your library, next to the version that does the work.")
    } else if visitor.is_admin() {
        None
    } else {
        Some("Only an administrator can change things.")
    };
    if let Some(refusal) = refusal {
        return if path.starts_with("/api/") {
            (StatusCode::FORBIDDEN, Json(json!({ "message": refusal }))).into_response()
        } else {
            let back = request
                .headers()
                .get(header::REFERER)
                .and_then(|from| from.to_str().ok());
            let back = back
                .and_then(|from| from.split_once("://")?.1.split_once('/'))
                .map(|(_, path)| format!("/{path}"));
            crate::forms::go(
                safe_return(back.as_deref()),
                &crate::forms::Notice {
                    is_problem: true,
                    text: refusal.to_owned(),
                },
            )
        };
    }
    request.extensions_mut().insert(visitor);
    next.run(request).await
}

pub async fn me(axum::Extension(visitor): axum::Extension<Visitor>) -> Json<Value> {
    Json(match visitor {
        Visitor::User { name, .. } => json!({ "authenticated": true, "name": name }),
        Visitor::ApiKey => json!({ "authenticated": true, "name": "ApiKey" }),
        Visitor::Nobody => json!({ "authenticated": false }),
    })
}

/// Nothing here needs it: requests of other sites are refused by where they come from. Other programs still ask for it.
pub async fn antiforgery() -> Json<Value> {
    Json(json!({ "token": "not-needed" }))
}

pub async fn bootstrap(State(app): State<Shared>) -> Json<Value> {
    Json(json!({
        "authenticationRequired": app.config.requires_sign_in(),
        "apiVersion": app.config.api_version(),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct SignIn {
    username: String,
    password: String,
    #[serde(deserialize_with = "tick")]
    remember_me: bool,
    return_to: Option<String>,
}

/// JSON says true, and a form says "on".
fn tick<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<bool, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Bool(ticked) => ticked,
        Value::String(word) => matches!(word.as_str(), "on" | "true"),
        _ => false,
    })
}

enum Outcome {
    Welcome(Option<HeaderValue>),
    Missing,
    Wrong,
    Wait(u64),
}

async fn sign_in(app: &App, from: IpAddr, form: &SignIn) -> Result<Outcome> {
    if form.username.trim().is_empty() || form.password.trim().is_empty() {
        return Ok(Outcome::Missing);
    }
    let who = (from, form.username.clone());
    if let Some(seconds) = app.attempts.seconds_to_wait(&who) {
        return Ok(Outcome::Wait(seconds));
    }
    let user = sqlx::query("SELECT Username, PasswordHash, IsAdmin FROM Users WHERE Username = ?")
        .bind(&form.username)
        .fetch_optional(&app.db)
        .await?;
    let stored: Option<String> = user.as_ref().map(|user| get(user, "PasswordHash"));
    let password = form.password.clone();
    // Slow on purpose, so it must not hold up the others. An unknown name takes as long as a wrong password.
    let is_right = tokio::task::spawn_blocking(move || {
        is_password(
            &password,
            stored
                .as_deref()
                .unwrap_or("AAAA:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
        ) && stored.is_some()
    })
    .await?;
    let Some(user) = user.filter(|_| is_right) else {
        app.attempts.failed(who.clone());
        return Ok(app
            .attempts
            .seconds_to_wait(&who)
            .map_or(Outcome::Wrong, Outcome::Wait));
    };
    app.attempts.worked(&who);
    if !app.config.requires_sign_in() {
        return Ok(Outcome::Welcome(None));
    }
    let mut bytes = [0; 32];
    rand::rng().fill_bytes(&mut bytes);
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let lasts = if form.remember_me {
        REMEMBERED
    } else {
        SESSION
    };
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "INSERT INTO UserSessions (Username, TokenHash, IsAdmin, RememberMe, CreatedAt, ExpiresAt, LastAccessed)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(get::<String>(&user, "Username"))
    .bind(hash_of(&token))
    .bind(get::<bool>(&user, "IsAdmin"))
    .bind(form.remember_me)
    .bind(dates::stored(now))
    .bind(dates::stored(now + lasts))
    .bind(dates::stored(now))
    .execute(&app.db)
    .await?;
    Ok(Outcome::Welcome(Some(HeaderValue::from_str(&format!(
        "{COOKIE}={token}; Max-Age={}; Path=/; HttpOnly; SameSite=Strict",
        lasts.as_secs()
    ))?)))
}

pub async fn api_sign_in(
    State(app): State<Shared>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    Json(form): Json<SignIn>,
) -> Result<Response> {
    Ok(match sign_in(&app, from.ip(), &form).await? {
        Outcome::Welcome(cookie) => {
            let kind = if cookie.is_some() { "session" } else { "none" };
            let mut response =
                Json(json!({ "message": "Logged in", "authType": kind })).into_response();
            if let Some(cookie) = cookie {
                response.headers_mut().insert(header::SET_COOKIE, cookie);
            }
            response
        }
        Outcome::Missing => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "message": "Username and password required" })),
        )
            .into_response(),
        Outcome::Wrong => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "Invalid credentials" })),
        )
            .into_response(),
        Outcome::Wait(seconds) => (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, seconds.to_string())],
            Json(json!({
                "message": "Too many failed login attempts, try again later",
                "retryAfterSeconds": seconds,
            })),
        )
            .into_response(),
    })
}

/// Only a page of this app: `//elsewhere` would be another site.
pub fn safe_return(to: Option<&str>) -> &str {
    to.filter(|to| {
        to.starts_with('/')
            && !to.starts_with("//")
            && !to.contains('\\')
            && !to.contains(char::is_control)
    })
    .unwrap_or("/")
}

pub async fn page_sign_in(
    State(app): State<Shared>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    Form(form): Form<SignIn>,
) -> Result<Response> {
    let back = safe_return(form.return_to.as_deref());
    let problem = match sign_in(&app, from.ip(), &form).await? {
        Outcome::Welcome(cookie) => {
            let mut response = Redirect::to(back).into_response();
            if let Some(cookie) = cookie {
                response.headers_mut().insert(header::SET_COOKIE, cookie);
            }
            return Ok(response);
        }
        Outcome::Missing => "Enter your username and password.".to_owned(),
        Outcome::Wrong => "The username or password is not right.".to_owned(),
        Outcome::Wait(seconds) => format!(
            "Too many wrong tries. Try again in {} minutes.",
            seconds.div_ceil(60)
        ),
    };
    Ok((
        StatusCode::UNAUTHORIZED,
        pages::login::page(&form.username, back, Some(&problem)),
    )
        .into_response())
}

/// Adds a person, or gives a known one a new password. Everyone is an administrator, as in the C# version.
pub async fn set_password(db: &sqlx::SqlitePool, name: &str, password: &str) -> Result<()> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::bad("Choose a username."));
    }
    if password.chars().count() < 8 {
        return Err(Error::bad("The password needs at least 8 characters."));
    }
    let password = password.to_owned();
    let stored = tokio::task::spawn_blocking(move || {
        let salt = rand::random::<[u8; 16]>();
        let mut hash = [0; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, ROUNDS, &mut hash);
        format!("{}:{}", STANDARD.encode(salt), STANDARD.encode(hash))
    })
    .await?;
    let changed = sqlx::query("UPDATE Users SET PasswordHash = ? WHERE Username = ?")
        .bind(&stored)
        .bind(&name)
        .execute(db)
        .await?;
    if changed.rows_affected() == 0 {
        sqlx::query(
            "INSERT INTO Users (Username, PasswordHash, IsAdmin, CreatedAt) VALUES (?, ?, 1, ?)",
        )
        .bind(&name)
        .bind(&stored)
        .bind(dates::now())
        .execute(db)
        .await?;
    } else {
        // Whoever knew the old password is signed out.
        sqlx::query("DELETE FROM UserSessions WHERE Username = ?")
            .bind(&name)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub async fn admins(db: &sqlx::SqlitePool) -> Result<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT Username FROM Users WHERE IsAdmin ORDER BY Username")
            .fetch_all(db)
            .await?,
    )
}

pub async fn list_admins(State(app): State<Shared>) -> Result<Json<Value>> {
    let admins: Vec<Value> = admins(&app.db)
        .await?
        .into_iter()
        .map(|name| json!({ "username": name, "isAdmin": true }))
        .collect();
    Ok(Json(json!(admins)))
}

async fn end_session(app: &App, headers: &HeaderMap) -> Result<HeaderValue> {
    if let Some(token) = cookie(headers, COOKIE) {
        sqlx::query("DELETE FROM UserSessions WHERE TokenHash = ?")
            .bind(hash_of(token))
            .execute(&app.db)
            .await?;
    }
    Ok(HeaderValue::from_str(&format!(
        "{COOKIE}=; Max-Age=0; Path=/; HttpOnly; SameSite=Strict"
    ))?)
}

pub async fn api_sign_out(State(app): State<Shared>, headers: HeaderMap) -> Result<Response> {
    let cookie = end_session(&app, &headers).await?;
    let kind = if app.config.requires_sign_in() {
        "session"
    } else {
        "none"
    };
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "message": "Logged out successfully", "authType": kind })),
    )
        .into_response())
}

pub async fn page_sign_out(State(app): State<Shared>, headers: HeaderMap) -> Result<Response> {
    let cookie = end_session(&app, &headers).await?;
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to("/login")).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_a_password_of_the_c_sharp_version() {
        // From reference/seed.py.
        let stored = include_str!("../reference/seed.sql")
            .lines()
            .find(|line| line.contains("\"Users\""))
            .and_then(|line| line.split('\'').nth(3))
            .unwrap();
        assert!(is_password("correct horse", stored));
        assert!(!is_password("correct horses", stored));
        assert!(!is_password("", ""));
        assert!(!is_password("x", "AAAA:"));
    }

    #[test]
    fn goes_back_only_to_its_own_pages() {
        for (to, expected) in [
            (Some("/history?page=2"), "/history?page=2"),
            (Some("//evil.example"), "/"),
            (Some("/\\evil.example"), "/"),
            (Some("https://evil.example"), "/"),
            (None, "/"),
        ] {
            assert_eq!(safe_return(to), expected);
        }
    }

    #[test]
    fn blocks_after_five_wrong_passwords() {
        let attempts = Attempts::default();
        let who = (IpAddr::from([127, 0, 0, 1]), "admin".to_owned());
        for _ in 0..4 {
            attempts.failed(who.clone());
        }
        assert_eq!(attempts.seconds_to_wait(&who), None);
        attempts.failed(who.clone());
        assert!(
            attempts
                .seconds_to_wait(&who)
                .is_some_and(|seconds| seconds > 590)
        );
        attempts.worked(&who);
        assert_eq!(attempts.seconds_to_wait(&who), None);
    }

    #[test]
    fn knows_when_a_session_is_over() {
        let now = OffsetDateTime::now_utc();
        assert!(is_in_future(&dates::stored(now + Duration::from_secs(60))));
        assert!(!is_in_future(&dates::stored(now - Duration::from_secs(60))));
        assert!(!is_in_future(""));
    }
}
