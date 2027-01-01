//! Whole ways through the program, with the pretend world of `world.rs`.

use std::path::{Path, PathBuf};

use axum::{
    Router,
    body::Body,
    http::{StatusCode, header},
};
use serde_json::{Value, json};

use super::{
    Home, open, request, send,
    world::{self, Offer, World, mp3},
};
use crate::{
    Shared, abook,
    catalog::{follow, shelf::Kind},
    downloads::{cleanup, monitor, queue},
    import::{self, recycle},
    organize, routes, scan,
    search::automatic::{self, Outcome},
    watched::{self, Which},
};

struct Place {
    home: Home,
    world: World,
    app: Shared,
    router: Router,
    library: PathBuf,
}

async fn ask(router: &Router, method: &str, address: &str, body: Value) -> (StatusCode, Value) {
    let request = request(method, address)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, _, body) = send(router, request).await;
    (
        status,
        serde_json::from_str(&body).unwrap_or(Value::String(body)),
    )
}

impl Place {
    async fn new() -> Self {
        let home = Home::new();
        let world = world::start().await;
        let base = world.base.clone();
        let app = home
            .app(json!({}), |app| {
                app.catalog.audible = Some(format!("{base}/shop"));
                app.catalog.audnexus = Some(format!("{base}/nexus"));
                app.abook.is_hurried = true;
                app.watches.is_hurried = true;
                app.abook.sites = abook::Sites {
                    abook: format!("{base}/abook"),
                    nzb_index: format!("{base}/index"),
                    binsearch: format!("{base}/binsearch"),
                    nzbking: format!("{base}/king"),
                    nzbking_feed: format!("{base}/king"),
                };
            })
            .await;
        // The books of the recorded library are in the way here.
        for table in [
            "AudiobookFiles",
            "Audiobooks",
            "Downloads",
            "History",
            "Indexers",
            "DownloadClientConfigurations",
            "RootFolders",
            "BlockedReleases",
        ] {
            sqlx::query(&format!("DELETE FROM {table}"))
                .execute(&app.db)
                .await
                .unwrap();
        }
        let library = home.0.join("library");
        std::fs::create_dir_all(&library).unwrap();
        let place = Self {
            router: routes::router(app.clone()),
            home,
            world,
            app,
            library,
        };
        place
            .ok(
                "POST",
                "/api/v1/rootfolders",
                json!({ "name": "Books", "path": place.library, "isDefault": true }),
            )
            .await;
        place.settings(json!({ "folderNamingPattern": "{Author}/{Title}", "fileNamingPattern": "{Title}", "multiFileNamingPattern": "{Title} {ChapterNumber:00}", "failedDownloadAutoSearch": true })).await;
        place
    }

    async fn ok(&self, method: &str, address: &str, body: Value) -> Value {
        let (status, answer) = ask(&self.router, method, address, body).await;
        assert!(status.is_success(), "{method} {address}: {status} {answer}");
        answer
    }

    async fn settings(&self, changes: Value) {
        let mut settings = self
            .ok("GET", "/api/v1/configuration/settings", json!(null))
            .await;
        for (name, value) in changes.as_object().unwrap() {
            settings[name] = value.clone();
        }
        self.ok("POST", "/api/v1/configuration/settings", settings)
            .await;
    }

    async fn sab(&self, afterwards: &str) {
        let client = json!({ "name": "SAB", "type": "sabnzbd", "host": "127.0.0.1", "port": self.world.port(), "removeCompletedDownloads": afterwards,
            "settings": { "apiKey": "sabkey", "urlBase": "/sab", "category": "audiobooks" } });
        self.ok("POST", "/api/v1/download-clients", client).await;
        self.ok("POST", "/api/v1/indexers", json!({ "name": "News", "type": "Usenet", "implementation": "Newznab", "url": format!("{}/usenet", self.world.base), "apiKey": "secret" })).await;
    }

    async fn qbit(&self, afterwards: &str) {
        let client = json!({ "name": "qBit", "type": "qbittorrent", "host": "127.0.0.1", "port": self.world.port(), "removeCompletedDownloads": afterwards,
            "settings": { "urlBase": "/qbit", "category": "audiobooks" } });
        self.ok("POST", "/api/v1/download-clients", client).await;
        self.ok("POST", "/api/v1/indexers", json!({ "name": "Trackers", "type": "Torrent", "implementation": "Torznab", "url": format!("{}/torrents", self.world.base), "apiKey": "secret" })).await;
    }

    async fn book(&self, asin: &str) -> i64 {
        let found = self
            .ok("GET", &format!("/api/v1/metadata/{asin}"), json!(null))
            .await;
        let book = &found["metadata"];
        let names = |name: &str| {
            book[name]
                .as_array()
                .unwrap()
                .iter()
                .map(|person| person["name"].clone())
                .collect::<Vec<_>>()
        };
        let series = book["series"].as_array().into_iter().flatten().map(|series| json!({ "seriesName": series["name"], "seriesNumber": series["position"], "seriesAsin": series["asin"] })).collect::<Vec<_>>();
        let metadata = json!({ "asin": asin, "title": book["title"], "authors": names("authors"), "narrators": names("narrators"), "seriesMemberships": series,
            "runtime": book["lengthMinutes"], "language": book["language"], "region": "us" });
        let added = self
            .ok(
                "POST",
                "/api/v1/library/add",
                json!({ "metadata": metadata, "monitored": true }),
            )
            .await;
        added["audiobook"]["id"].as_i64().unwrap()
    }

    fn offer(&self, title: &str, mb: i64) {
        self.world.things().usenet.push(Offer {
            title: title.into(),
            size: mb << 20,
            seeders: 0,
        });
    }

    /// The program is done with a download, which has these files.
    fn finish(&self, place: usize, files: &[(&str, u32)]) -> PathBuf {
        let mut things = self.world.things();
        let job = &mut things.sab[place];
        let folder = self.home.0.join("done").join(&job.title);
        for (name, kbps) in files {
            mp3(
                &folder.join(name),
                *kbps,
                60 / u32::try_from(files.len()).unwrap(),
            );
        }
        std::fs::write(folder.join("info.nfo"), "nothing").unwrap();
        job.state = "Completed".into();
        job.content = folder.to_string_lossy().into_owned();
        folder
    }

    async fn turn(&self) {
        self.app.monitor.hurry();
        monitor::run(&self.app).await.unwrap();
        import::run(&self.app).await.unwrap();
    }

    async fn files(&self, book: i64) -> Vec<(String, i64)> {
        sqlx::query_as(
            "SELECT Path, Bitrate FROM AudiobookFiles WHERE AudiobookId = ? ORDER BY Path",
        )
        .bind(book)
        .fetch_all(&self.app.db)
        .await
        .unwrap()
    }

    async fn statuses(&self) -> Vec<(i64, Option<String>)> {
        sqlx::query_as("SELECT Status, ErrorMessage FROM Downloads ORDER BY StartedAt")
            .fetch_all(&self.app.db)
            .await
            .unwrap()
    }

    async fn events(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT EventType FROM History ORDER BY Id")
            .fetch_all(&self.app.db)
            .await
            .unwrap()
    }

    async fn search(&self, book: i64) -> Outcome {
        automatic::now(&self.app, book).await.unwrap()
    }
}

#[tokio::test]
async fn finds_and_adds_books() {
    let place = Place::new().await;
    let found = place
        .ok(
            "GET",
            "/api/v1/search/audible?query=lamp%20keeper",
            json!(null),
        )
        .await;
    assert_eq!(found["results"][0]["asin"], "B0LAMP0001");
    assert_eq!(
        found["results"][0]["link"],
        "https://www.audible.com/pd/B0LAMP0001"
    );
    let id = place.book("B0LAMP0001").await;
    let book = place
        .ok("GET", "/api/v1/library/by-asin/b0lamp0001", json!(null))
        .await;
    assert_eq!(
        (book["id"].as_i64(), &book["series"], &book["seriesNumber"]),
        (Some(id), &json!("Lamps of Orrin"), &json!("1"))
    );
    assert_eq!(
        Path::new(book["basePath"].as_str().unwrap()),
        place.library.join("Jo Inkwell").join("The Lamp Keeper")
    );
    // It is only added once.
    let again = json!({ "metadata": { "title": "Something else", "asin": "B0LAMP0001" } });
    let (status, answer) = ask(&place.router, "POST", "/api/v1/library/add", again).await;
    assert_eq!(
        (status, answer["audiobook"]["id"].as_i64()),
        (StatusCode::CONFLICT, Some(id))
    );
    let (status, _) = ask(
        &place.router,
        "GET",
        "/api/v1/metadata/B0NOTHING1",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The pages
    let (status, page) = open(&place.router, "/add-new?search=lamp").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains("In your library") && page.contains("/add-new/B0LAMP0002?region=us"),
        "{page}"
    );
    let (_, page) = open(&place.router, "/add-new/B0LAMP0002?region=us").await;
    assert!(page.contains("The Lamp Thief") && page.contains("Add it"));

    // Details that were changed come back.
    place
        .ok(
            "PUT",
            &format!("/api/v1/library/{id}"),
            json!({ "title": "Wrong", "description": "" }),
        )
        .await;
    place
        .ok(
            "POST",
            &format!("/api/v1/library/{id}/rescan-metadata"),
            json!({}),
        )
        .await;
    let book = place
        .ok("GET", &format!("/api/v1/library/{id}"), json!(null))
        .await;
    assert_eq!(book["title"], "The Lamp Keeper");
    assert!(book["description"].as_str().unwrap().contains("lamp"));

    // Following the series adds the two that are missing, and only once.
    let answer = place
        .ok(
            "POST",
            "/api/v1/series/monitoring",
            json!({ "name": "Lamps of Orrin" }),
        )
        .await;
    assert_eq!(
        (
            &answer["addedCount"],
            &answer["existingCount"],
            &answer["failedCount"]
        ),
        (&json!(2), &json!(1), &json!(0)),
        "{answer}"
    );
    let status = place
        .ok(
            "GET",
            "/api/v1/series/monitoring/status?name=lamps%20of%20orrin",
            json!(null),
        )
        .await;
    assert_eq!(status["isMonitored"], true);
    let followed = follow::find(&place.app, Kind::Series, "Lamps of Orrin", None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(follow::sync(&place.app, &followed).await.unwrap().added, 0);
    let author = place
        .ok(
            "GET",
            "/api/v1/metadata/author/books?name=Jo%20Inkwell",
            json!(null),
        )
        .await;
    assert_eq!(
        (
            author["totalBooks"].as_i64(),
            &author["author"]["description"]
        ),
        (Some(3), &json!("Writes about lamps."))
    );
    let (status, page) = open(
        &place.router,
        "/collection?kind=series&name=Lamps%20of%20Orrin",
    )
    .await;
    assert!(
        status == StatusCode::OK && page.contains("You follow this series"),
        "{page}"
    );

    // A list, where one book is unknown.
    let options = crate::catalog::add::Request::default();
    crate::catalog::booklist::start(&place.app, "Title,Author\nA Quiet Harbour,Mara Tide\nNo Such Book,Nobody Known\nThe Lamp Keeper,Jo Inkwell", options, "us".into()).unwrap();
    for _ in 0..100 {
        if !place.app.lists.now().is_running {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let states: Vec<String> = place
        .app
        .lists
        .now()
        .lines
        .iter()
        .map(|(_, state)| format!("{state:?}"))
        .collect();
    assert!(
        states[0].starts_with("Added")
            && states[1].starts_with("Unsure")
            && states[2].starts_with("Known"),
        "{states:?}"
    );
}

#[tokio::test]
async fn downloads_imports_and_upgrades() {
    let place = Place::new().await;
    place.sab("remove_and_delete").await;
    place.offer("Jo Inkwell - The Lamp Thief (128kbps MP3)", 300);
    place.offer("Jo Inkwell - The Lamp Keeper (2024) [MP3 64kbps]", 300);
    let book = place.book("B0LAMP0001").await;
    let title = match place.search(book).await {
        Outcome::Sent { title } => title,
        Outcome::Nothing(why) => panic!(
            "{why} {}",
            place
                .ok(
                    "GET",
                    &format!("/api/v1/library/{book}/releases"),
                    json!(null)
                )
                .await
        ),
    };
    assert_eq!(title, "Jo Inkwell - The Lamp Keeper (2024) [MP3 64kbps]");
    assert!(place.world.things().sab[0].parcel.contains("<nzb"));
    // A book that is being downloaded is not searched again.
    assert!(matches!(place.search(book).await, Outcome::Nothing(_)));
    place.turn().await;
    let lines = queue::lines(&place.app).await.unwrap();
    assert_eq!((lines[0].status, lines[0].progress), ("downloading", 60.0));
    let (_, page) = open(&place.router, "/activity").await;
    assert!(page.contains("Downloading") && page.contains("The Lamp Keeper"));

    let source = place.finish(
        0,
        &[("part 1.mp3", 64), ("part 2.mp3", 64), ("part 10.mp3", 64)],
    );
    place.turn().await;
    let folder = place.library.join("Jo Inkwell").join("The Lamp Keeper");
    let files = place.files(book).await;
    let names: Vec<&str> = files
        .iter()
        .map(|(path, _)| Path::new(path).file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "The Lamp Keeper 01.mp3",
            "The Lamp Keeper 02.mp3",
            "The Lamp Keeper 10.mp3"
        ],
        "{:?}",
        place.statuses().await
    );
    assert!(
        files
            .iter()
            .all(|(path, bitrate)| *bitrate == 64_000 && Path::new(path).is_file())
    );
    assert!(source.exists());
    cleanup::run(&place.app).await.unwrap();
    assert!(
        !source.exists()
            && place.world.things().sab.is_empty()
            && place.statuses().await.is_empty()
    );

    // A better copy takes its place. One that is no better does not.
    assert!(matches!(place.search(book).await, Outcome::Nothing(_)));
    let bin = place.home.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    place
        .ok(
            "PUT",
            "/api/v1/upgrades/settings",
            json!({ "recycleBinPaths": [bin], "recycleBinCleanupDays": 7 }),
        )
        .await;
    place.offer("Jo Inkwell - The Lamp Keeper [128 kbps MP3]", 900);
    let Outcome::Sent { .. } = place.search(book).await else {
        panic!("the better copy was not sent")
    };
    place.finish(0, &[("The Lamp Keeper.mp3", 128)]);
    place.turn().await;
    let files = place.files(book).await;
    assert_eq!(
        (files.len(), files[0].1),
        (1, 128_000),
        "{:?}",
        place.statuses().await
    );
    assert_eq!(Path::new(&files[0].0), folder.join("The Lamp Keeper.mp3"));
    let left = |folder: &Path| import::walk(folder).unwrap().len();
    assert_eq!(left(&folder), 5, "the old copy waits beside the new one");
    recycle::run(&place.app).await.unwrap();
    assert_eq!((left(&folder), left(&bin)), (2, 4));
    recycle::run(&place.app).await.unwrap();
    assert_eq!(left(&bin), 4);
    let events = place.events().await;
    for event in [
        "Added",
        "Grabbed",
        "DownloadCompleted",
        "ImportStarted",
        "Imported",
        "ReleaseUpgraded",
        "CleanupSucceeded",
    ] {
        assert!(
            events.iter().any(|known| known == event),
            "{event} is not in {events:?}"
        );
    }
    let (status, _) = open(&place.router, "/history").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_failed_download_is_replaced_by_another() {
    let place = Place::new().await;
    place.sab("none").await;
    place.offer("Jo Inkwell - The Lamp Keeper [128 kbps MP3]", 900);
    place.offer("Jo Inkwell - The Lamp Keeper 64kbps MP3", 300);
    let book = place.book("B0LAMP0001").await;
    place.search(book).await;
    {
        let mut things = place.world.things();
        things.sab[0].state = "Failed".into();
        things.sab[0].reason = "Too many missing articles".into();
    }
    place.turn().await;
    for _ in 0..100 {
        if place.world.asked("mode=addfile") == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        place
            .world
            .things()
            .sab
            .iter()
            .map(|job| job.title.as_str())
            .collect::<Vec<_>>(),
        ["Jo Inkwell - The Lamp Keeper 64kbps MP3"]
    );
    let blocked = place
        .ok(
            "GET",
            &format!("/api/v1/blocklist/audiobook/{book}"),
            json!(null),
        )
        .await;
    assert_eq!(blocked.as_array().unwrap().len(), 1, "{blocked}");

    // The files are another book's: nothing is imported, and a person decides.
    let folder = place.home.0.join("empty");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("readme.txt"), "no sound").unwrap();
    {
        let mut things = place.world.things();
        things.sab[0].state = "Completed".into();
        things.sab[0].content = folder.to_string_lossy().into_owned();
    }
    place.turn().await;
    let lines = queue::lines(&place.app).await.unwrap();
    assert_eq!(lines[0].status, "importblocked");
    assert!(
        lines[0]
            .error_message
            .as_deref()
            .unwrap()
            .contains("no audiobook"),
        "{lines:?}"
    );
    let (_, page) = open(&place.router, &format!("/activity/{}", lines[0].id)).await;
    assert!(page.contains("Import again") && page.contains("Remove"));
    place
        .ok(
            "DELETE",
            &format!("/api/v1/download/queue/{}?block=true", lines[0].id),
            json!(null),
        )
        .await;
    // Only the one that failed is still known.
    assert_eq!(
        place
            .statuses()
            .await
            .iter()
            .map(|(status, _)| *status)
            .collect::<Vec<_>>(),
        [4]
    );
    assert!(place.world.things().sab.is_empty());
}

#[tokio::test]
async fn torrents_are_linked_and_shared_until_it_is_enough() {
    let place = Place::new().await;
    place.qbit("remove_and_delete").await;
    place.world.things().torrents.push(Offer {
        title: "Mara Tide - A Quiet Harbour [MP3 128kbps]".into(),
        size: 300 << 20,
        seeders: 9,
    });
    place
        .settings(json!({ "completedFileAction": "hardlink/copy" }))
        .await;
    let book = place.book("B0OTHER001").await;
    let Outcome::Sent { .. } = place.search(book).await else {
        panic!("nothing was sent")
    };
    // The torrent goes on as the site made it.
    assert!(
        place.world.things().qbit[0]
            .parcel
            .contains("http://t.example/a/b/c/4")
    );
    let folder = place.home.0.join("torrents").join("A Quiet Harbour");
    mp3(&folder.join("harbour.mp3"), 128, 60);
    std::fs::write(folder.join("cover.jpg"), "picture").unwrap();
    {
        let mut things = place.world.things();
        things.qbit[0].content = folder.to_string_lossy().into_owned();
        things.qbit[0].state = "uploading".into();
        things.qbit[0].ratio = 0.3;
    }
    place.turn().await;
    let files = place.files(book).await;
    assert_eq!(files.len(), 1, "{:?}", place.statuses().await);
    let library = Path::new(&files[0].0).parent().unwrap();
    assert!(library.join("cover.jpg").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            std::fs::metadata(&files[0].0).unwrap().ino(),
            std::fs::metadata(folder.join("harbour.mp3")).unwrap().ino()
        );
    }
    cleanup::run(&place.app).await.unwrap();
    assert!(place.world.things().qbit.is_empty() && Path::new(&files[0].0).is_file());
}

#[tokio::test]
async fn looks_books_up_on_abook_link() {
    let place = Place::new().await;
    place.sab("none").await;
    place.ok("POST", "/api/v1/indexers", json!({ "name": "abook.link", "type": "Usenet", "implementation": "AbookLink", "url": "https://abook.link", "apiKey": "abookkey" })).await;
    let book = place.book("B0LAMP0001").await;
    let entry = |id: i64, words: &str| {
        json!({ "id": id, "subject": "The Lamp Keeper by Jo Inkwell", "words": words, "book": { "title": "The Lamp Keeper", "author": "Jo Inkwell", "format": "MP3" },
        "details": { "format": "MP3", "sizeBytes": 300i64 << 20, "duration": "10:00:00" } })
    };
    place.world.things().abook = vec![entry(7, "abook.link - Words 42")];
    place.world.things().posts.insert(
        "Words 42".into(),
        crate::abook::nzb::tests::nzb("Words 42", 100, 300),
    );
    // The other indexers come first, and abook.link is not among them.
    assert!(matches!(place.search(book).await, Outcome::Nothing(_)));
    assert_eq!(place.world.asked("/abook/"), 0);
    let look = || async {
        place.app.abook.schedule.ask_now();
        abook::lookup::run(&place.app).await.unwrap();
    };
    look().await;
    {
        let things = place.world.things();
        assert_eq!(
            things.sab.len(),
            1,
            "{:?}",
            place.app.abook.schedule.latest()
        );
        assert!(
            things.sab[0].parcel.contains("open sesame"),
            "the password is in the list of files"
        );
    }
    let usage = place.app.abook.budget.usage(crate::dates::Moment::now());
    assert_eq!((usage.unlocks_today, usage.books_looked_up), (1, 1));
    let asked = place.world.asked("/abook/");
    look().await;
    assert_eq!(
        place.world.asked("/abook/"),
        asked,
        "a book is looked up once in 30 days"
    );
    let (_, page) = open(&place.router, "/settings/abook").await;
    assert!(
        page.contains("1 of") && !page.contains("abookkey"),
        "{page}"
    );

    // The next one is nowhere on the open sites, but NZBKing has it.
    sqlx::query("DELETE FROM Downloads")
        .execute(&place.app.db)
        .await
        .unwrap();
    place
        .app
        .abook
        .nzbking
        .save(&crate::abook::nzbking::Account {
            feed_key: Some("feedkey".into()),
            user_name: Some("reader".into()),
            password: Some("hunter2".into()),
        });
    place.world.things().posts.clear();
    let next = place.book("B0LAMP0002").await;
    place.world.things().abook = vec![
        json!({ "id": 8, "subject": "The Lamp Thief by Jo Inkwell", "words": "Gone 43", "book": { "title": "The Lamp Thief", "author": "Jo Inkwell" }, "details": { "format": "MP3", "sizeBytes": 300i64 << 20, "duration": "10:00:00" } }),
    ];
    place.search(next).await;
    look().await;
    let missing = place.app.abook.not_found.current();
    assert_eq!(missing.len(), 1, "{:?}", place.app.abook.schedule.latest());
    assert_eq!(
        (
            missing[0].search_string.as_str(),
            missing[0].password.as_deref()
        ),
        ("Gone 43", Some("open sesame"))
    );
    assert_eq!(place.world.asked("/king/rss/search/"), 1);
    let kept =
        std::fs::read_to_string(place.home.0.join("config").join("abook-link-not-found.dat"))
            .unwrap();
    assert!(
        !kept.contains("sesame") && !kept.contains("Gone"),
        "it is kept in secret"
    );
    let blocked = place
        .ok(
            "GET",
            &format!("/api/v1/blocklist/audiobook/{next}"),
            json!(null),
        )
        .await;
    assert_eq!(blocked.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn stops_when_abook_link_asks_for_it() {
    let place = Place::new().await;
    place.sab("none").await;
    place.ok("POST", "/api/v1/indexers", json!({ "name": "abook.link", "type": "Usenet", "implementation": "AbookLink", "url": "https://abook.link", "apiKey": "abookkey" })).await;
    place.world.things().abook_trouble =
        Some((429, json!({ "error": { "code": "rate_limited" } })));
    let book = place.book("B0LAMP0003").await;
    place.search(book).await;
    for _ in 0..3 {
        place.app.abook.schedule.ask_now();
        abook::lookup::run(&place.app).await.unwrap();
    }
    assert_eq!(place.world.asked("/abook/"), 1);
    let usage = place.app.abook.budget.usage(crate::dates::Moment::now());
    assert!(
        usage.paused_until.is_some(),
        "{usage:?} {:?}",
        place.app.abook.schedule.latest()
    );
    // A search by hand does not get around the pause either.
    place
        .ok(
            "GET",
            &format!("/api/v1/library/{book}/releases"),
            json!(null),
        )
        .await;
    assert_eq!(place.world.asked("/abook/"), 1);
}

#[tokio::test]
async fn takes_books_from_the_watched_folders() {
    let place = Place::new().await;
    let (failed, dropped) = (place.home.0.join("by hand"), place.home.0.join("drop"));
    std::fs::create_dir_all(&failed).unwrap();
    std::fs::create_dir_all(&dropped).unwrap();
    place
        .ok("PUT", "/api/v1/upgrades/settings", json!({ "watchedFolder": failed, "deleteImportedFromWatchedFolder": true, "autoImportFolder": dropped, "deleteImportedFromAutoImportFolder": true }))
        .await;
    let missing = place.book("B0LAMP0001").await;
    // One that is missing, one that is not wanted, and two that can be anything.
    mp3(
        &failed
            .join("Jo Inkwell - The Lamp Keeper (2024)")
            .join("book.mp3"),
        64,
        60,
    );
    std::fs::write(
        failed
            .join("Jo Inkwell - The Lamp Keeper (2024)")
            .join("info.nfo"),
        "x",
    )
    .unwrap();
    mp3(
        &failed.join("Mara Tide - A Quiet Harbour").join("book.mp3"),
        64,
        60,
    );
    mp3(
        &dropped
            .join("Mara Tide")
            .join("A Quiet Harbour")
            .join("CD1")
            .join("01.mp3"),
        64,
        30,
    );
    mp3(
        &dropped
            .join("Mara Tide")
            .join("A Quiet Harbour")
            .join("CD2")
            .join("01.mp3"),
        64,
        30,
    );
    mp3(&dropped.join("Something nobody knows.mp3"), 64, 60);
    let turn = || async {
        watched::run(&place.app, Which::Failed).await.unwrap();
        watched::run(&place.app, Which::Drop).await.unwrap();
        import::run(&place.app).await.unwrap();
    };
    turn().await;
    assert_eq!(
        place.files(missing).await.len(),
        1,
        "{:?}",
        place.app.watches.report(Which::Failed)
    );
    let report = place.app.watches.report(Which::Drop);
    let harbour = place
        .ok("GET", "/api/v1/library/by-asin/B0OTHER001", json!(null))
        .await;
    assert_eq!(harbour["monitored"], false, "{report:?}");
    let files = place.files(harbour["id"].as_i64().unwrap()).await;
    assert_eq!(files.len(), 2);
    turn().await;
    let left: Vec<PathBuf> = [&failed, &dropped]
        .into_iter()
        .flat_map(|folder| import::walk(folder).unwrap())
        .collect();
    assert_eq!(
        left,
        [
            failed.join("Mara Tide - A Quiet Harbour").join("book.mp3"),
            dropped.join("Something nobody knows.mp3")
        ]
    );
    assert!(!dropped.join("Mara Tide").exists());

    // Somebody says which book the last one is.
    let report = place.app.watches.report(Which::Drop);
    let line = report
        .items
        .iter()
        .find(|item| item.choose_id.is_some())
        .unwrap();
    let (_, page) = open(&place.router, "/library-import").await;
    assert!(page.contains("Choose the book"), "{page}");
    let id = line.choose_id.clone().unwrap();
    let (_, page) = open(
        &place.router,
        &format!("/library-import/choose/{id}?search=lamp+thief"),
    )
    .await;
    assert!(page.contains("This one"), "{page}");
    let body = Body::from("asin=B0LAMP0002&region=us");
    let chosen = request("POST", &format!("/library-import/choose/{id}"))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
        .unwrap();
    assert_eq!(send(&place.router, chosen).await.0, StatusCode::SEE_OTHER);
    turn().await;
    let thief = place
        .ok("GET", "/api/v1/library/by-asin/B0LAMP0002", json!(null))
        .await;
    assert_eq!(
        place.files(thief["id"].as_i64().unwrap()).await.len(),
        1,
        "{:?}",
        place.app.watches.report(Which::Drop)
    );
}

#[tokio::test]
async fn organizes_scans_and_takes_in() {
    let place = Place::new().await;
    let other = place.home.0.join("second library");
    std::fs::create_dir_all(&other).unwrap();
    place
        .ok(
            "POST",
            "/api/v1/rootfolders",
            json!({ "name": "Second", "path": other }),
        )
        .await;
    let strange = place
        .library
        .join("old stuff")
        .join("Jo Inkwell - The Lamp Keeper");
    mp3(&strange.join("z2.mp3"), 64, 30);
    mp3(&strange.join("z1.mp3"), 64, 30);
    std::fs::write(strange.join("cover.jpg"), "picture").unwrap();
    scan::run(&place.app).await.unwrap();
    let report = place.app.scans.report();
    assert_eq!(report.strays.len(), 1);
    scan::take_in_all(&place.app);
    for _ in 0..100 {
        if place.app.scans.report().strays.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let book = place
        .ok("GET", "/api/v1/library/by-asin/B0LAMP0001", json!(null))
        .await;
    let id = book["id"].as_i64().unwrap();
    assert_eq!(Path::new(book["basePath"].as_str().unwrap()), strange);
    assert_eq!(
        place.files(id).await.len(),
        2,
        "{:?}",
        place.app.scans.report()
    );

    // The names and the folder of the settings
    let (_, page) = open(&place.router, &format!("/audiobooks/{id}/organize")).await;
    assert!(
        page.contains("The Lamp Keeper 01.mp3") && page.contains("cover.jpg"),
        "{page}"
    );
    assert_eq!(organize::organize(&place.app, id, None).await.unwrap(), 3);
    let folder = place.library.join("Jo Inkwell").join("The Lamp Keeper");
    assert!(
        folder.join("cover.jpg").is_file()
            && folder.join("The Lamp Keeper 02.mp3").is_file()
            && !place.library.join("old stuff").exists()
    );
    assert_eq!(organize::organize(&place.app, id, None).await.unwrap(), 0);
    assert_eq!(
        organize::organize(&place.app, id, Some(&other))
            .await
            .unwrap(),
        3
    );
    let files = place.files(id).await;
    assert!(
        files
            .iter()
            .all(|(path, _)| Path::new(path).starts_with(&other) && Path::new(path).is_file()),
        "{files:?}"
    );
    assert!(!place.library.join("Jo Inkwell").exists());

    // A file more and a file less
    let folder = other.join("Jo Inkwell").join("The Lamp Keeper");
    std::fs::remove_file(folder.join("The Lamp Keeper 01.mp3")).unwrap();
    mp3(&folder.join("extra.mp3"), 128, 20);
    let scanned = scan::book(&place.app, id).await.unwrap();
    assert_eq!((scanned.added, scanned.gone), (1, 1));
    // A library folder that is away takes no book with it.
    std::fs::rename(&other, place.home.0.join("away")).unwrap();
    assert!(scan::book(&place.app, id).await.is_err());
    scan::run(&place.app).await.unwrap();
    assert!(place.app.scans.report().gone.is_empty());
    assert_eq!(place.files(id).await.len(), 2);
    let health = place.ok("GET", "/api/v1/system/health", json!(null)).await;
    assert!(health.to_string().contains("Second"), "{health}");
    std::fs::rename(place.home.0.join("away"), &other).unwrap();
}

#[tokio::test]
async fn an_interrupted_move_is_undone() {
    let place = Place::new().await;
    let id = place.book("B0LAMP0001").await;
    let folder = place.library.join("Jo Inkwell").join("The Lamp Keeper");
    // As it looks when the power went while the second file was moved.
    mp3(&folder.join("b.mp3"), 64, 10);
    let temporary = place.library.join("new").join(".listenarr-move-x-0.part");
    mp3(&temporary, 64, 10);
    let going = json!({ "book": id, "steps": [
        { "from": folder.join("a.mp3"), "temporary": temporary, "to": place.library.join("new").join("a.mp3"), "is_copied": false },
        { "from": folder.join("b.mp3"), "temporary": place.library.join("new").join("t.part"), "to": place.library.join("new").join("b.mp3"), "is_copied": false },
    ] });
    let moves = place.home.0.join("config").join("moves");
    std::fs::create_dir_all(&moves).unwrap();
    std::fs::write(moves.join("x.json"), going.to_string()).unwrap();
    organize::recover(&place.app).await.unwrap();
    assert!(
        folder.join("a.mp3").is_file() && folder.join("b.mp3").is_file() && !temporary.exists()
    );
    assert!(std::fs::read_dir(&moves).unwrap().next().is_none());
}

#[tokio::test]
async fn takes_indexers_from_prowlarr() {
    let place = Place::new().await;
    let url = format!("{}/prowlarr", place.world.base);
    let wish = |key: &str, tag: &str| json!({ "url": url, "apiKey": key, "tagFilter": tag });
    assert_eq!(
        ask(
            &place.router,
            "POST",
            "/api/v1/indexers/prowlarr/import",
            wish("wrong", "")
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let only = place
        .ok(
            "POST",
            "/api/v1/indexers/prowlarr/import",
            wish("prowlarr-key", "Books"),
        )
        .await;
    assert_eq!((&only["created"], &only["skipped"]), (&json!(1), &json!(2)));
    // The key is known now, and the one that is there already is not added again.
    let all = place
        .ok("POST", "/api/v1/indexers/prowlarr/import", json!({}))
        .await;
    assert_eq!((&all["created"], &all["skipped"]), (&json!(1), &json!(2)));
    let saved = place
        .ok("GET", "/api/v1/configuration/prowlarr-import", json!({}))
        .await;
    assert!(saved["hasApiKey"] == true && !saved.to_string().contains("prowlarr-key"));

    // And what Prowlarr sends by itself.
    let sent = json!({ "name": "Sent", "implementation": "Torznab", "fields": [
        { "name": "baseUrl", "value": format!("{url}/9/") }, { "name": "apiPath", "value": "/api" }, { "name": "apiKey", "value": "k" },
        { "name": "categories", "value": [3030] } ] });
    let made = place
        .ok("POST", "/api/v1/prowlarr/indexer", sent.clone())
        .await;
    assert_eq!(made["created"], 1);
    assert_eq!(
        place
            .ok("POST", "/api/v1/prowlarr/indexer", sent.clone())
            .await["skipped"],
        1
    );
    let id = made["indexers"][0]["id"].as_i64().unwrap();
    let mut changed = sent;
    changed["name"] = json!("Renamed");
    place
        .ok("PUT", &format!("/api/v1/prowlarr/indexer/{id}"), changed)
        .await;
    let shown = place
        .ok("GET", &format!("/api/v1/prowlarr/indexer/{id}"), json!({}))
        .await;
    assert_eq!(
        (shown["name"].as_str(), shown["baseUrl"].as_str()),
        (Some("Renamed"), Some(format!("{url}/9/api").as_str()))
    );
    place
        .ok(
            "DELETE",
            &format!("/api/v1/prowlarr/indexer/{id}"),
            json!({}),
        )
        .await;
    assert_eq!(
        place
            .ok("GET", "/api/v1/prowlarr/indexer", json!({}))
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn takes_files_by_hand() {
    let place = Place::new().await;
    let book = place.book("B0LAMP0001").await;
    let from = place.home.0.join("mine").join("lamp");
    mp3(&from.join("one.mp3"), 64, 30);
    mp3(&from.join("two.mp3"), 64, 30);
    let send_form = |from: &Path| {
        let body = format!(
            "from={}&how=copy",
            urlencoding::encode(&from.to_string_lossy())
        );
        let request = request("POST", &format!("/audiobooks/{book}/import"))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap();
        send(&place.router, request)
    };
    let (status, _, page) = send_form(&place.library).await;
    assert!(
        status == StatusCode::OK && page.contains("whole library folder"),
        "{status}"
    );
    assert_eq!(send_form(&from).await.0, StatusCode::SEE_OTHER);
    assert_eq!(place.files(book).await.len(), 2);
    assert!(from.join("one.mp3").is_file());
}
