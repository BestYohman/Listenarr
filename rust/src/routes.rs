//! Every address.

use axum::{
    Router,
    extract::Path,
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::{delete, get, post, put},
};
use rust_embed::Embed;
use tower_http::compression::CompressionLayer;

use crate::{
    Shared, abook, auth, blocklist, browse, catalog::answers, clients, discord, downloads::queue,
    edit, folders, forms, health, history, images, indexers, library, live, logs, mappings, notify,
    organize, pages, profiles, prowlarr, settings, system, update,
};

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
        .route("/account/admins", get(auth::list_admins))
        .route("/antiforgery/token", get(auth::antiforgery))
        .route("/configuration/bootstrap", get(auth::bootstrap))
        .route(
            "/configuration/settings",
            get(settings::show).post(settings::change),
        )
        .route(
            "/configuration/startupconfig",
            get(system::config).post(system::change_config),
        )
        .route("/configuration/apikey/regenerate", post(system::new_key))
        .route(
            "/upgrades/settings",
            get(settings::upgrades).put(settings::change_upgrades),
        )
        .route("/library", get(library::index))
        .route("/library/add", post(answers::add_book))
        .route("/library/preview-path", post(answers::preview_path))
        .route("/library/by-asin/{asin}", get(answers::book_by_asin))
        .route("/library/by-isbn/{isbn}", get(answers::book_by_isbn))
        .route("/library/{id}/rescan-metadata", post(answers::refresh))
        .route("/library/{id}/releases", get(answers::releases))
        .route("/metadata/{asin}", get(answers::metadata))
        .route("/metadata/audible/{asin}", get(answers::metadata_audible))
        .route(
            "/metadata/asin-from-isbn/{isbn}",
            get(answers::asin_from_isbn),
        )
        .route("/metadata/author", get(answers::author))
        .route("/metadata/author/refresh", post(answers::author_again))
        .route("/metadata/author/books", get(answers::author_books))
        .route(
            "/metadata/author/books/refresh",
            post(answers::author_books_again),
        )
        .route("/metadata/series", get(answers::series))
        .route("/metadata/series/refresh", post(answers::series_again))
        .route("/metadata/series/books", get(answers::series_books))
        .route(
            "/metadata/series/books/refresh",
            post(answers::series_books_again),
        )
        .route("/search/audible", get(answers::search_audible))
        .route("/search/audible/series", get(answers::search_series))
        .route(
            "/search/audible/series/books/{asin}",
            get(answers::series_by_asin),
        )
        .route("/search/intelligent", get(answers::search_intelligent))
        .route("/search/title", get(answers::search_title))
        .route("/search/indexers", get(answers::search_indexers))
        .route("/authors/monitoring", post(answers::follow_author))
        .route("/authors/monitoring/status", get(answers::author_followed))
        .route("/authors/monitoring/{id}", delete(answers::unfollow_author))
        .route(
            "/authors/monitoring/{id}/quality-profile",
            put(answers::author_profile),
        )
        .route("/series/monitoring", post(answers::follow_series))
        .route("/series/monitoring/status", get(answers::series_followed))
        .route("/series/monitoring/{id}", delete(answers::unfollow_series))
        .route(
            "/series/monitoring/{id}/quality-profile",
            put(answers::series_profile),
        )
        .route("/download/queue", get(queue::index))
        .route("/download/queue/{id}", delete(queue::delete))
        .route("/download/send", post(queue::send))
        .route("/download/search-and-download", post(queue::search_now))
        .route("/download/reprocess/{id}", post(queue::retry))
        .route("/downloads", get(queue::all))
        .route("/downloads/active", get(queue::active))
        .route("/downloads/completed", delete(queue::forget_done))
        .route("/downloads/failed", delete(queue::forget_failed))
        .route(
            "/downloads/{id}",
            get(queue::show).delete(queue::forget_one),
        )
        .route("/downloads/{id}/retry-import", post(queue::retry))
        .route("/abook-link", get(abook::show))
        .route("/abook-link/first", put(abook::put_first))
        .route("/abook-link/next", post(abook::get_one_now))
        .route(
            "/abook-link/not-found",
            get(abook::not_found).delete(abook::forget),
        )
        .route("/abook-link/nzbking", put(abook::save_account))
        .route("/abook-link/nzbking/test", post(abook::test_account))
        .route("/configuration/prowlarr-import", get(prowlarr::saved))
        .route(
            "/configuration/apikey/generate-initial",
            post(system::new_key),
        )
        .route("/discord/bot-status", get(discord::bot_status))
        .route("/discord/start-bot", post(discord::switch_on))
        .route("/discord/stop-bot", post(discord::switch_off))
        .route("/indexers/test", post(indexers::test_typed))
        .route("/download-clients/test", post(clients::test_typed))
        .route("/library/{id}/rename", post(organize::move_now))
        .route("/library/{id}/rename/preview", post(organize::preview))
        .route("/indexers/prowlarr/import", post(prowlarr::import_now))
        .route("/prowlarr/system/status", get(prowlarr::status))
        .route(
            "/prowlarr/indexer",
            get(prowlarr::index).post(prowlarr::add),
        )
        .route(
            "/prowlarr/indexer/test",
            get(prowlarr::test).post(prowlarr::test),
        )
        .route("/prowlarr/indexer/info", get(prowlarr::about))
        .route("/prowlarr/indexer/schema", get(prowlarr::schema))
        .route(
            "/prowlarr/indexer/{id}",
            get(prowlarr::show)
                .put(prowlarr::change)
                .delete(prowlarr::remove),
        )
        .route(
            "/prowlarr/indexers",
            get(prowlarr::index).post(prowlarr::add),
        )
        .route("/prowlarr/indexers/schema", get(prowlarr::schema))
        .route("/system/updates", get(update::show))
        .route("/system/updates/automatic", put(update::choose))
        .route("/system/updates/check", post(update::look))
        .route("/system/updates/install", post(update::install_now))
        .route("/library/{id}/scan", post(pages::book::scan_now))
        .route("/indexers/{id}/test", post(indexers::test_one))
        .route("/library/bulk-update", post(edit::update_many))
        .route("/library/delete-bulk", post(edit::delete_many))
        .route(
            "/library/{id}",
            get(library::show).put(edit::update).delete(edit::delete),
        )
        .route(
            "/library/{id}/identifiers",
            get(library::identifiers_of).put(edit::replace_identifiers),
        )
        .route(
            "/qualityprofile",
            get(profiles::index).post(profiles::create),
        )
        .route("/qualityprofile/default", get(profiles::default))
        .route(
            "/qualityprofile/{id}",
            get(profiles::show)
                .put(profiles::update)
                .delete(profiles::delete),
        )
        .route("/rootfolders", get(folders::index).post(folders::create))
        .route(
            "/rootfolders/{id}",
            get(folders::show)
                .put(folders::update)
                .patch(folders::update)
                .delete(folders::delete),
        )
        .route("/indexers", get(indexers::index).post(indexers::create))
        .route("/indexers/enabled", get(indexers::enabled))
        .route(
            "/indexers/{id}",
            get(indexers::show)
                .put(indexers::update)
                .delete(indexers::delete),
        )
        .route("/indexers/{id}/toggle", put(indexers::toggle))
        .route("/download-clients", get(clients::index).post(clients::save))
        .route(
            "/download-clients/{id}",
            get(clients::show).delete(clients::delete),
        )
        .route(
            "/remotepathmappings",
            get(mappings::index).post(mappings::create),
        )
        .route("/remotepathmappings/translate", post(mappings::translate))
        .route("/remotepathmappings/client/{id}", get(mappings::of_client))
        .route(
            "/remotepathmappings/{id}",
            get(mappings::show)
                .put(mappings::update)
                .delete(mappings::delete),
        )
        .route("/history", get(history::index))
        .route("/history/indexers", get(history::indexers))
        .route("/history/recent", get(history::recent))
        .route("/history/clear", delete(history::clear))
        .route("/history/cleanup", delete(history::clean_up))
        .route("/history/audiobook/{id}", get(history::book))
        .route("/history/type/{event}", get(history::of_type))
        .route("/history/source/{source}", get(history::of_source))
        .route("/history/{id}", delete(history::remove))
        .route("/history/{id}/details", get(history::details))
        .route(
            "/blocklist",
            get(blocklist::index).delete(blocklist::remove_all),
        )
        .route("/blocklist/remove", post(blocklist::remove_many))
        .route("/blocklist/{id}", delete(blocklist::remove_one))
        .route(
            "/blocklist/audiobook/{id}",
            get(blocklist::of_book).delete(blocklist::remove_of_book),
        )
        .route(
            "/images/{identifier}",
            get(images::show).delete(images::delete),
        )
        .route("/notifications/test", post(notify::test_now))
        .route("/diagnostics/test-notification", post(notify::test_now))
        .route("/filesystem/browse", get(browse::browse))
        .route("/filesystem/validate", get(browse::validate))
        .route("/system/storage", get(browse::storage))
        .route("/system/info", get(system::show))
        .route("/system/health", get(health::index))
        .route("/system/logs", get(logs::index))
        .route("/system/logs/download", get(logs::download))
        .route("/system/ready", get(system::ready))
        .fallback(|| async { (StatusCode::NOT_FOUND, "Not in the Rust version yet") });
    let settings_pages = Router::new()
        .route("/", get(|| async { Redirect::to("/settings/folders") }))
        .route("/folders", get(pages::settings::folders::list))
        .route(
            "/folders/{id}",
            get(pages::settings::folders::show).post(pages::settings::folders::save),
        )
        .route("/indexers", get(pages::settings::indexers::list))
        .route(
            "/indexers/{id}",
            get(pages::settings::indexers::show).post(pages::settings::indexers::save),
        )
        .route(
            "/abook",
            get(pages::settings::abook::show).post(pages::settings::abook::save),
        )
        .route(
            "/prowlarr",
            post(pages::settings::indexers::take_from_prowlarr),
        )
        .route("/clients", get(pages::settings::clients::list))
        .route(
            "/clients/{id}",
            get(pages::settings::clients::show).post(pages::settings::clients::save),
        )
        .route(
            "/mappings/{id}",
            get(pages::settings::clients::mapping).post(pages::settings::clients::save_mapping),
        )
        .route("/profiles", get(pages::settings::profiles::list))
        .route(
            "/profiles/{id}",
            get(pages::settings::profiles::show).post(pages::settings::profiles::save),
        )
        .route("/notifications", get(pages::settings::notifications::list))
        .route(
            "/notifications/{id}",
            get(pages::settings::notifications::show).post(pages::settings::notifications::save),
        )
        .route(
            "/discord",
            get(pages::settings::discord::show).post(pages::settings::discord::save),
        )
        .route(
            "/general",
            get(pages::settings::general::show).post(pages::settings::general::save),
        );
    Router::new()
        .nest("/api/v1", api)
        .nest("/settings", settings_pages)
        .route("/live", get(live::listen))
        .route("/assets/{*path}", get(asset))
        .route(
            "/favicon.ico",
            get(|| async { Redirect::permanent("/assets/favicon.ico") }),
        )
        .route("/login", get(pages::login::show).post(auth::page_sign_in))
        .route("/logout", post(auth::page_sign_out))
        .route("/", get(|| async { Redirect::to("/audiobooks") }))
        .route(
            "/audiobooks",
            get(pages::library::show).post(pages::library::change),
        )
        .route(
            "/audiobooks/{id}",
            get(pages::book::show).post(pages::book::act),
        )
        .route(
            "/audiobooks/{id}/releases",
            get(pages::releases::show).post(pages::releases::get),
        )
        .route("/add-new", get(pages::add::show))
        .route(
            "/add-new/list",
            get(pages::add::list).post(pages::add::change_list),
        )
        .route(
            "/add-new/{asin}",
            get(pages::add::one).post(pages::add::add),
        )
        .route(
            "/collection",
            get(pages::add::collection).post(pages::add::change_collection),
        )
        .route(
            "/audiobooks/{id}/organize",
            get(pages::organize::show).post(pages::organize::act),
        )
        .route(
            "/audiobooks/{id}/import",
            get(pages::organize::ask_files).post(pages::organize::take_files),
        )
        .route(
            "/library-import",
            get(pages::takein::show).post(pages::takein::act),
        )
        .route(
            "/library-import/choose/{id}",
            get(pages::takein::choose).post(pages::takein::chosen),
        )
        .route(
            "/library-import/take/{id}",
            get(pages::takein::take).post(pages::takein::taken),
        )
        .route("/calendar", get(pages::calendar::show))
        .route("/logs", get(pages::system::log))
        .route(
            "/activity",
            get(pages::activity::show).post(pages::activity::act),
        )
        .route(
            "/activity/{id}",
            get(pages::activity::one).post(pages::activity::change),
        )
        .route(
            "/config/cache/images/{folder}/{file}",
            get(images::show_kept),
        )
        .route(
            "/audiobooks/{id}/edit",
            get(pages::edit::show).post(pages::edit::save),
        )
        .route(
            "/audiobooks/{id}/remove",
            get(pages::edit::ask_remove).post(pages::edit::remove),
        )
        .route(
            "/history",
            get(pages::history::show).post(pages::history::act),
        )
        .route(
            "/blocklist",
            get(pages::blocklist::show).post(pages::blocklist::act),
        )
        .route(
            "/wanted",
            get(pages::wanted::missing).post(pages::wanted::search),
        )
        .route(
            "/wanted/cutoff",
            get(pages::wanted::cutoff).post(pages::wanted::search),
        )
        .route(
            "/system",
            get(pages::system::status).post(pages::system::start),
        )
        .route(
            "/system/updates",
            get(pages::system::updates).post(pages::system::update),
        )
        .route("/system/about", get(pages::system::about))
        .fallback(pages::not_here_yet)
        .layer(middleware::from_fn(forms::notices))
        .layer(middleware::from_fn_with_state(app.clone(), auth::guard))
        .layer(middleware::from_fn(protect))
        .layer(CompressionLayer::new())
        .with_state(app)
}
