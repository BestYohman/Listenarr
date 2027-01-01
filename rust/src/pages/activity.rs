//! The queue: what is being downloaded and imported.

use axum::{
    extract::{Path, State},
    response::Response,
};
use maud::{Markup, html};

use super::{Frame, empty, form, layout, time};
use crate::{
    Shared,
    downloads::queue::{self, HowToRemove, Line},
    error::Error,
    forms::{Fields, finish},
    icons::Icon,
    jobs::Job,
    text,
};

fn word(status: &str) -> &'static str {
    match status {
        "queued" => "Waiting",
        "downloading" => "Downloading",
        "paused" => "Paused",
        "completed" => "Downloaded",
        "importblocked" => "Needs you",
        "importing" => "Importing",
        "imported" => "Imported",
        _ => "Failed",
    }
}

fn left(seconds: i64) -> String {
    match seconds {
        ..60 => "less than a minute left".to_owned(),
        60..3600 => format!("{} min left", seconds / 60),
        3600..172_800 => format!("{} h {} min left", seconds / 3600, seconds % 3600 / 60),
        _ => format!("{} days left", seconds / 86_400),
    }
}

fn state(line: &Line) -> Markup {
    html! {
        span.tag.{ "is-" (if line.status == "importblocked" { "no-file" } else if line.status == "downloading" { "downloading" } else { "other" }) } { (word(line.status)) }
        @if line.status == "downloading" || line.status == "paused" {
            progress max="100" value=(format!("{:.1}", line.progress)) aria-label={ "How far " (line.title) " is" } {}
            span.quiet {
                (format!("{:.0} %", line.progress))
                @if line.download_speed > 0 { ", " (text::size(line.download_speed)) "/s" }
                @if let Some(eta) = line.eta { ", " (left(eta)) }
            }
        }
        @if let Some(problem) = &line.error_message { div.why { (problem) } }
    }
}

fn row(line: &Line) -> Markup {
    html! {
        tr {
            td {
                @if let (Some(id), Some(book)) = (line.audiobook_id, &line.book) { a href={ "/audiobooks/" (id) } { (book) } }
                div.quiet { (line.title) }
            }
            td { (state(line)) }
            td { (text::size(line.size)) }
            td {
                (line.download_client)
                @if let Some(indexer) = &line.indexer { div.quiet { (indexer) } }
                @if let Some(seeders) = line.seeders.filter(|_| line.status == "downloading") { div.quiet { (text::count(usize::try_from(seeders).unwrap_or(0), "seeder", "seeders")) } }
            }
            td.date { (time(&line.added_at)) }
            td { @if !line.is_external { a.button href={ "/activity/" (line.id) } aria-label={ "Options for " (line.title) } { "Options" } } }
        }
    }
}

pub async fn show(State(app): State<Shared>, frame: Frame) -> crate::error::Result<Markup> {
    let lines = queue::lines(&app).await?;
    let problems = app.monitor.problems();
    let (waiting, others): (Vec<&Line>, Vec<&Line>) = lines
        .iter()
        .partition(|line| line.status == "importblocked");
    let table = |lines: &[&Line]| {
        html! {
            div.table { table {
                thead { tr { th { "Book" } th { "Status" } th { "Size" } th { "With" } th { "Added" } th { span.hidden { "Options" } } } }
                tbody { @for line in lines { (row(line)) } }
            } }
        }
    };
    let body = html! {
        div data-live {
            @for problem in problems.values() { p.problem { (problem) } }
            @if lines.is_empty() { (empty(Icon::DownloadSimple, "Nothing is being downloaded", "What Listenarr finds shows up here.")) }
            @if !waiting.is_empty() { h2 { "These need you" } (table(&waiting)) }
            @if !others.is_empty() { @if !waiting.is_empty() { h2 { "In progress" } } (table(&others)) }
        }
    };
    let tools = html! {
        span.space {}
        form method="post" action="/activity" { button.button name="do" value="refresh" { "Look again" } }
    };
    Ok(layout::page(&frame, "/activity", "Queue", &tools, &body))
}

pub async fn act(State(app): State<Shared>, _: Fields) -> Response {
    app.jobs.ring(Job::Monitor);
    app.jobs.ring(Job::Import);
    crate::forms::done("/activity", "The download programs are asked now.")
}

pub async fn one(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<String>,
) -> crate::error::Result<Markup> {
    let lines = queue::lines(&app).await?;
    let line = lines
        .iter()
        .find(|line| line.id == id)
        .ok_or_else(|| Error::not_found("This download is no longer in the queue."))?;
    let to = format!("/activity/{id}");
    let body = html! {
        section.panel {
            dl {
                @if let (Some(id), Some(book)) = (line.audiobook_id, &line.book) { dt { "Book" } dd { a href={ "/audiobooks/" (id) } { (book) } } }
                dt { "Release" } dd { (line.title) }
                dt { "Status" } dd { (state(line)) }
                dt { "Size" } dd { (text::size(line.size)) }
                @if let Some(quality) = line.quality.as_deref().filter(|quality| !quality.is_empty()) { dt { "Quality" } dd { (quality) } }
                @if let Some(indexer) = &line.indexer { dt { "Found by" } dd { (indexer) } }
                dt { "Downloaded with" } dd { (line.download_client) }
            }
            @if line.can_be_approved {
                p { "You have this book already. If you allow it, this copy takes the place of yours, which goes to the recycle bin." }
                (form::action(&to, "Allow it", &[("do", "approve")], Some("Let this copy take the place of the one you have?")))
                " "
            }
            @if matches!(line.status, "importblocked" | "completed" | "importing") { (form::action(&to, "Import again", &[("do", "again")], None)) }
        }
        section.panel {
            h2 { "Remove" }
            form.settings-form method="post" action=(to) {
                @if line.download_client_type != crate::downloads::DIRECT {
                    (form::tick("client", "Remove it from the download program too", true, ""))
                    (form::tick("files", "Delete its files there", false, "Only what was downloaded. Your library stays as it is."))
                }
                (form::tick("block", "Never take this release for this book again", false, "It goes on the blocklist, and another one is looked for the next time."))
                div.buttons {
                    button.button.danger name="do" value="remove" { "Remove" }
                    a.button href="/activity" { "Back to the queue" }
                }
            }
        }
    };
    Ok(layout::page(
        &frame,
        "/activity",
        "Download",
        &html! {},
        &body,
    ))
}

pub async fn change(State(app): State<Shared>, Path(id): Path<String>, fields: Fields) -> Response {
    let back = format!("/activity/{id}");
    match fields.get("do").unwrap_or_default() {
        "approve" => finish(
            "/activity",
            queue::import_again(&app, &id, true).await,
            |()| "It is imported now, and takes the place of your copy.".to_owned(),
        ),
        "again" => finish(
            "/activity",
            queue::import_again(&app, &id, false).await,
            |()| "It is tried again.".to_owned(),
        ),
        "remove" => {
            let how = HowToRemove {
                block: fields.is_ticked("block"),
                keep_in_client: !fields.is_ticked("client"),
                with_files: fields.is_ticked("files"),
            };
            let result = queue::remove(&app, &id, how).await;
            finish(
                if result.is_ok() { "/activity" } else { &back },
                result,
                |download| format!("\"{}\" is removed.", download.title),
            )
        }
        _ => finish(
            &back,
            Err::<(), _>(Error::bad("That cannot be done here.")),
            |()| String::new(),
        ),
    }
}
