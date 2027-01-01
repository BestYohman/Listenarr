//! One book.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use super::{Frame, address, empty, history::happening, layout, library::label, time};
use crate::{
    Shared,
    catalog::add,
    db::get,
    edit::{self, Change},
    error::{Error, Result},
    forms::{Fields, finish},
    history,
    icons::{Icon, icon},
    library::{self, Details},
    profiles,
    quality::{self, Audio},
    scan,
    search::automatic,
    text,
};

fn fact(name: &str, value: Option<String>) -> Markup {
    html! { @if let Some(value) = value.filter(|value| !value.trim().is_empty()) { dt { (name) } dd { (value) } } }
}

fn links(name: &str, kind: &str, values: &[String]) -> Markup {
    html! {
        @if !values.is_empty() {
            dt { (name) }
            dd {
                @for (number, value) in values.iter().enumerate() {
                    @if number > 0 { ", " }
                    a href=(address("/audiobooks", &[(kind, value)])) { (value) }
                }
            }
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn files(book: &Details) -> Markup {
    html! {
        h2 { "Files" }
        @if book.files.is_empty() {
            p.quiet { @if let Some(path) = book.text("FilePath") { (path) } @else { "No files yet." } }
        } @else {
            div.table { table {
                thead { tr { th { "File" } th { "Length" } th { "Size" } th { "Quality" } } }
                tbody {
                    @for file in &book.files {
                        @let path = file.path.as_deref().unwrap_or_default();
                        tr {
                            td title=(path) { (path.rsplit(['/', '\\']).next().unwrap_or(path)) }
                            td { (file.seconds.map(|seconds| text::minutes((seconds / 60.0).round() as i64)).unwrap_or_default()) }
                            td { (file.size.map(text::size).unwrap_or_default()) }
                            td {
                                (file.codec.as_deref().or(file.format.as_deref()).unwrap_or_default().to_uppercase())
                                @if let Some(bitrate) = file.bitrate { " " (bitrate / 1000) " kbps" }
                            }
                        }
                    }
                }
            } }
        }
    }
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
) -> Result<Response> {
    let Some(book) = library::details(&app.db, id).await? else {
        let body = empty(
            Icon::Question,
            "This book is not in your library",
            "It may have been deleted.",
        );
        return Ok((
            StatusCode::NOT_FOUND,
            layout::page(&frame, "/audiobooks/0", "Not found", &html! {}, &body),
        )
            .into_response());
    };
    let profile_id: Option<i64> = get(&book.row, "QualityProfileId");
    let profiles = profiles::all(&app.db).await?;
    let profile = profile_id.and_then(|id| profiles.get(&id));
    let is_downloading: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM Downloads WHERE AudiobookId = ? AND Status IN (0, 1, 2, 5, 9))",
    )
    .bind(id)
    .fetch_one(&app.db)
    .await?;
    let audio: Vec<Audio> = book
        .files
        .iter()
        .map(|file| Audio {
            codec: file.codec.clone(),
            container: file.container.clone(),
            format: file.format.clone(),
            bitrate: file.bitrate,
            path: file.path.clone(),
        })
        .collect();
    let has_file = !audio.is_empty()
        || book
            .text("FilePath")
            .is_some_and(|path| !path.trim().is_empty());
    let status = quality::status(
        is_downloading,
        has_file,
        book.text("Quality").as_deref(),
        profile,
        &audio,
    );
    let events = history::of_book(&app.db, id).await?;
    let facts = history::facts_of(&app.db, &events).await?;
    let is_monitored: bool = get(&book.row, "Monitored");
    let title = book
        .text("Title")
        .unwrap_or_else(|| "Unknown title".to_owned());
    let size: i64 = book.files.iter().filter_map(|file| file.size).sum();
    let series: Vec<(String, Option<String>)> = if book.series.is_empty() {
        book.text("Series")
            .map(|name| (name, book.text("SeriesNumber")))
            .into_iter()
            .collect()
    } else {
        book.series
            .iter()
            .filter_map(|series| Some((series.name.clone()?, series.number.clone())))
            .collect()
    };
    let body = html! {
        article.book {
            div.cover { @if let Some(image) = book.text("ImageUrl") { img src=(image) alt=""; } @else { (icon(Icon::BookOpen)) } }
            div {
                @if let Some(subtitle) = book.text("Subtitle") { p.subtitle { (subtitle) } }
                p.tags {
                    span.tag.{ "is-" (status.name()) } { (label(status)) }
                    span.tag { @if is_monitored { "Monitored" } @else { "Not monitored" } }
                    @if let Some(profile) = profile { span.tag { (profile.name) } }
                    @if size > 0 { span.tag { (text::size(size)) } }
                    @if let Some(minutes) = get::<Option<i64>>(&book.row, "Runtime").filter(|minutes| *minutes > 0) {
                        span.tag { (text::minutes(minutes)) }
                    }
                }
                dl {
                    (links("Author", "author", &book.words("Authors").unwrap_or_default()))
                    (fact("Narrator", book.words("Narrators").map(|names| names.join(", "))))
                    @if !series.is_empty() {
                        dt { "Series" }
                        dd {
                            @for (number, (name, place)) in series.iter().enumerate() {
                                @if number > 0 { ", " }
                                a href=(address("/audiobooks", &[("series", name)])) { (name) }
                                @if let Some(place) = place { " #" (place) }
                            }
                        }
                    }
                    (fact("Released", book.text("PublishedDate").or_else(|| book.text("PublishYear"))))
                    (fact("Publisher", book.text("Publisher")))
                    (fact("Genres", book.words("Genres").map(|genres| genres.join(", "))))
                    (fact("ASIN", book.text("Asin")))
                    (fact("Folder", book.text("BasePath")))
                }
                @for paragraph in text::paragraphs(&book.text("Description").unwrap_or_default()) { p { (paragraph) } }
            }
        }
        (files(&book))
        h2 { "History" }
        @if events.is_empty() { p.quiet { "Nothing has happened yet." } }
        ol.events {
            @for event in &events {
                li { (happening(event, &facts)) span.quiet { (time(&event.at)) } }
            }
        }
    };
    let to = format!("/audiobooks/{id}");
    let tools = html! {
        span.space {}
        div.tools {
            (button(&to, "search", Icon::MagnifyingGlass, "Search"))
            a href={ (to) "/releases" } { (icon(Icon::User)) span { "Choose a release" } }
            (button(&to, "monitor", if is_monitored { Icon::BookmarkFill } else { Icon::Bookmark }, if is_monitored { "Monitored" } else { "Not monitored" }))
            (button(&to, "refresh", Icon::ArrowsClockwise, "Refresh"))
            @if has_file { a href={ (to) "/organize" } { (icon(Icon::FolderOpen)) span { "Organize" } } }
            @else { a href={ (to) "/import" } { (icon(Icon::FolderOpen)) span { "Import files" } } }
            a href={ (to) "/edit" } { (icon(Icon::PencilSimple)) span { "Edit" } }
            a href={ (to) "/remove" } { (icon(Icon::Trash)) span { "Remove" } }
        }
    };
    Ok(layout::page(&frame, "/audiobooks/0", &title, &tools, &body).into_response())
}

fn button(to: &str, act: &str, sign: Icon, label: &str) -> Markup {
    html! {
        form method="post" action=(to) { button name="do" value=(act) { (icon(sign)) span { (label) } } }
    }
}

pub async fn act(State(app): State<Shared>, Path(id): Path<i64>, fields: Fields) -> Response {
    let to = format!("/audiobooks/{id}");
    let result: Result<String> = async {
        match fields.get("do").unwrap_or_default() {
            "monitor" => {
                let was: bool = sqlx::query_scalar("SELECT Monitored FROM Audiobooks WHERE Id = ?")
                    .bind(id)
                    .fetch_one(&app.db)
                    .await?;
                let change = Change {
                    monitored: Some(!was),
                    ..Change::default()
                };
                edit::change(&app, id, &change).await?;
                Ok(if was {
                    "Not monitored any more. It is not searched."
                } else {
                    "Monitored. It is searched, and upgraded."
                }
                .to_owned())
            }
            "search" => Ok(automatic::now(&app, id).await?.text()),
            "refresh" => {
                // The files first, as the shops do not always answer.
                let files = match scan::book(&app, id).await {
                    Ok(scanned) => scanned.text(),
                    Err(error) => error.message().to_owned(),
                };
                let details = match add::refresh(&app, id).await {
                    Ok((_, source)) => format!("The details are fresh from {source}."),
                    Err(error) => error.message().to_owned(),
                };
                Ok(format!("{details} {files}"))
            }
            _ => Err(Error::bad("That cannot be done here.")),
        }
    }
    .await;
    finish(&to, result, |text| text)
}

/// For other programs: looks at the folder of a book again.
pub async fn scan_now(
    State(app): State<Shared>,
    Path(id): Path<i64>,
) -> Result<axum::Json<serde_json::Value>> {
    let scanned = scan::book(&app, id).await?;
    Ok(axum::Json(
        serde_json::json!({ "message": scanned.text(), "scannedPath": null, "found": scanned.added, "created": scanned.added, "removed": scanned.gone }),
    ))
}
