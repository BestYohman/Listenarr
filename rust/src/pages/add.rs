//! Finding books in the shops, and adding them.

use axum::{
    extract::{Path, Query, State},
    response::Response,
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, address, empty, form, layout};
use crate::{
    Shared,
    catalog::{
        self, Book,
        add::{self, Added, Metadata, Request},
        booklist::{self, State as LineState},
        find_owned,
        follow::{self, Wish},
        owned,
        shelf::{self, Kind},
    },
    edit::REGIONS,
    error::{Error, Result},
    folders,
    forms::{Fields, done, finish, problem},
    icons::{Icon, icon},
    profiles,
    settings::Settings,
    text,
};

const LANGUAGES: [(&str, &str); 9] = [
    ("all", "Every language"),
    ("english", "English"),
    ("spanish", "Spanish"),
    ("german", "German"),
    ("french", "French"),
    ("italian", "Italian"),
    ("polish", "Polish"),
    ("hungarian", "Hungarian"),
    ("russian", "Russian"),
];

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    search: String,
    region: String,
    language: String,
}

fn series_of(book: &Book) -> String {
    book.series
        .iter()
        .map(|series| {
            series.position.as_ref().map_or_else(
                || series.name.clone(),
                |place| format!("{} #{place}", series.name),
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn facts(book: &Book) -> Markup {
    let narrators = book
        .narrators
        .iter()
        .map(|narrator| narrator.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    html! {
        strong { (book.title) @if let Some(subtitle) = &book.subtitle { span.quiet { ": " (subtitle) } } }
        div { (book.author()) }
        @if !book.series.is_empty() { div { (series_of(book)) } }
        div.quiet {
            @if !narrators.is_empty() { "Read by " (narrators) ". " }
            @if let Some(minutes) = book.minutes { (text::minutes(minutes)) ". " }
            @if let Some(released) = &book.released { (released.get(..10).unwrap_or(released)) ". " }
            @if let Some(language) = &book.language { (language) "." }
        }
    }
}

fn cover(book: &Book) -> Markup {
    html! { div.cover { @if let Some(image) = &book.image { img src=(image) alt="" loading="lazy" referrerpolicy="no-referrer"; } @else { (icon(Icon::BookOpen)) } } }
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let settings = Settings::load(&app.db).await?;
    let region = catalog::region(&app, Some(&asked.region)).await?;
    let language = if asked.language.is_empty() {
        settings.default_search_language.clone()
    } else {
        asked.language.clone()
    };
    let is_asked = !asked.search.trim().is_empty();
    let found = if is_asked {
        catalog::search(&app, &asked.search, &region, Some(&language)).await
    } else {
        Ok(Vec::new())
    };
    let library = owned(&app).await?;
    let body = html! {
        form.filters.left.add action="/add-new" role="search" {
            label.grow { span.hidden { "Title, author or ASIN" } input type="search" name="search" value=(asked.search) placeholder="Title, author or ASIN" autofocus[!is_asked]; }
            label { "Shop " select name="region" { @for (code, name) in REGIONS { option value=(code) selected[code == region] { (name) } } } }
            label { "Language " select name="language" { @for (word, name) in LANGUAGES { option value=(word) selected[word == language] { (name) } } } }
            button.button.primary { "Search" }
        }
        @match &found {
            Err(error) => p.problem role="alert" { (error.message()) },
            Ok(books) if is_asked && books.is_empty() => (empty(Icon::MagnifyingGlass, "No book was found", "Try fewer words, another language, or the number of the book at Audible (ASIN).")),
            Ok(books) if is_asked => {
                p.quiet { (text::count(books.len(), "book", "books")) " at Audible" }
                ul.found {
                    @for book in books {
                        @let known = find_owned(&library, book);
                        li {
                            (cover(book))
                            div.about { (facts(book)) }
                            @if let Some(known) = known { a.button href={ "/audiobooks/" (known.id) } { "In your library" } }
                            @else { a.button.primary href=(address(&format!("/add-new/{}", book.asin), &[("region", &region)])) aria-label={ "Add " (book.title) } { "Add" } }
                        }
                    }
                }
            }
            Ok(_) => p.quiet { "Books come from Audible. To add many at once, use " a href="/add-new/list" { "a list" } "." },
        }
    };
    let tools = html! { span.space {} a.button href="/add-new/list" { "Add a list" } };
    Ok(layout::page(&frame, "/add-new", "Add New", &tools, &body))
}

/// How books are added: the folder, the profile, and whether they are searched.
async fn options(app: &Shared, is_monitored: bool) -> Result<Markup> {
    let roots = folders::all(&app.db).await?;
    let mut profiles: Vec<_> = profiles::all(&app.db).await?.into_values().collect();
    profiles.sort_by_key(|profile| profile.name.to_lowercase());
    let chosen = profiles::default_id(&app.db)
        .await?
        .map(|id| id.to_string())
        .unwrap_or_default();
    let profiles: Vec<(String, String)> = profiles
        .iter()
        .map(|profile| (profile.id.to_string(), profile.name.clone()))
        .collect();
    let root = roots
        .iter()
        .find(|root| root.is_default)
        .or_else(|| roots.first())
        .map(|root| root.path.clone())
        .unwrap_or_default();
    Ok(html! {
        @if roots.len() > 1 { (form::select("root", "Library folder", &root, roots.iter().map(|root| (root.path.as_str(), root.name.as_str())), "")) }
        (form::select("profile", "Quality profile", &chosen, profiles.iter().map(|(id, name)| (id.as_str(), name.as_str())), ""))
        (form::tick("monitored", "Monitor", is_monitored, "Listenarr looks for it, and for better copies later."))
    })
}

fn request(fields: &Fields, metadata: Metadata) -> Request {
    Request {
        metadata,
        monitored: fields.is_ticked("monitored"),
        quality_profile_id: fields.filled("profile").and_then(|id| id.parse().ok()),
        destination_root: fields.filled("root"),
        auto_search: fields.is_ticked("search"),
        ..Request::default()
    }
}

pub async fn one(
    State(app): State<Shared>,
    frame: Frame,
    Path(asin): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let region = catalog::region(&app, Some(&asked.region)).await?;
    let (book, _) = catalog::by_asin(&app, &asin, &region)
        .await?
        .ok_or_else(|| Error::not_found("No shop knows this book."))?;
    let folder = add::destination(&app, &Metadata::from(&book), None, None).await;
    let body = html! {
        article.book {
            (cover(&book))
            div {
                (facts(&book))
                form.settings-form.spaced method="post" action=(format!("/add-new/{asin}")) {
                    input type="hidden" name="region" value=(region);
                    (options(&app, true).await?)
                    (form::tick("search", "Look for it now", false, ""))
                    @match &folder {
                        Ok(folder) => p.quiet { "Its folder will be " code { (folder.display()) } },
                        Err(error) => p.problem { (error.message()) },
                    }
                    div.buttons { button.button.primary { "Add it" } a.button href="/add-new" { "Cancel" } }
                }
                @for paragraph in text::paragraphs(book.description.as_deref().unwrap_or_default()) { p { (paragraph) } }
            }
        }
    };
    Ok(layout::page(
        &frame,
        "/add-new",
        &book.title,
        &html! {},
        &body,
    ))
}

pub async fn add(State(app): State<Shared>, Path(asin): Path<String>, fields: Fields) -> Response {
    let result: Result<Added> = async {
        let region = catalog::region(&app, fields.get("region")).await?;
        let (book, _) = catalog::by_asin(&app, &asin, &region)
            .await?
            .ok_or_else(|| Error::not_found("No shop knows this book."))?;
        add::add(&app, &request(&fields, Metadata::from(&book))).await
    }
    .await;
    match result {
        Ok(Added::New(id)) => done(
            &format!("/audiobooks/{id}"),
            if fields.is_ticked("search") {
                "Added. Listenarr is looking for it."
            } else {
                "Added."
            },
        ),
        Ok(Added::Known(id)) => done(&format!("/audiobooks/{id}"), "You have this book already."),
        Err(error) => problem(&format!("/add-new/{asin}"), &error),
    }
}

pub async fn list(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let list = app.lists.now();
    let count = |wanted: fn(&LineState) -> bool| {
        list.lines.iter().filter(|(_, state)| wanted(state)).count()
    };
    let waiting = count(|state| *state == LineState::Waiting);
    let body = html! {
        @if list.lines.is_empty() {
            section.panel {
                p { "Each book is looked up at Audible and added. Give a CSV file with the columns Title and Author, or ASIN. Series and Number help too. Or write one book in each line, such as an ASIN or \"Title by Author\"." }
                form.settings-form method="post" action="/add-new/list" {
                    div.field { label for="file" { "File" } div { input #file type="file" accept=".csv,.tsv,.txt" data-into="list"; } }
                    (form::area("list", "Books", "", ""))
                    (options(&app, false).await?)
                    div.buttons { button.button.primary name="do" value="start" { "Add them" } a.button href="/add-new" { "Cancel" } }
                }
            }
        } @else {
            div data-live {
                section.panel {
                    p { strong { (list.lines.len() - waiting) " of " (text::count(list.lines.len(), "book", "books")) } " done: "
                        (count(|state| matches!(state, LineState::Added(_)))) " added, "
                        (count(|state| matches!(state, LineState::Known(_)))) " were there already, "
                        (count(|state| matches!(state, LineState::Unsure(_)))) " need you." }
                    progress max=(list.lines.len()) value=(list.lines.len() - waiting) aria-label="Books that are done" {}
                    @if let Some(problem) = &list.problem { p.problem { (problem) } }
                    div.buttons.left {
                        @if list.is_running { (form::action("/add-new/list", "Stop", &[("do", "stop")], None)) }
                        @else if waiting > 0 { (form::action("/add-new/list", "Go on", &[("do", "again")], None)) }
                        @if !list.is_running { (form::action("/add-new/list", "Close this list", &[("do", "clear")], None)) }
                    }
                }
                @if count(|state| matches!(state, LineState::Unsure(_))) > 0 {
                    h2 { "These need you" }
                    div.table { table {
                        thead { tr { th { "Book" } th { "Author" } th { "Why" } th { span.hidden { "Search" } } } }
                        tbody {
                            @for (line, state) in &list.lines {
                                @if let LineState::Unsure(why) = state {
                                    tr {
                                        td { (if line.title.is_empty() { line.asin.as_deref().unwrap_or_default() } else { &line.title }) }
                                        td { (line.author) }
                                        td { (why) }
                                        td { a.button href=(address("/add-new", &[("search", format!("{} {}", line.title, line.author).trim())])) { "Look for it" } }
                                    }
                                }
                            }
                        }
                    } }
                }
            }
        }
    };
    Ok(layout::page(
        &frame,
        "/add-new",
        "Add a list",
        &html! {},
        &body,
    ))
}

pub async fn change_list(State(app): State<Shared>, fields: Fields) -> Response {
    const TO: &str = "/add-new/list";
    match fields.get("do").unwrap_or_default() {
        "stop" => {
            app.lists.stop();
            done(
                TO,
                "Stopped. You can go on later, as long as Listenarr is running.",
            )
        }
        "again" => {
            booklist::again(&app);
            done(TO, "It goes on.")
        }
        "clear" => {
            app.lists.stop();
            app.lists.clear();
            done(TO, "The list is closed. The books that were added stay.")
        }
        _ => {
            let result = async {
                let region = catalog::region(&app, None).await?;
                booklist::start(
                    &app,
                    fields.get("list").unwrap_or_default(),
                    request(&fields, Metadata::default()),
                    region,
                )
            }
            .await;
            finish(TO, result, |count| {
                format!(
                    "{} on this list. You can close this page.",
                    text::count(count, "book is", "books are")
                )
            })
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Which {
    kind: String,
    name: String,
}

impl Which {
    fn kind(&self) -> Kind {
        if self.kind == "series" {
            Kind::Series
        } else {
            Kind::Author
        }
    }

    fn address(&self) -> String {
        address(
            "/collection",
            &[
                (
                    "kind",
                    if self.kind() == Kind::Series {
                        "series"
                    } else {
                        "author"
                    },
                ),
                ("name", &self.name),
            ],
        )
    }
}

/// The number that the library has for an author or a series.
async fn known_number(app: &Shared, kind: Kind, name: &str) -> Result<Option<String>> {
    if kind == Kind::Author {
        return Ok(None);
    }
    Ok(sqlx::query_scalar("SELECT SeriesAsin FROM AudiobookSeriesMemberships WHERE lower(SeriesName) = lower(?) AND trim(coalesce(SeriesAsin, '')) <> '' LIMIT 1")
        .bind(name)
        .fetch_optional(&app.db)
        .await?)
}

/// Every book of an author or a series, whether it is in the library or not.
pub async fn collection(
    State(app): State<Shared>,
    frame: Frame,
    Query(which): Query<Which>,
) -> Result<Markup> {
    let kind = which.kind();
    let word = kind.word().to_lowercase();
    let followed = follow::find(&app, kind, &which.name, None, None).await?;
    let region = match &followed {
        Some(followed) => followed.region.clone(),
        None => catalog::region(&app, None).await?,
    };
    let settings = Settings::load(&app.db).await?;
    let language = followed.as_ref().map_or_else(
        || follow::clean_language(None, &settings.default_search_language),
        |followed| followed.language.clone(),
    );
    let found = async {
        let number = known_number(&app, kind, &which.name).await?;
        let shelf = shelf::load(&app, kind, &which.name, &region, number, false).await?;
        let shelf =
            shelf.ok_or_else(|| Error::not_found(format!("Audible does not know this {word}.")))?;
        let books = shelf::clean(&app, shelf.books, Some(&language)).await?;
        Ok::<_, Error>((shelf.entry, books))
    }
    .await;
    let library = owned(&app).await?;
    let to = which.address();
    let body = html! {
        section.panel {
            @if let Ok((entry, _)) = &found {
                @for paragraph in text::paragraphs(entry.description.as_deref().unwrap_or_default()).iter().take(3) { p { (paragraph) } }
            }
            form.settings-form method="post" action=(to) {
                @if let Some(followed) = &followed {
                    p { strong { "You follow this " (word) "." } " New books are added by themselves."
                        @if let Some(at) = &followed.checked { " Looked at last: " (super::time(&crate::json::date(at))) "." } }
                    @if let Some(error) = &followed.error { p.problem { (error) } }
                    div.buttons.left {
                        button.button name="do" value="sync" { "Add new books now" }
                        button.button name="do" value="stop" data-ask={ "Stop following? The books stay in your library." } { "Stop following" }
                    }
                } @else {
                    p { "Follow this " (word) ", and every book that you do not have is added and searched, and new ones too as soon as they are out." }
                    (form::select("language", "Language", &language, LANGUAGES, ""))
                    (options(&app, true).await?)
                    div.buttons { button.button.primary name="do" value="follow" data-ask={ "Add every book of this " (word) " that you do not have, and look for them?" } { "Follow" } }
                }
            }
        }
        @match &found {
            Err(error) => p.problem.spaced role="alert" { (error.message()) },
            Ok((_, books)) => {
                form.choose method="post" action=(to) {
                    ul.found {
                        @for book in books {
                            @let known = find_owned(&library, book);
                            li {
                                @if known.is_none() { input type="checkbox" name="asin" value=(book.asin) aria-label={ "Choose " (book.title) }; }
                                (cover(book))
                                div.about { (facts(book)) }
                                @if let Some(known) = known { a.button href={ "/audiobooks/" (known.id) } { "In your library" } }
                                @else { a.button href=(address(&format!("/add-new/{}", book.asin), &[("region", &region)])) aria-label={ "Add " (book.title) } { "Add" } }
                            }
                        }
                    }
                    footer.legend {
                        strong { (text::count(books.len(), "book", "books")) }
                        button.button.primary name="do" value="add" { "Add the ticked ones" }
                        label.tick { input type="checkbox" name="monitored" checked; span { "Monitor them" } }
                    }
                }
            }
        }
    };
    let tools = html! {
        span.space {}
        a.button href=(address("/audiobooks", &[(if kind == Kind::Series { "series" } else { "author" }, &which.name)])) { "In your library" }
        form method="post" action=(to) { button.button name="do" value="renew" { "Ask Audible again" } }
    };
    let path = if kind == Kind::Series {
        "/audiobooks?group=series"
    } else {
        "/audiobooks?group=authors"
    };
    Ok(layout::page(&frame, path, &which.name, &tools, &body))
}

pub async fn change_collection(
    State(app): State<Shared>,
    Query(which): Query<Which>,
    fields: Fields,
) -> Response {
    let (kind, to) = (which.kind(), which.address());
    let result: Result<String> = async {
        match fields.get("do").unwrap_or_default() {
            "follow" => {
                let wish = Wish {
                    name: which.name.clone(),
                    asin: known_number(&app, kind, &which.name).await?,
                    language: fields.filled("language"),
                    quality_profile_id: fields.filled("profile").and_then(|id| id.parse().ok()),
                    region: None,
                };
                let followed = follow::start(&app, kind, &wish).await?;
                let app = app.clone();
                tokio::spawn(async move {
                    if let Err(error) = follow::sync(&app, &followed).await {
                        tracing::error!("{}: {}", followed.name, error.message());
                    }
                });
                Ok(
                    "You follow it now. Its books are being added, which takes a moment."
                        .to_owned(),
                )
            }
            "sync" | "stop" => {
                let followed = follow::find(&app, kind, &which.name, None, None)
                    .await?
                    .ok_or_else(|| Error::not_found("You do not follow it."))?;
                if fields.get("do") == Some("stop") {
                    follow::stop(&app, kind, followed.id).await?;
                    return Ok("Not followed any more.".to_owned());
                }
                Ok(follow::sync(&app, &followed).await?.text())
            }
            "renew" => {
                let region = catalog::region(&app, None).await?;
                let number = known_number(&app, kind, &which.name).await?;
                shelf::load(&app, kind, &which.name, &region, number, true).await?;
                Ok("The list is fresh.".to_owned())
            }
            "add" => {
                let asins: Vec<String> = fields.all("asin").filter_map(catalog::asin).collect();
                if asins.is_empty() {
                    return Err(Error::bad("Tick at least one book."));
                }
                let region = catalog::region(&app, None).await?;
                let books = catalog::audible::by_asins(&app.catalog, &asins, &region).await?;
                let (mut added, mut why) = (0, None);
                for book in books {
                    match add::add(&app, &request(&fields, Metadata::from(&book))).await {
                        Ok(Added::New(_)) => added += 1,
                        Ok(Added::Known(_)) => {}
                        Err(error) => why = Some(error.message().to_owned()),
                    }
                }
                let text = format!("{} added.", text::count(added, "book", "books"));
                Ok(why.map_or_else(
                    || text.clone(),
                    |why| format!("{text} Not all of them: {why}"),
                ))
            }
            _ => Err(Error::bad("That cannot be done here.")),
        }
    }
    .await;
    finish(&to, result, |text| text)
}
