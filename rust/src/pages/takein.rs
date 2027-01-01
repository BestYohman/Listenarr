//! Taking in files that are there already: from the library folders, and from the two watched ones.

use axum::{
    extract::{Path, Query, State},
    response::Response,
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, address, empty, form, layout, time};
use crate::{
    Shared, catalog, dates,
    dates::Moment,
    edit::REGIONS,
    error::{Error, Result},
    forms::{Fields, done, finish},
    icons::{Icon, icon},
    jobs::Job,
    scan,
    settings::Upgrades,
    text,
    watched::{Line, Which},
};

const PAGE: &str = "/library-import";

fn when(at: Option<Moment>) -> Markup {
    html! { @if let Some(at) = at { p.quiet { "Looked at last: " (time(&crate::json::date(&dates::stored(at.0)))) } } }
}

fn watched(
    app: &Shared,
    which: Which,
    title: &str,
    folder: Option<&std::path::Path>,
    help: &str,
) -> Markup {
    let report = app.watches.report(which);
    let row = |line: &Line| {
        html! {
            tr {
                td { (line.name) }
                td { (line.message) }
                td { @if let Some(id) = &line.choose_id {
                    a.button href=(address(&format!("{PAGE}/choose/{id}"), &[("search", format!("{} {}", line.title.as_deref().unwrap_or_default(), line.author.as_deref().unwrap_or_default()).trim())])) { "Choose the book" }
                } }
            }
        }
    };
    html! {
        h2 { (title) }
        @match folder {
            None => p.quiet { (help) " " a href="/settings/general#importing" { "Choose the folder" } },
            Some(folder) => {
                p.quiet { (folder.display()) }
                @if let Some(problem) = &report.problem { p.problem { (problem) } }
                (when(report.checked_at))
                @if report.items.is_empty() { p { "Nothing is waiting there." } }
                @else { div.table { table {
                    thead { tr { th { "Files" } th { "What happens" } th { span.hidden { "Choose" } } } }
                    tbody { @for line in &report.items { (row(line)) } }
                } } }
            }
        }
    }
}

pub async fn show(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let upgrades = Upgrades::load(&app);
    let report = app.scans.report();
    let body = html! {
        div data-live {
            h2.first { "Files in your library without a book" }
            @if let Some(problem) = &report.problem { p.problem { (problem) } }
            (when(report.at))
            @if report.is_running { p { "Listenarr is looking through your library folders." } }
            @else if report.at.is_none() { p { "Listenarr looks through your library folders once a day. Press \"Look now\" to do it at once." } }
            @else if report.strays.is_empty() { (empty(Icon::CheckCircle, "Every file belongs to a book", "Nothing has to be taken in.")) }
            @else {
                p { (text::count(report.strays.len(), "folder has", "folders have")) " files that no book has." }
                div.buttons.left { (form::action(PAGE, "Find the books", &[("do", "find")], Some("Look each one up at Audible and take in the ones that are sure? The files stay where they are, and the books are not monitored."))) }
                div.table { table {
                    thead { tr { th { "Folder" } th { "Files" } th { "Size" } th { "What is known" } th { span.hidden { "Choose" } } } }
                    tbody {
                        @for stray in report.strays.iter().take(500) {
                            tr {
                                td title=(stray.folder.path.display()) { (stray.folder.path.display()) }
                                td { (stray.folder.audio.len()) }
                                td { (text::size(i64::try_from(stray.folder.size).unwrap_or(0))) }
                                td { (stray.message) }
                                td { a.button href=(address(&format!("{PAGE}/take/{}", stray.id), &[("search", stray.folder.names.last().map_or("", String::as_str))])) { "Choose the book" } }
                            }
                        }
                    }
                } }
            }
            @if !report.gone.is_empty() {
                h2 { "Books whose files are gone" }
                p { "Open a book and press Refresh when its files are really gone. It is then missing, and searched again when it is monitored." }
                ul.plain { @for (id, title) in report.gone.iter().take(200) { li { a href={ "/audiobooks/" (id) } { (title) } } } }
            }
            (watched(&app, Which::Drop, "Automatic import folder", upgrades.auto_import().as_deref(), "Any book that you drop into a folder can be added, named and put into your library."))
            (watched(&app, Which::Failed, "Folder for failed books", upgrades.watched().as_deref(), "Books that are missing can be taken from a folder that you download into by hand."))
        }
    };
    let tools = html! {
        span.space {}
        form method="post" action=(PAGE) { button.button name="do" value="look" { "Look now" } }
        a.button href="/add-new/list" { "Add a list" }
    };
    Ok(layout::page(&frame, PAGE, "Library Import", &tools, &body))
}

pub async fn act(State(app): State<Shared>, fields: Fields) -> Response {
    if fields.get("do") == Some("find") {
        scan::take_in_all(&app);
        return done(
            PAGE,
            "Listenarr is looking the books up. This page shows how it goes.",
        );
    }
    for job in [Job::Scan, Job::Watched, Job::Dropped] {
        app.jobs.ring(job);
    }
    done(PAGE, "Listenarr is looking.")
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    search: String,
    region: String,
}

/// Books to choose from, for a folder that it is not sure which one it is.
async fn choices(
    app: &Shared,
    frame: &Frame,
    to: &str,
    name: &str,
    asked: &Asked,
) -> Result<Markup> {
    let region = catalog::region(app, Some(&asked.region)).await?;
    let found = if asked.search.trim().is_empty() {
        Ok(Vec::new())
    } else {
        catalog::search(app, &asked.search, &region, None).await
    };
    let body = html! {
        p { a href=(PAGE) { "Back" } }
        p { "Which book is " strong { (name) } "?" }
        form.filters.left action=(to) role="search" {
            label.grow { span.hidden { "Title, author or ASIN" } input type="search" name="search" value=(asked.search); }
            label { "Shop " select name="region" { @for (code, name) in REGIONS { option value=(code) selected[code == region] { (name) } } } }
            button.button { "Search" }
        }
        @match &found {
            Err(error) => p.problem { (error.message()) },
            Ok(books) => {
                @if books.is_empty() { p { "No book was found. Try other words, or the ASIN from the page of the book at Audible." } }
                ul.found {
                    @for book in books {
                        li {
                            div.cover { @if let Some(image) = &book.image { img src=(image) alt="" loading="lazy" referrerpolicy="no-referrer"; } @else { (icon(Icon::BookOpen)) } }
                            div.about {
                                strong { (book.title) }
                                div { (book.author()) }
                                div.quiet {
                                    "Read by " (book.narrators.iter().map(|narrator| narrator.name.as_str()).collect::<Vec<_>>().join(", ")) ". "
                                    @if let Some(minutes) = book.minutes { (text::minutes(minutes)) "." }
                                }
                            }
                            form method="post" action=(to) {
                                input type="hidden" name="asin" value=(book.asin);
                                input type="hidden" name="region" value=(region);
                                button.button.primary aria-label={ "Choose " (book.title) } { "This one" }
                            }
                        }
                    }
                }
            }
        }
    };
    Ok(layout::page(
        frame,
        PAGE,
        "Choose the book",
        &html! {},
        &body,
    ))
}

pub async fn choose(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let report = app.watches.report(Which::Drop);
    let line = report
        .items
        .iter()
        .find(|item| item.choose_id.as_deref() == Some(id.as_str()))
        .ok_or_else(|| Error::not_found("This one is no longer waiting for a choice."))?;
    choices(
        &app,
        &frame,
        &format!("{PAGE}/choose/{id}"),
        &line.name,
        &asked,
    )
    .await
}

pub async fn chosen(State(app): State<Shared>, Path(id): Path<String>, fields: Fields) -> Response {
    let result = app.watches.choose(
        &id,
        fields.get("asin").unwrap_or_default(),
        fields.get("region").unwrap_or("us"),
    );
    app.jobs.ring(Job::Dropped);
    finish(PAGE, result, |()| {
        "Thank you. It is added and imported now.".to_owned()
    })
}

pub async fn take(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let stray = scan::stray(&app, &id)?;
    choices(
        &app,
        &frame,
        &format!("{PAGE}/take/{id}"),
        &stray.folder.path.to_string_lossy(),
        &asked,
    )
    .await
}

pub async fn taken(State(app): State<Shared>, Path(id): Path<String>, fields: Fields) -> Response {
    let result = async {
        let stray = scan::stray(&app, &id)?;
        let asin = fields
            .get("asin")
            .and_then(catalog::asin)
            .ok_or_else(|| Error::bad("This is not an ASIN."))?;
        let region = catalog::region(&app, fields.get("region")).await?;
        let (book, _) = catalog::by_asin(&app, &asin, &region)
            .await?
            .ok_or_else(|| Error::not_found("No shop knows this book."))?;
        scan::take_in(&app, &stray, &book, false).await?;
        Ok(book.title)
    }
    .await;
    finish(PAGE, result, |title| {
        format!("\"{title}\" is in your library. Its files stayed where they were.")
    })
}
