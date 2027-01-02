//! Compares the answers with the ones recorded from the C# version, which had the same database.

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{App, Shared, config::Config, db, routes};

mod flows;
mod world;

const RECORDED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/reference/recorded");

/// These leave out what only the C# version can use.
const SHORTER: [&str; 2] = ["settings", "rootfolders"];

/// A copy of the database in a folder of its own, which is removed afterwards.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let folder =
            std::env::temp_dir().join(format!("listenarr-test-{:016x}", rand::random::<u64>()));
        let database = folder.join("config").join("database");
        std::fs::create_dir_all(&database).unwrap();
        std::fs::copy(
            Path::new(RECORDED).join("test.db"),
            database.join("listenarr.db"),
        )
        .unwrap();
        Self(folder)
    }

    async fn app(&self, settings: Value, change: impl FnOnce(&mut App)) -> Shared {
        let config = Config::for_test(self.0.clone(), settings);
        let db = db::open(&config.database()).await.unwrap();
        let mut app = App::new(config, db, false);
        change(&mut app);
        Arc::new(app)
    }

    async fn router(&self, settings: Value) -> Router {
        routes::router(self.app(settings, |_| {}).await)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // The check in reference/back.sh goes on with them.
        if std::env::var_os("LISTENARR_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn request(method: &str, address: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(address)
        .header(header::HOST, "localhost:4546")
        .extension(ConnectInfo(SocketAddr::from((Ipv4Addr::LOCALHOST, 5000))))
}

async fn send(
    router: &Router,
    request: Request<Body>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let answer = router.clone().oneshot(request).await.unwrap();
    let (head, body) = answer.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (
        head.status,
        head.headers,
        String::from_utf8_lossy(&body).into_owned(),
    )
}

async fn open(router: &Router, address: &str) -> (StatusCode, String) {
    let (status, _, body) =
        send(router, request("GET", address).body(Body::empty()).unwrap()).await;
    (status, body)
}

/// Identifiers that are only in the book's own fields are made on every request, with the time of the request.
fn without_times_of_the_request(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(without_times_of_the_request),
        Value::Object(fields) => {
            if fields.get("id") == Some(&json!(0)) && fields.contains_key("valueNormalized") {
                for time in ["createdAt", "updatedAt"] {
                    assert!(fields[time].as_str().unwrap().ends_with('Z'));
                    fields[time] = "the time of the request".into();
                }
            }
            fields.values_mut().for_each(without_times_of_the_request);
        }
        _ => {}
    }
}

/// Where two answers differ, in a form that can be read.
fn differences(at: &str, expected: &Value, actual: &Value, all: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            let names = |fields: &serde_json::Map<String, Value>| {
                fields.keys().cloned().collect::<Vec<_>>()
            };
            if names(expected) != names(actual) {
                all.push(format!(
                    "{at}: fields {:?}, not {:?}",
                    names(actual),
                    names(expected)
                ));
            }
            for (name, expected) in expected {
                if let Some(actual) = actual.get(name) {
                    differences(&format!("{at}.{name}"), expected, actual, all);
                }
            }
        }
        (Value::Array(expected), Value::Array(actual)) if expected.len() == actual.len() => {
            for (number, (expected, actual)) in expected.iter().zip(actual).enumerate() {
                differences(&format!("{at}[{number}]"), expected, actual, all);
            }
        }
        _ if expected != actual => all.push(format!("{at}: {actual}, not {expected}")),
        _ => {}
    }
}

#[tokio::test]
async fn answers_like_the_c_sharp_version() {
    let home = Home::new();
    let router = home.router(json!({})).await;
    let statuses = std::fs::read_to_string(Path::new(RECORDED).join("status.tsv")).unwrap();
    let mut problems = Vec::new();
    let mut compared = 0;
    for line in statuses.lines() {
        let [expected_status, name, address] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("Cannot read the line {line}");
        };
        if SHORTER.contains(&name) {
            continue;
        }
        let expected =
            std::fs::read_to_string(Path::new(RECORDED).join(format!("{name}.json"))).unwrap();
        let mut expected: Value = serde_json::from_str(&expected).unwrap();
        let (status, body) = open(&router, address).await;
        if status.as_str() != expected_status {
            problems.push(format!("{name}: status {status}, not {expected_status}"));
            continue;
        }
        let mut actual: Value = serde_json::from_str(&body).unwrap();
        without_times_of_the_request(&mut expected);
        without_times_of_the_request(&mut actual);
        if name == "qualityprofiles" {
            // The C# version was just changing this one, and says so with a "Z" that is gone afterwards.
            let updated = expected[0]["updatedAt"]
                .as_str()
                .unwrap()
                .trim_end_matches('Z')
                .to_owned();
            expected[0]["updatedAt"] = updated.into();
        }
        differences(name, &expected, &actual, &mut problems);
        compared += 1;
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(compared > 35, "Only {compared} answers were compared");
}

#[tokio::test]
async fn every_page_opens() {
    let home = Home::new();
    let router = home.router(json!({})).await;
    for (address, expected) in [
        ("/audiobooks", "20 books"),
        ("/audiobooks?group=authors", "<h1>Authors</h1>"),
        ("/audiobooks?group=series", "<h1>Series</h1>"),
        ("/audiobooks?show=missing&sort=author", "missing"),
        ("/audiobooks?search=nothing+like+this", "No book fits"),
        ("/audiobooks/1", "ASIN"),
        ("/history", "Example Indexer"),
        ("/history?kind=failed", "ailed"),
        ("/blocklist", "<td>"),
        ("/wanted", "<h1>Missing</h1>"),
        ("/wanted/cutoff", "<h1>Cutoff Unmet</h1>"),
        ("/system", "Memory"),
        ("/system/about", "What's new"),
        ("/system/updates", "Installed"),
        ("/logs", "<h1>Log"),
        ("/calendar?month=2027-01", "January 2027"),
        ("/activity", "<h1>Queue</h1>"),
        ("/add-new", "<h1>Add New</h1>"),
        ("/add-new/list", "<h1>"),
        ("/library-import", "<h1>Library Import</h1>"),
        ("/audiobooks?look=table", "<th>Narrator</th>"),
        ("/audiobooks?look=overview", "read by"),
        ("/audiobooks?choose=true", "Organize"),
        ("/audiobooks/1/edit", "<form"),
        ("/audiobooks/1/organize", "<h1>Organize</h1>"),
        ("/audiobooks/1/remove", "<form"),
        ("/audiobooks/1/import", "Import files"),
        ("/history?sort=book&up=true", "aria-sort=\"ascending\""),
        ("/settings/folders", "<h1>"),
        ("/settings/indexers", "<h1>Indexers</h1>"),
        ("/settings/abook", "<h1>"),
        ("/settings/clients", "<h1>"),
        ("/settings/profiles", "<h1>"),
        ("/settings/notifications", "<h1>"),
        ("/settings/discord", "Right now"),
        ("/settings/general", "<h1>"),
    ] {
        let (status, body) = open(&router, address).await;
        assert_eq!(status, StatusCode::OK, "{address}");
        assert!(body.contains(expected), "{address} has no {expected}");
    }
    for id in 1..=20 {
        assert_eq!(
            open(&router, &format!("/audiobooks/{id}")).await.0,
            StatusCode::OK,
            "book {id}"
        );
    }
    assert_eq!(
        open(&router, "/audiobooks/999").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(open(&router, "/nothing").await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        open(&router, "/assets/listenarr.css").await.0,
        StatusCode::OK
    );
    assert_eq!(
        open(&router, "/assets/../Cargo.toml").await.0,
        StatusCode::NOT_FOUND
    );
}

/// Follows a form to the page after it, and returns what that says at the top.
async fn press(router: &Router, address: &str, body: &str) -> (String, String) {
    let (status, headers, page) = send(router, form(address, body)).await;
    if !status.is_redirection() {
        return (address.to_owned(), page);
    }
    let to = headers[header::LOCATION].to_str().unwrap().to_owned();
    let cookie = headers.get(header::SET_COOKIE).map_or("", |cookie| {
        cookie.to_str().unwrap().split(';').next().unwrap()
    });
    let next = request("GET", &to)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    (to, send(router, next).await.2)
}

#[tokio::test]
async fn changes_settings_on_the_pages() {
    let home = Home::new();
    let library = home.0.join("library");
    std::fs::create_dir_all(library.join("inside")).unwrap();
    let router = home.router(json!({})).await;
    for address in [
        "/settings/folders/0",
        "/settings/folders/1",
        "/settings/indexers",
        "/settings/indexers/0?kind=MyAnonamouse",
        "/settings/clients",
        "/settings/clients/new?kind=qbittorrent",
        "/settings/profiles",
        "/settings/profiles/0",
        "/settings/profiles/1",
        "/settings/notifications",
        "/settings/notifications/new",
        "/settings/discord",
        "/settings/general",
        "/audiobooks/1/edit",
        "/audiobooks/1/remove",
        "/audiobooks?choose=true",
    ] {
        assert_eq!(open(&router, address).await.0, StatusCode::OK, "{address}");
    }

    let typed = urlencoding::encode(library.to_str().unwrap()).into_owned();
    let (to, page) = press(
        &router,
        "/settings/folders/0",
        &format!("name=New&path={typed}&default=on&do=save"),
    )
    .await;
    assert_eq!(to, "/settings/folders");
    assert!(page.contains("The folder is added."));
    let (_, page) = press(
        &router,
        "/settings/folders/0",
        &format!("name=Twice&path={typed}%2Finside&do=save"),
    )
    .await;
    assert!(page.contains("overlaps"), "{page}");
    let (_, page) = press(&router, "/settings/folders/1", "do=delete").await;
    assert!(page.contains("Move or remove them first"));

    let (_, page) = press(
        &router,
        "/settings/indexers/0",
        "implementation=Newznab&name=Mine&url=https%3A%2F%2Findexer.example%2Fapi&key=a-secret&categories=3030&priority=3&enabled=on&automatic=on&interactive=on&do=save",
    )
    .await;
    assert!(page.contains("Mine is saved."), "{page}");
    let (_, body) = open(&router, "/api/v1/indexers").await;
    assert!(
        body.contains("\"url\":\"https://indexer.example\"") && !body.contains("a-secret"),
        "{body}"
    );
    let (_, page) = open(&router, "/settings/indexers/1").await;
    assert!(page.contains("Leave empty to keep it") && !page.contains("a-secret"));
    press(&router, "/settings/indexers/1", "implementation=Newznab&name=Renamed&url=https%3A%2F%2Findexer.example&key=&categories=3030&priority=3&do=save").await;
    let database = sqlx::SqlitePool::connect(
        home.0
            .join("config/database/listenarr.db")
            .to_str()
            .unwrap(),
    )
    .await
    .unwrap();
    let (name, key, on): (String, String, bool) =
        sqlx::query_as("SELECT Name, ApiKey, IsEnabled FROM Indexers")
            .fetch_one(&database)
            .await
            .unwrap();
    assert_eq!(
        (name.as_str(), key.as_str(), on),
        ("Renamed", "a-secret", false)
    );

    let (_, page) = press(&router, "/settings/clients/new", "kind=sabnzbd&name=Sab&host=localhost&port=8080&apiKey=k&category=books&afterwards=remove&enabled=on&do=save").await;
    assert!(page.contains("Sab is saved."), "{page}");
    let (_, body) = open(&router, "/api/v1/download-clients").await;
    assert!(body.contains("\"apiKey\":\"REDACTED\""), "{body}");

    let (_, page) = press(
        &router,
        "/settings/general",
        "part=names&folder=%7BWriter%7D&file=%7BTitle%7D&files=%7BTitle%7D",
    )
    .await;
    assert!(page.contains("is not known"));
    let (_, page) = press(
        &router,
        "/settings/general",
        "part=names&folder=%7BAuthor%7D%2F%7BTitle%7D&file=%7BTitle%7D&files=%7BTitle%7D",
    )
    .await;
    assert!(page.contains("Saved."));
    let (_, page) = press(
        &router,
        "/settings/general",
        &format!("part=importing&action=copy&kinds=mp3%2C+m4b&bins={typed}"),
    )
    .await;
    assert!(page.contains("overlaps a library folder"));

    let (_, page) = press(&router, "/settings/profiles/0", "name=Mine&step=MP3+64kbps&step=FLAC&allowed=MP3+64kbps&cutoff=MP3+64kbps&upgrades=on&do=save").await;
    assert!(page.contains("Mine is saved."), "{page}");
    let first: String = sqlx::query_scalar(
        "SELECT json_extract(Qualities, '$[0].Quality') FROM QualityProfiles WHERE Name = 'Mine'",
    )
    .fetch_one(&database)
    .await
    .unwrap();
    assert_eq!(first, "MP3 64kbps");
    let (_, page) = press(&router, "/settings/profiles/1", "do=delete").await;
    assert!(page.contains("profile for new books"));

    // The sign-in can only be switched on when somebody can sign in.
    sqlx::query("DELETE FROM Users")
        .execute(&database)
        .await
        .unwrap();
    let (_, page) = press(
        &router,
        "/settings/general",
        "part=access&sign_in=on&network=on",
    )
    .await;
    assert!(page.contains("Choose a username and a password first."));
    press(
        &router,
        "/settings/general",
        "part=access&sign_in=on&network=on&username=me&password=long+enough",
    )
    .await;
    assert_eq!(
        open(&router, "/api/v1/library").await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, ..) = send(&router, form("/login", "username=me&password=long+enough")).await;
    assert!(status.is_redirection());
}

#[tokio::test]
async fn changes_and_removes_books() {
    let home = Home::new();
    let books = home.0.join("books");
    let folder = books.join("Ada Lowell").join("A Quiet Harbor");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(books.join("Other")).unwrap();
    let router = home.router(json!({})).await;
    let database = sqlx::SqlitePool::connect(
        home.0
            .join("config/database/listenarr.db")
            .to_str()
            .unwrap(),
    )
    .await
    .unwrap();

    let (_, page) = press(
        &router,
        "/audiobooks/1/edit",
        "title=New+Title&authors=Ada+Lowell%0ABen+Cho&narrators=&series=Harbor+Lane+%231.5%0ATides&published=2020-01-02&asin=b0test0099&region=uk&monitored=on&profile=2&do=save",
    )
    .await;
    assert!(
        page.contains("Saved.") && page.contains("New Title"),
        "{page}"
    );
    let (_, body) = open(&router, "/api/v1/library/1").await;
    let book: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(book["authors"], json!(["Ada Lowell", "Ben Cho"]));
    assert_eq!(book["seriesNumber"], "1.5");
    assert_eq!(book["seriesMemberships"][1]["seriesName"], "Tides");
    assert_eq!(book["asin"], "B0TEST0099");
    assert_eq!(book["identifiers"][0]["region"], "uk");
    assert_eq!(
        (&book["publishYear"], &book["qualityProfileId"]),
        (&json!("2020"), &json!(2))
    );
    assert_eq!(book["description"], "<p>The first <b>harbor</b> book.</p>");

    press(&router, "/audiobooks/1", "do=monitor").await;
    let (_, body) = open(&router, "/api/v1/library/1").await;
    assert!(body.contains("\"monitored\":false"));
    let (_, page) = press(
        &router,
        "/audiobooks",
        "id=2&id=3&monitored=no&profile=4&do=change&back=%2Faudiobooks",
    )
    .await;
    assert!(page.contains("2 books changed."));

    // A folder that was moved by hand: the paths follow, and then the files are removed with the book.
    press(
        &router,
        "/settings/folders/1",
        &format!(
            "name=Books&path={}&do=save",
            urlencoding::encode(books.to_str().unwrap())
        ),
    )
    .await;
    let paths: Vec<String> =
        sqlx::query_scalar("SELECT Path FROM AudiobookFiles WHERE AudiobookId = 1")
            .fetch_all(&database)
            .await
            .unwrap();
    assert_eq!(paths.len(), 2);
    for path in &paths {
        assert!(path.starts_with(folder.to_str().unwrap()), "{path}");
        std::fs::write(path, "sound").unwrap();
    }
    std::fs::write(folder.join("cover.jpg"), "picture").unwrap();
    let (_, page) = press(&router, "/audiobooks/1/remove", "files=on").await;
    assert!(page.contains("with 2 files"), "{page}");
    assert!(
        folder.join("cover.jpg").exists(),
        "Only the files of the book are removed"
    );
    assert_eq!(
        open(&router, "/api/v1/library/1").await.0,
        StatusCode::NOT_FOUND
    );
    let event: String =
        sqlx::query_scalar("SELECT EventType FROM History ORDER BY Id DESC LIMIT 1")
            .fetch_one(&database)
            .await
            .unwrap();
    assert_eq!(event, "Deleted");

    // A book whose files are somewhere else is left alone.
    sqlx::query("UPDATE Audiobooks SET BasePath = '/elsewhere/book' WHERE Id = 2")
        .execute(&database)
        .await
        .unwrap();
    let (_, page) = press(&router, "/audiobooks/2/remove", "files=on&folder=on").await;
    assert!(
        page.contains("is not in one of your library folders"),
        "{page}"
    );
    assert_eq!(open(&router, "/api/v1/library/2").await.0, StatusCode::OK);
}

fn form(address: &str, body: &str) -> Request<Body> {
    request("POST", address)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::ORIGIN, "http://localhost:4546")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

#[tokio::test]
async fn signs_in_and_out() {
    let home = Home::new();
    let router = home
        .router(json!({ "AuthenticationRequired": "true", "ApiKey": "the key" }))
        .await;

    // Nobody sees anything yet.
    assert_eq!(
        open(&router, "/api/v1/library").await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, headers, _) = send(
        &router,
        request("GET", "/audiobooks/3").body(Body::empty()).unwrap(),
    )
    .await;
    assert!(status.is_redirection());
    assert_eq!(
        headers[header::LOCATION],
        "/login?returnTo=%2Faudiobooks%2F3"
    );
    assert_eq!(open(&router, "/login").await.0, StatusCode::OK);

    let (_, headers, body) = send(&router, form("/login", "username=Admin&password=wrong")).await;
    assert!(!headers.contains_key(header::SET_COOKIE));
    assert!(body.contains("role=\"alert\""));

    let (status, headers, _) = send(
        &router,
        form(
            "/login",
            "username=Admin&password=correct+horse&returnTo=%2Fhistory",
        ),
    )
    .await;
    assert!(status.is_redirection());
    assert_eq!(headers[header::LOCATION], "/history");
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite"));
    let cookie = cookie.split(';').next().unwrap().to_owned();

    let signed_in = |address: &str| {
        request("GET", address)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&router, signed_in("/api/v1/library")).await.0,
        StatusCode::OK
    );
    let (_, _, body) = send(&router, signed_in("/api/v1/account/me")).await;
    assert!(body.contains("\"authenticated\":true"), "{body}");

    // Another site cannot sign this person out.
    let mut other = form("/logout", "");
    other
        .headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    other
        .headers_mut()
        .insert(header::ORIGIN, "http://elsewhere.example".parse().unwrap());
    assert_eq!(send(&router, other).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        send(&router, signed_in("/api/v1/library")).await.0,
        StatusCode::OK
    );

    let mut out = form("/logout", "");
    out.headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    assert!(send(&router, out).await.0.is_redirection());
    assert_eq!(
        send(&router, signed_in("/api/v1/library")).await.0,
        StatusCode::UNAUTHORIZED
    );

    // Other apps use the key.
    let with_key = |key: &str| {
        request("GET", "/api/v1/library")
            .header("X-Api-Key", key)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(send(&router, with_key("the key")).await.0, StatusCode::OK);
    assert_eq!(
        send(&router, with_key("a key")).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[test]
fn reads_secrets_of_the_c_sharp_version() {
    use crate::secrets::{Purpose, Secrets};
    let secrets = Secrets::new(Path::new(RECORDED).join("secret").join("keys"));
    let hidden =
        std::fs::read_to_string(Path::new(RECORDED).join("secret").join("hidden.txt")).unwrap();
    assert_eq!(
        secrets.show(&hidden, Purpose::Kept).unwrap(),
        "a made-up key"
    );
    let own = secrets.hide("another", Purpose::Kept).unwrap();
    assert_eq!(secrets.show(&own, Purpose::Kept).unwrap(), "another");
    let mut broken = own.into_bytes();
    let last = broken.len() - 5;
    broken[last] = if broken[last] == b'A' { b'B' } else { b'A' };
    assert!(
        secrets
            .show(&String::from_utf8(broken).unwrap(), Purpose::Kept)
            .is_err()
    );
}

#[tokio::test]
async fn shows_a_cover() {
    let home = Home::new();
    let folder = home
        .0
        .join("config")
        .join("cache")
        .join("images")
        .join("library");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("B0TEST0001.jpg"), "a picture").unwrap();
    let router = home.router(json!({})).await;
    let (_, headers, body) = send(
        &router,
        request("GET", "/api/v1/images/B0TEST0001")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(
        (
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            body.as_str()
        ),
        ("image/jpeg", "a picture")
    );
    let (_, headers, _) = send(
        &router,
        request("GET", "/api/v1/images/B0TEST9999")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(headers[header::CONTENT_TYPE], "image/svg+xml");
    let (status, _) = open(&router, "/api/v1/images/..%2F..%2Fconfig").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn starts_with_a_new_library() {
    let root = std::env::temp_dir().join(format!("listenarr-new-{:x}", rand::random::<u64>()));
    let options = |words: &[&str]| {
        let mut all = vec!["--data".to_owned(), root.to_string_lossy().into_owned()];
        all.extend(words.iter().map(|word| (*word).to_owned()));
        crate::config::Options::from_args(all.into_iter()).unwrap()
    };
    assert!(Config::load(&options(&[])).is_err());
    crate::fresh::start(&options(&["--new"])).await.unwrap();
    // Never over one that is there.
    assert!(crate::fresh::start(&options(&["--new"])).await.is_err());
    let config = Config::load(&options(&[])).unwrap();
    assert!(config.api_key().is_some() && config.listen_on().is_loopback());
    let db = db::open(&config.database()).await.unwrap();
    crate::fresh::fill(&db).await.unwrap();
    let app = Arc::new(App::new(config, db, false));
    let router = routes::router(app.clone());
    for address in [
        "/audiobooks",
        "/wanted",
        "/history",
        "/activity",
        "/add-new",
        "/calendar",
        "/system",
        "/library-import",
        "/settings/folders",
        "/settings/general",
        "/settings/abook",
        "/api/v1/configuration/settings",
    ] {
        let (status, body) = open(&router, address).await;
        assert_eq!(status, StatusCode::OK, "{address}: {body}");
    }
    let (_, profiles) = open(&router, "/api/v1/qualityprofile").await;
    assert!(profiles.contains("\"isDefault\":true"), "{profiles}");
    // The library from before is kept once.
    crate::fresh::keep_copy(&app).await.unwrap();
    let copy = app
        .config
        .database()
        .with_file_name("listenarr.before-rust.db");
    let made = std::fs::metadata(&copy).unwrap().modified().unwrap();
    crate::fresh::keep_copy(&app).await.unwrap();
    assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), made);
    db::open(&copy).await.unwrap().close().await;
    app.db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
