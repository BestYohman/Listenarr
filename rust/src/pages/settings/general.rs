//! Names, importing, downloads, searches, signing in and updates. Each part is saved by itself.

use axum::{
    extract::State,
    response::{IntoResponse, Response},
};
use maud::{Markup, html};
use serde_json::json;

use crate::{
    App, Shared, auth,
    edit::REGIONS,
    error::{Error, Result},
    folders,
    forms::{Fields, done, problem},
    naming::{self, Names},
    pages::{Frame, form, layout},
    settings::{ACTIONS, Settings, Upgrades},
};

const PAGE: &str = "/settings/general";

fn part(name: &str, title: &str, fields: &Markup) -> Markup {
    html! {
        section.panel id=(name) {
            h2 { (title) }
            form.settings-form method="post" action=(PAGE) {
                input type="hidden" name="part" value=(name);
                (fields)
                div.buttons { button.button.primary { "Save" } }
            }
        }
    }
}

fn example(settings: &Settings) -> Markup {
    let names = Names {
        author: "Ada Lowell".to_owned(),
        title: "A Quiet Harbor".to_owned(),
        series: "Harbor Lane".to_owned(),
        series_number: "1".to_owned(),
        year: "2019".to_owned(),
        narrator: "Nora Reed".to_owned(),
        quality: "128kbps".to_owned(),
        ..Names::default()
    };
    let folder = naming::folder(settings, &names);
    let chapter = Names {
        disk: Some(1),
        chapter: Some(2),
        ..names.clone()
    };
    html! {
        p.help { "With these names: " code { (folder.join(naming::file(settings, &names, "m4b", 1, 1)).display()) } " and, with many files, "
            code { (folder.join(naming::file(settings, &chapter, "mp3", 2, 9)).display()) } }
        p.help { "Words: {Author}, {Title}, {Subtitle}, {Series}, {SeriesNumber}, {Year}, {Narrator}, {Publisher}, {Language}, {Asin}, {Edition}, {Quality}, {DiskNumber:00}, {ChapterNumber:00}. Use / for a folder in a folder." }
    }
}

async fn page(
    app: &App,
    frame: &Frame,
    settings: &Settings,
    upgrades: &Upgrades,
    problem: Option<&str>,
) -> Result<Markup> {
    let roots = folders::all(&app.db).await?;
    let admins = auth::admins(&app.db).await?;
    let config = &app.config;
    let libraries = std::iter::once(("", "The one for new books")).chain(
        roots
            .iter()
            .map(|root| (root.path.as_str(), root.name.as_str())),
    );
    Ok(layout::page(
        frame,
        PAGE,
        "General",
        &html! {},
        &html! {
            (form::problem(problem))
            (part("names", "Names of folders and files", &html! {
                (form::text("folder", "Folder of a book", &settings.folder_naming_pattern, ""))
                (form::text("file", "File of a book", &settings.file_naming_pattern, ""))
                (form::text("files", "Files of a book with many", &settings.multi_file_naming_pattern, ""))
                (example(settings))
            }))
            (part("importing", "Importing", &html! {
                (form::select("action", "Files of a finished download", &settings.completed_file_action, ACTIONS, "Copying or hardlinking keeps torrents shared. A moved Usenet download leaves nothing behind."))
                (form::text("kinds", "Kinds of audio files", &settings.allowed_file_extensions.join(", "), ""))
                (form::text("never", "Never import", &settings.import_blacklist_extensions.join(", "), "Kinds of files to leave behind."))
                (form::tick("extract", "Unpack archives", settings.extract_archives, ""))
                (form::area("bins", "Recycle bins", &upgrades.recycle_bin_paths.join("\n"), "Where a copy goes when a better one replaces it, one folder in each line. One on the same drive as the books is fastest. Without any, old copies are deleted."))
                (form::number("bin_days", "Days to keep replaced copies", upgrades.recycle_bin_cleanup_days, "0 keeps them until you remove them."))
                (form::folder("watched", "Folder to watch for failed books", &upgrades.watched_folder, "When you get one of the books that failed yourself, it is found here and imported. Everything else in the folder is left alone."))
                (form::tick("watched_delete", "Delete what was imported from there", upgrades.delete_imported_from_watched_folder, ""))
                (form::folder("auto", "Automatic import folder", &upgrades.auto_import_folder, "Every book that you put here is added to your library and sorted."))
                (form::select("auto_library", "It goes to", &upgrades.auto_import_library, libraries, ""))
                (form::tick("auto_delete", "Delete what was imported from there", upgrades.delete_imported_from_auto_import_folder, ""))
            }))
            (part("downloads", "Downloads", &html! {
                (form::number("missing", "Missing books to download at once", upgrades.max_active_missing_downloads, "0 is without limit."))
                (form::number("better", "Better copies to download at once", upgrades.max_active_downloads, "0 is without limit."))
                (form::number("stalled", "Hours before giving up on a torrent that never started", upgrades.stalled_give_up_hours, "0 waits for ever."))
                (form::number("partial", "Hours before giving up on a torrent that stopped halfway", upgrades.stalled_partial_give_up_hours, "0 waits for ever."))
                (form::tick("failed", "Put failed releases on the blocklist", settings.failed_download_handling_enabled, ""))
                (form::tick("again", "Search for another one right away", settings.failed_download_auto_search, ""))
                (form::number("polling", "Seconds between looks at the download clients", settings.polling_interval_seconds, "At least 10."))
            }))
            (part("searching", "Searching", &html! {
                (form::select("region", "Audible shop", &settings.default_search_region, REGIONS, "Where titles, narrators and covers come from."))
                (form::text("language", "Language", &settings.default_search_language, "Such as english."))
                (form::number("interval", "Hours between rounds of searching", settings.automatic_search_interval_hours, "0 switches searching by itself off."))
                (form::number("cooldown", "Hours before the same book is searched again", settings.automatic_search_cooldown_hours, ""))
                (form::number("delay", "Seconds between two books", settings.automatic_search_book_delay_seconds, "So that indexers are not asked too much at once."))
            }))
            (part("access", "Signing in", &html! {
                (form::tick("sign_in", "Ask for a username and password", config.requires_sign_in(), "Needed before you open Listenarr to the internet."))
                (form::tick("network", "Without a sign-in, other devices on my network can use it", config.is_open_to_network(), "When this changes, Listenarr has to be started again."))
                (form::text("username", "Username", admins.first().map_or("", String::as_str), ""))
                (form::secret("password", "New password", !admins.is_empty(), "At least 8 characters. Everyone else is signed out when it changes."))
            }))
            section.panel #key {
                h2 { "API key" }
                p { "For other programs, such as Prowlarr and Seerr. Whoever has it can do everything here." }
                div.buttons {
                    (form::action(PAGE, "Show the key", &[("part", "show-key")], None))
                    (form::action(PAGE, "Make a new key", &[("part", "new-key")], Some("The old key stops working at once, and every program that uses it needs the new one. Make a new key?")))
                }
            }
            (part("history", "History", &html! {
                (form::number("days", "Days to keep the history", settings.history_retention_days, "0 keeps everything."))
            }))
        },
    ))
}

pub async fn show(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    page(
        &app,
        &frame,
        &Settings::load(&app.db).await?,
        &Upgrades::load(&app),
        None,
    )
    .await
}

fn typed(
    part: &str,
    fields: &Fields,
    settings: &mut Settings,
    upgrades: &mut Upgrades,
) -> Result<()> {
    match part {
        "names" => {
            settings.folder_naming_pattern = fields.text("folder");
            settings.file_naming_pattern = fields.text("file");
            settings.multi_file_naming_pattern = fields.text("files");
        }
        "importing" => {
            settings.completed_file_action = fields.text("action");
            settings.allowed_file_extensions = fields.words("kinds");
            settings.import_blacklist_extensions = fields.words("never");
            settings.extract_archives = fields.is_ticked("extract");
            upgrades.recycle_bin_paths = fields.lines("bins");
            upgrades.recycle_bin_cleanup_days = fields.number_or("bin_days", 0)?;
            upgrades.watched_folder = fields.text("watched");
            upgrades.delete_imported_from_watched_folder = fields.is_ticked("watched_delete");
            upgrades.auto_import_folder = fields.text("auto");
            upgrades.auto_import_library = fields.text("auto_library");
            upgrades.delete_imported_from_auto_import_folder = fields.is_ticked("auto_delete");
        }
        "downloads" => {
            upgrades.max_active_missing_downloads = fields.number_or("missing", 0)?;
            upgrades.max_active_downloads = fields.number_or("better", 0)?;
            upgrades.stalled_give_up_hours = fields.number_or("stalled", 0)?;
            upgrades.stalled_partial_give_up_hours = fields.number_or("partial", 0)?;
            settings.failed_download_handling_enabled = fields.is_ticked("failed");
            settings.failed_download_auto_search = fields.is_ticked("again");
            settings.polling_interval_seconds = fields.number_or("polling", 30)?.max(10);
        }
        "searching" => {
            settings.default_search_region = fields.text("region");
            settings.default_search_language = fields.text("language").to_lowercase();
            settings.automatic_search_interval_hours = fields.number_or("interval", 1)?;
            settings.automatic_search_cooldown_hours = fields.number_or("cooldown", 24)?;
            settings.automatic_search_book_delay_seconds = fields.number_or("delay", 5)?;
        }
        "history" => settings.history_retention_days = fields.number_or("days", 0)?,
        _ => return Err(Error::bad("There is no such part.")),
    }
    Ok(())
}

async fn save_access(app: &App, fields: &Fields) -> Result<String> {
    let wants_sign_in = fields.is_ticked("sign_in");
    if let Some(password) = fields.filled("password") {
        auth::set_password(&app.db, &fields.text("username"), &password).await?;
    }
    if wants_sign_in && auth::admins(&app.db).await?.is_empty() {
        return Err(Error::bad("Choose a username and a password first."));
    }
    let was_local = app.config.listen_on().is_loopback();
    app.config.change(&json!({
        "AuthenticationRequired": if wants_sign_in { "true" } else { "false" },
        "AllowNetworkAccessWithoutLogin": fields.is_ticked("network"),
    }))?;
    let text = if was_local == app.config.listen_on().is_loopback() {
        "Saved."
    } else {
        "Saved. Start Listenarr again for other devices."
    };
    Ok(text.to_owned())
}

pub async fn save(State(app): State<Shared>, frame: Frame, fields: Fields) -> Result<Response> {
    let part = fields.text("part");
    match part.as_str() {
        "access" => {
            return Ok(match save_access(&app, &fields).await {
                Ok(text) => done(PAGE, text),
                Err(error) => problem(PAGE, &error),
            });
        }
        "show-key" | "new-key" => {
            let key = if part == "new-key" {
                app.config.change_api_key()?
            } else {
                app.config.api_key().unwrap_or_default()
            };
            let body = html! {
                section.panel {
                    p { "Keep this to yourself." }
                    p { input.key readonly value=(key) aria-label="API key"; }
                    a.button href=(PAGE) { "Back" }
                }
            };
            let mut response =
                layout::page(&frame, PAGE, "API key", &html! {}, &body).into_response();
            response.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-store"),
            );
            return Ok(response);
        }
        _ => {}
    }
    let mut settings = Settings::load(&app.db).await?;
    let mut upgrades = Upgrades::load(&app);
    let known = (settings.clone(), upgrades.clone());
    let result = async {
        typed(&part, &fields, &mut settings, &mut upgrades)?;
        if upgrades != known.1 {
            upgrades.clone().save(&app).await?;
        }
        if settings != known.0 {
            settings.save(&app.db).await?;
        }
        Ok::<(), Error>(())
    }
    .await;
    Ok(match result {
        Ok(()) => done(&format!("{PAGE}#{part}"), "Saved."),
        Err(error) => page(&app, &frame, &settings, &upgrades, Some(error.message()))
            .await?
            .into_response(),
    })
}
