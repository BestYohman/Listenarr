//! Every address.

use axum::{
    Router,
    extract::Path,
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use rust_embed::Embed;
use tower_http::compression::CompressionLayer;

use crate::{Shared, auth, blocklist, history, images, library, pages, profiles, system};

#[derive(Embed)]
#[folder = "assets/"]
struct Assets;

async fn asset(Path(path): Path<String>) -> Response {
    let Some(file) = Assets::get(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // The address holds the version of the file, so it never changes.
    (
        [
            (
                header::CONTENT_TYPE,
                mime_guess::from_path(&path)
                    .first_or_octet_stream()
                    .to_string(),
            ),
            (
                header::CACHE_CONTROL,
                "public, max-age=31536000, immutable".to_owned(),
            ),
        ],
        file.data,
    )
        .into_response()
}

/// Changes with the files, so that a new version is not shown with the old style.
pub fn assets_version() -> &'static str {
    static VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let mut sum = 0u64;
        for name in Assets::iter() {
            for byte in Assets::get(&name)
                .into_iter()
                .flat_map(|file| file.metadata.sha256_hash())
            {
                sum = sum.wrapping_mul(31).wrapping_add(byte.into());
            }
        }
        format!("{sum:x}")
    });
    &VERSION
}

async fn protect(request: axum::extract::Request, next: middleware::Next) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; img-src 'self' https: data:; object-src 'none'; base-uri 'none'; frame-ancestors 'self'; form-action 'self'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
        (HeaderName::from_static("x-frame-options"), "SAMEORIGIN"),
    ] {
        response
            .headers_mut()
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }
    response
}

pub fn router(app: Shared) -> Router {
    let api = Router::new()
        .route("/account/login", post(auth::api_sign_in))
        .route("/account/logout", post(auth::api_sign_out))
        .route("/account/me", get(auth::me))
        .route("/configuration/bootstrap", get(auth::bootstrap))
        .route("/library", get(library::index))
        .route("/library/{id}", get(library::show))
        .route("/library/{id}/identifiers", get(library::identifiers_of))
        .route("/qualityprofile", get(profiles::index))
        .route("/qualityprofile/default", get(profiles::default))
        .route("/qualityprofile/{id}", get(profiles::show))
        .route("/history", get(history::index))
        .route("/history/indexers", get(history::indexers))
        .route("/history/recent", get(history::recent))
        .route("/history/audiobook/{id}", get(history::book))
        .route("/blocklist", get(blocklist::index))
        .route("/blocklist/audiobook/{id}", get(blocklist::of_book))
        .route("/images/{identifier}", get(images::show))
        .route("/system/info", get(system::show))
        .route("/system/ready", get(system::ready))
        .fallback(|| async { (StatusCode::NOT_FOUND, "Not in the Rust version yet") });
    Router::new()
        .nest("/api/v1", api)
        .route("/assets/{*path}", get(asset))
        .route(
            "/favicon.ico",
            get(|| async { Redirect::permanent("/assets/favicon.ico") }),
        )
        .route("/login", get(pages::login::show).post(auth::page_sign_in))
        .route("/logout", post(auth::page_sign_out))
        .route("/", get(|| async { Redirect::to("/audiobooks") }))
        .route("/audiobooks", get(pages::library::show))
        .route("/audiobooks/{id}", get(pages::book::show))
        .route("/history", get(pages::history::show))
        .route("/blocklist", get(pages::blocklist::show))
        .route("/wanted", get(pages::wanted::missing))
        .route("/wanted/cutoff", get(pages::wanted::cutoff))
        .route("/system", get(pages::system::status))
        .route("/system/about", get(pages::system::about))
        .fallback(pages::not_here_yet)
        .layer(middleware::from_fn_with_state(app.clone(), auth::guard))
        .layer(middleware::from_fn(protect))
        .layer(CompressionLayer::new())
        .with_state(app)
}
