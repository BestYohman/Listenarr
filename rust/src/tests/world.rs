//! Pretend shops, indexers and download programs, all on this computer and all with invented books.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path as Address, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{abook::nzb::tests::nzb, downloads::torrent::tests::torrent};

type Fields = Query<BTreeMap<String, String>>;

/// A release of an indexer.
#[derive(Clone)]
pub struct Offer {
    pub title: String,
    pub size: i64,
    pub seeders: i64,
}

/// A download in one of the programs.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: String,
    pub title: String,
    pub state: String,
    pub content: String,
    pub reason: String,
    pub ratio: f64,
    /// What was handed over, as text.
    pub parcel: String,
}

#[derive(Default)]
pub struct Things {
    pub usenet: Vec<Offer>,
    pub torrents: Vec<Offer>,
    pub sab: Vec<Job>,
    pub qbit: Vec<Job>,
    /// Every address that was asked for, without the keys.
    pub asked: Vec<String>,
    pub abook: Vec<Value>,
    pub abook_trouble: Option<(u16, Value)>,
    /// What the pages with files have, by the words that are searched.
    pub posts: BTreeMap<String, String>,
}

#[derive(Clone)]
pub struct World {
    pub base: String,
    things: Arc<Mutex<Things>>,
}

impl World {
    pub fn things(&self) -> std::sync::MutexGuard<'_, Things> {
        self.things.lock().unwrap()
    }

    pub fn asked(&self, part: &str) -> usize {
        self.things()
            .asked
            .iter()
            .filter(|address| address.contains(part))
            .count()
    }

    pub fn port(&self) -> u16 {
        self.base.rsplit(':').next().unwrap().parse().unwrap()
    }
}

/// An MP3 file with silence in it.
pub fn mp3(path: &Path, kbps: u32, seconds: u32) {
    let (step, length) = match kbps {
        64 => (0x50u8, 208),
        128 => (0x90, 417),
        other => panic!("no MP3 with {other} kbps"),
    };
    let mut frame = vec![0u8; length];
    frame[..4].copy_from_slice(&[0xFF, 0xFB, step, 0x64]);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, frame.repeat((seconds * 44_100 / 1152) as usize)).unwrap();
}

fn product(asin: &str, title: &str, author: &str, series: Option<(&str, &str)>) -> Value {
    json!({
        "asin": asin, "title": title, "authors": [{ "asin": "B0AUTHOR01", "name": author }], "narrators": [{ "name": "Rea Der" }],
        "publisher_name": "Made Up Books", "publisher_summary": "<p>About a <b>lamp</b>.</p>", "runtime_length_min": 1, "language": "english",
        "release_date": "2024-03-02", "content_type": "Product", "content_delivery_type": "SinglePartBook",
        "category_ladders": [{ "ladder": [{ "id": "1", "name": "Fantasy" }, { "id": "2", "name": "Lamps" }] }],
        "series": series.map(|(name, place)| json!([{ "asin": "B0SERIES01", "title": name, "sequence": place }])).unwrap_or_else(|| json!([])),
    })
}

/// Everything that the pretend Audible has.
pub fn shop() -> Vec<Value> {
    vec![
        product(
            "B0LAMP0001",
            "The Lamp Keeper",
            "Jo Inkwell",
            Some(("Lamps of Orrin", "1")),
        ),
        product(
            "B0LAMP0002",
            "The Lamp Thief",
            "Jo Inkwell",
            Some(("Lamps of Orrin", "2")),
        ),
        product(
            "B0LAMP0003",
            "The Lamp Maker",
            "Jo Inkwell",
            Some(("Lamps of Orrin", "3")),
        ),
        product("B0OTHER001", "A Quiet Harbour", "Mara Tide", None),
    ]
}

async fn products(Query(fields): Fields) -> Json<Value> {
    let get = |name: &str| fields.get(name).map(|text| text.to_lowercase());
    let found: Vec<Value> = shop()
        .into_iter()
        .filter(|product| {
            let text = product.to_string().to_lowercase();
            get("asins").is_none_or(|asins| {
                asins
                    .split(',')
                    .any(|asin| product["asin"].as_str().unwrap().eq_ignore_ascii_case(asin))
            }) && ["keywords", "title", "author"]
                .iter()
                .filter_map(|name| get(name))
                .all(|words| words.split_whitespace().all(|word| text.contains(word)))
        })
        .collect();
    Json(json!({ "products": found, "total_results": found.len() }))
}

async fn one_product(Address(asin): Address<String>) -> Response {
    if asin == "B0SERIES01" {
        let parts: Vec<Value> = (1..=3).map(|place| json!({ "asin": format!("B0LAMP000{place}"), "sequence": place.to_string() })).collect();
        return Json(json!({ "product": { "asin": asin, "title": "Lamps of Orrin", "relationships": parts } })).into_response();
    }
    match shop()
        .into_iter()
        .find(|product| product["asin"] == asin.as_str())
    {
        Some(product) => Json(json!({ "product": product })).into_response(),
        // The shop answers like this for numbers that it does not sell.
        None => Json(json!({ "product": { "asin": asin } })).into_response(),
    }
}

fn feed(offers: &[Offer], base: &str, kind: &str) -> String {
    let items: String = offers
        .iter()
        .enumerate()
        .map(|(place, offer)| {
            format!(
                r#"<item><title>{}</title><guid>{base}/{kind}/details/{place}</guid><enclosure url="{base}/{kind}/get/{place}?apikey=secret" length="{}" type="x"/>
                <newznab:attr name="size" value="{}"/><newznab:attr name="seeders" value="{}"/><newznab:attr name="peers" value="{}"/></item>"#,
                html_escape::encode_text(&offer.title), offer.size, offer.size, offer.seeders, offer.seeders
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0"?><rss xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/"><channel>{items}</channel></rss>"#
    )
}

fn matching(offers: &[Offer], words: &str) -> Vec<Offer> {
    offers
        .iter()
        .filter(|offer| {
            words
                .to_lowercase()
                .split_whitespace()
                .all(|word| offer.title.to_lowercase().replace('.', " ").contains(word))
        })
        .cloned()
        .collect()
}

async fn usenet(State(world): State<World>, Query(fields): Fields) -> String {
    let all = world.things().usenet.clone();
    feed(
        &matching(&all, fields.get("q").map_or("", String::as_str)),
        &world.base,
        "usenet",
    )
}

async fn torrents(State(world): State<World>, Query(fields): Fields) -> String {
    let all = world.things().torrents.clone();
    feed(
        &matching(&all, fields.get("q").map_or("", String::as_str)),
        &world.base,
        "torrents",
    )
}

async fn sab(State(world): State<World>, Query(fields): Fields, body: Bytes) -> Json<Value> {
    let get = |name: &str| fields.get(name).cloned().unwrap_or_default();
    if get("apikey") != "sabkey" {
        return Json(json!({ "status": false, "error": "API Key Incorrect" }));
    }
    let mut things = world.things();
    if get("name") == "delete" {
        let gone = |job: &Job| {
            job.id == get("value") && (get("mode") == "queue") == (job.state == "Downloading")
        };
        if get("del_files") == "1" {
            for job in things
                .sab
                .iter()
                .filter(|job| gone(job) && !job.content.is_empty())
            {
                let _ = std::fs::remove_dir_all(&job.content);
            }
        }
        things.sab.retain(|job| !gone(job));
        return Json(json!({ "status": true }));
    }
    let slots = |is_queue: bool| {
        things
            .sab
            .iter()
            .filter(move |job| (job.state == "Downloading") == is_queue)
    };
    Json(match get("mode").as_str() {
        "version" => json!({ "version": "4.5.0" }),
        "addfile" => {
            let id = format!("SABnzbd_nzo_{}", things.sab.len());
            things.sab.push(Job {
                id: id.clone(),
                title: get("nzbname"),
                state: "Downloading".into(),
                content: String::new(),
                reason: String::new(),
                ratio: 0.0,
                parcel: String::from_utf8_lossy(&body).into_owned(),
            });
            json!({ "status": true, "nzo_ids": [id] })
        }
        "queue" => {
            let all: Vec<Value> = slots(true)
                .map(|job| json!({ "nzo_id": job.id, "filename": job.title, "status": job.state, "mb": "10", "mbleft": "4", "percentage": "60", "timeleft": "0:00:10", "cat": "audiobooks" }))
                .collect();
            json!({ "queue": { "kbpersec": "100", "noofslots": all.len(), "slots": all } })
        }
        _ => {
            let all: Vec<Value> = slots(false)
                .map(|job| json!({ "nzo_id": job.id, "name": job.title, "status": job.state, "bytes": 10, "category": "audiobooks", "storage": job.content, "fail_message": job.reason }))
                .collect();
            json!({ "history": { "slots": all } })
        }
    })
}

async fn qbit_list(State(world): State<World>, Query(fields): Fields) -> Json<Value> {
    let wanted = fields.get("hashes").cloned();
    let things = world.things();
    let all = things.qbit.iter().filter(|job| {
        wanted
            .as_ref()
            .is_none_or(|hashes| hashes.split('|').any(|hash| hash == job.id))
    });
    Json(Value::Array(
        all.map(|job| {
            json!({ "hash": job.id, "name": job.title, "state": job.state, "progress": if job.state.ends_with("UP") || job.state == "uploading" { 1.0 } else { 0.4 },
                "size": 100, "total_size": 100, "completed": 40, "dlspeed": 5, "num_seeds": 2, "num_leechs": 0, "ratio": job.ratio, "seeding_time": 60, "ratio_limit": -2.0,
                "seeding_time_limit": -2, "content_path": job.content, "save_path": Path::new(&job.content).parent().map(Path::to_path_buf).unwrap_or_default(), "category": "audiobooks" })
        })
        .collect(),
    ))
}

async fn qbit_files(State(world): State<World>, Query(fields): Fields) -> Json<Value> {
    let things = world.things();
    let job = things
        .qbit
        .iter()
        .find(|job| Some(&job.id) == fields.get("hash"));
    let files = job.map(|job| {
        let content = PathBuf::from(&job.content);
        let folder = content.parent().map(Path::to_path_buf).unwrap_or_default();
        crate::import::walk(&content).unwrap_or_default().iter().map(|file| json!({ "name": file.strip_prefix(&folder).unwrap(), "size": 1, "progress": 1, "priority": 1 })).collect::<Vec<_>>()
    });
    Json(json!(files.unwrap_or_default()))
}

async fn qbit_add(State(world): State<World>, body: Bytes) -> &'static str {
    let start = body
        .windows(11)
        .position(|part| part == b"d8:announce")
        .unwrap();
    let hash = crate::downloads::torrent::hash(&body[start..]).unwrap();
    world.things().qbit.push(Job {
        id: hash,
        title: "A torrent".into(),
        state: "downloading".into(),
        content: String::new(),
        reason: String::new(),
        ratio: 0.0,
        parcel: String::from_utf8_lossy(&body).into_owned(),
    });
    "Ok."
}

async fn qbit_delete(State(world): State<World>, body: String) -> &'static str {
    let fields: BTreeMap<String, String> = url::form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    let mut things = world.things();
    if fields
        .get("deleteFiles")
        .is_some_and(|files| files == "true")
    {
        for job in things.qbit.iter().filter(|job| job.id == fields["hashes"]) {
            let _ = std::fs::remove_dir_all(&job.content);
        }
    }
    things.qbit.retain(|job| job.id != fields["hashes"]);
    ""
}

async fn abook(State(world): State<World>, request: Request) -> Response {
    let path = request
        .uri()
        .path()
        .trim_start_matches("/abook/api/abook/v1")
        .to_owned();
    if request
        .headers()
        .get(header::AUTHORIZATION)
        .is_none_or(|key| key != "Bearer abookkey")
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "bad_key" } })),
        )
            .into_response();
    }
    let things = world.things();
    if let Some((status, answer)) = &things.abook_trouble {
        return (StatusCode::from_u16(*status).unwrap(), Json(answer.clone())).into_response();
    }
    let one = |id: &str| {
        things
            .abook
            .iter()
            .find(|entry| entry["id"].as_i64() == id.parse().ok())
            .cloned()
            .unwrap_or_default()
    };
    match path.trim_start_matches('/').split('/').collect::<Vec<_>>()[..] {
        ["capabilities"] => {
            Json(json!({ "scopes": ["books:read", "releases:unlock"] })).into_response()
        }
        ["books"] => Json(json!({ "items": things.abook })).into_response(),
        ["books", id] => Json(one(id)).into_response(),
        ["books", id, "unlock"] => {
            Json(json!({ "searchString": one(id)["words"], "password": "open sesame" }))
                .into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn index_search(State(world): State<World>, Query(fields): Fields) -> Json<Value> {
    let things = world.things();
    let found = things
        .posts
        .keys()
        .position(|words| Some(words) == fields.get("q"));
    let posts: Vec<Value> =
        found.into_iter().map(|place| json!({ "id": format!("00000000-0000-0000-0000-{place:012}"), "size": 300i64 << 20, "complete": true })).collect();
    Json(json!({ "error": false, "data": { "content": posts } }))
}

async fn index_get(State(world): State<World>, Address(file): Address<String>) -> String {
    let place: usize = file
        .trim_end_matches(".nzb")
        .rsplit('-')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    world
        .things()
        .posts
        .values()
        .nth(place)
        .cloned()
        .unwrap_or_default()
}

const KING: &str = r#"<form><input type="hidden" name="csrfmiddlewaretoken" value="tok"></form>"#;

async fn king_feed(State(world): State<World>, Query(fields): Fields) -> Response {
    if fields.get("key").is_none_or(|key| key != "feedkey") {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let things = world.things();
    let found = things
        .posts
        .keys()
        .position(|words| Some(words) == fields.get("q"));
    let items: String = found.map(|place| format!(r#"<item><title>300 MB</title><link>https://nzbking.com/details:post{place}/</link></item>"#)).unwrap_or_default();
    format!("<rss><channel>{items}</channel></rss>").into_response()
}

async fn king_sign_in(body: Bytes) -> Response {
    let text = String::from_utf8_lossy(&body);
    let is_right = text.contains("reader") && text.contains("hunter2") && text.contains("tok");
    (
        [(header::SET_COOKIE, "sessionid=abc; Path=/")],
        Json(json!({ "status": if is_right { 1 } else { 2 } })),
    )
        .into_response()
}

async fn king_get(
    State(world): State<World>,
    headers: HeaderMap,
    Address(post): Address<String>,
) -> Response {
    if !headers
        .get(header::COOKIE)
        .is_some_and(|cookie| cookie.to_str().unwrap().contains("sessionid=abc"))
    {
        return (
            [(header::CONTENT_TYPE, "text/html")],
            "<html>Sign in</html>",
        )
            .into_response();
    }
    let place: usize = post.trim_start_matches("nzb:post").parse().unwrap();
    world
        .things()
        .posts
        .values()
        .nth(place)
        .cloned()
        .unwrap_or_default()
        .into_response()
}

async fn note(State(world): State<World>, request: Request, next: Next) -> Response {
    let address = format!(
        "{} {}",
        request.method(),
        crate::http::hide_keys(&request.uri().to_string())
    );
    world.things().asked.push(address);
    next.run(request).await
}

/// Two indexers with audiobooks and one without.
async fn prowlarr(headers: HeaderMap) -> Response {
    if headers
        .get("x-api-key")
        .is_none_or(|key| key != "prowlarr-key")
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let item = |id: i64, name: &str, protocol: &str, number: i64, tags: Value| {
        json!({ "id": id, "name": name, "protocol": protocol, "enable": true, "tags": tags,
            "capabilities": { "categories": [{ "id": number, "name": "All", "subCategories": [{ "id": number + 30, "name": "Part" }] }] } })
    };
    Json(json!([
        item(1, "Example", "usenet", 3000, json!([])),
        item(2, "Torrents", "torrent", 3000, json!([4])),
        item(3, "Films", "torrent", 2000, json!([]))
    ]))
    .into_response()
}

pub async fn start() -> World {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let world = World {
        base: format!("http://{}", listener.local_addr().unwrap()),
        things: Arc::default(),
    };
    let router = Router::new()
        .route("/shop/1.0/catalog/products/", get(products))
        .route("/shop/1.0/catalog/products/{asin}", get(one_product))
        .route("/shop/1.0/catalog/contributors/{asin}", get(|| async { Json(json!({ "contributor": { "contributor_id": "B0AUTHOR01", "name": "Jo Inkwell", "bio": "Writes about lamps." } })) }))
        .route("/usenet/api", get(usenet))
        .route("/usenet/get/{id}", get(|| async { nzb("A file", 100, 300) }))
        .route("/torrents/api", get(torrents))
        .route("/torrents/get/{id}", get(|Address(id): Address<String>| async move { torrent(&format!("Torrent {id}")) }))
        .route("/sab/api", get(sab).post(sab))
        .route("/qbit/api/v2/app/version", get(|| async { "v5.0.0" }))
        .route("/qbit/api/v2/app/preferences", get(|| async { Json(json!({ "max_ratio_enabled": true, "max_ratio": 2.0, "max_seeding_time_enabled": false })) }))
        .route("/qbit/api/v2/torrents/info", get(qbit_list))
        .route("/qbit/api/v2/torrents/files", get(qbit_files))
        .route("/qbit/api/v2/torrents/add", post(qbit_add))
        .route("/qbit/api/v2/torrents/delete", post(qbit_delete))
        .route("/abook/{*path}", get(abook).post(abook))
        .route("/index/api/search", get(index_search))
        .route("/index/api/download/{file}", get(index_get))
        .route("/binsearch/search", get(|| async { r#"<form><input name="q"></form>"# }))
        .route("/king/rss/search/", get(king_feed))
        .route("/king/signin.html", get(|| async { KING }))
        .route("/king/signin/", post(king_sign_in))
        .route("/king/{post}/", get(king_get))
        .route("/prowlarr/api/v1/indexer", get(prowlarr))
        .route("/prowlarr/api/v1/tag", get(|| async { Json(json!([{ "id": 4, "label": "books" }])) }))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(world.clone(), note))
        .with_state(world.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    world
}
