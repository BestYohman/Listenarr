//! How this program is doing, and what it is.

use axum::{
    extract::{Query, State},
    response::Response,
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, form, layout, time};
use crate::{
    Shared, dates,
    dates::Moment,
    disk,
    error::{Error, Result},
    folders,
    forms::{Fields, finish},
    health, jobs, logs,
    system::{self, VERSION},
    text, update,
};

fn at(at: Option<Moment>) -> Markup {
    html! { @if let Some(at) = at { (time(&crate::json::date(&dates::stored(at.0)))) } }
}

fn bytes(bytes: u64) -> String {
    text::size(i64::try_from(bytes).unwrap_or(i64::MAX))
}

pub async fn status(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let info = system::info(&app).await?;
    let problems = health::problems(&app).await?;
    let roots = folders::all(&app.db).await?;
    let body = html! {
        section.panel {
            h2 { "Health" }
            @if problems.is_empty() { p { "Everything is fine." } }
            @else { ul.health { @for problem in &problems { li.bad[problem.is_error] { a href=(problem.link) { (problem.message) } } } } }
        }
        section.panel {
            h2 { "Disk space" }
            div.table { table {
                thead { tr { th { "Folder" } th { "Free" } th { "Size" } th { span.hidden { "Used" } } } }
                tbody {
                    @for root in &roots {
                        @let room = disk::room(root.folder());
                        tr {
                            td { (root.path) }
                            @if let Some((free, total)) = room {
                                td { (bytes(free)) }
                                td { (bytes(total)) }
                                td { progress max=(total) value=(total - free.min(total)) aria-label={ "Used space of " (root.name) } {} }
                            } @else { td colspan="3" { "Cannot be reached" } }
                        }
                    }
                }
            } }
        }
        section.panel {
            h2 { "This program" }
            dl {
                dt { "Version" } dd { "Rust " (VERSION) }
                dt { "Memory" } dd { (info.memory.map_or_else(|| "Unknown".to_owned(), bytes)) }
                dt { "Running for" } dd { (info.uptime) }
                dt { "System" } dd { (info.system) }
                dt { "Database" } dd { (text::size(info.database)) }
                dt { "Settings" } dd { (app.config.root().join("config").display()) }
            }
        }
        @if !app.look {
            section.panel {
                h2 { "Tasks" }
                div.table data-live { table {
                    thead { tr { th { "Task" } th { "Last" } th { "Next" } th { span.hidden { "Start" } } } }
                    tbody {
                        @for job in jobs::ALL {
                            @let state = app.jobs.state(job);
                            tr {
                                td { (job.name()) @if let Some(problem) = &state.problem { div.why { (problem) } } }
                                td.date { (at(state.last)) }
                                td.date { @if state.is_running { "Running" } @else { (at(state.next)) } }
                                td { @if !job.is_quiet() { (form::action("/system", "Start now", &[("job", job.key())], None)) } }
                            }
                        }
                    }
                } }
            }
        }
    };
    Ok(layout::page(&frame, "/system", "Status", &html! {}, &body))
}

pub async fn start(State(app): State<Shared>, fields: Fields) -> Response {
    let job = jobs::ALL
        .into_iter()
        .find(|job| Some(job.key()) == fields.get("job") && !job.is_quiet());
    let result = job.ok_or_else(|| Error::bad("There is no such task."));
    finish("/system", result, |job| {
        app.jobs.ring(job);
        format!("\"{}\" is starting.", job.name())
    })
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    level: String,
    search: String,
}

pub async fn log(State(app): State<Shared>, frame: Frame, Query(asked): Query<Asked>) -> Markup {
    let lines = logs::lines(&asked.level, &asked.search, 500);
    let body = html! {
        form.filters.left action="/logs" role="search" {
            label { "Show " select name="level" {
                @for (value, name) in [("", "Everything"), ("warning", "Warnings and errors"), ("error", "Only errors")] { option value=(value) selected[value == asked.level] { (name) } }
            } }
            label { "With " input type="search" name="search" value=(asked.search); }
            button.button { "Show" }
        }
        @if lines.is_empty() { p { "No line fits." } }
        @else { div.table data-live { table.log {
            thead { tr { th { "Time" } th { "Kind" } th { "What happened" } } }
            tbody { @for line in &lines { tr.{ "log-" (line.level.to_lowercase()) } { td.date { (time(&crate::json::date(&line.at))) } td { (line.level) } td { (line.message) } } } }
        } } }
        h2 { "Files" }
        @let files = logs::files();
        @if files.is_empty() { p.quiet { "No log is kept in files here." } }
        ul.plain { @for (name, size) in &files { li { a href={ "/api/v1/system/logs/download?file=" (name) } { (name) } " " span.quiet { (bytes(*size)) } } } }
    };
    let _ = app;
    layout::page(&frame, "/logs", "Log Files", &html! {}, &body)
}

/// The list of changes, which only has headings, points, bold words and links.
fn written(text: &str) -> Markup {
    fn words(text: &str) -> Markup {
        static MARK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"\*\*([^*]+)\*\*|\[([^\]]+)\]\((https://[^)\s]+)\)").unwrap()
        });
        let mut last = 0;
        let mut parts = Vec::new();
        for found in MARK.captures_iter(text) {
            let whole = found.get(0).map_or(0..0, |whole| whole.range());
            parts.push(html! { (text[last..whole.start]) });
            parts.push(match (found.get(1), found.get(2), found.get(3)) {
                (Some(bold), ..) => html! { strong { (bold.as_str()) } },
                (_, Some(name), Some(to)) => html! { a href=(to.as_str()) { (name.as_str()) } },
                _ => html! {},
            });
            last = whole.end;
        }
        html! { @for part in &parts { (part) } (text[last..]) }
    }
    html! {
        @for part in text.split("\n\n").map(str::trim).filter(|part| !part.is_empty()) {
            @if let Some(title) = part.strip_prefix("## ") { h3 { (title) } }
            @else if part.starts_with("# ") {}
            @else if part.starts_with("- ") { ul.points { @for point in part.lines().filter_map(|line| line.strip_prefix("- ")) { li { (words(point)) } } } }
            @else { p { (words(part)) } }
        }
    }
}

pub async fn updates(State(app): State<Shared>, frame: Frame) -> Markup {
    let state = app.updates.state();
    let newer = update::newer(&state);
    let body = html! {
        section.panel data-live {
            dl {
                dt { "Installed" } dd { "Build " (VERSION) }
                @if let Some(latest) = &state.latest { dt { "Newest" } dd { a href=(update::page_of(latest.build)) { "Build " (latest.build) } } }
                @if state.checked.is_some() { dt { "Looked for it" } dd { (at(state.checked)) } }
            }
            @if let Some(doing) = &state.doing { p.worked { (doing) } }
            @if let Some(problem) = &state.problem { p.problem { (problem) } }
            @if let Some((text, is_problem)) = update::last() { @if is_problem { p.problem { (text) } } @else { p { (text) } } }
            @if update::build().is_none() { p { "This copy was not made by the builds of this version, so it cannot be compared with them." } }
            @else if let Some(release) = newer {
                p { strong { "Build " (release.build) " is there." } }
                @if update::can_install() { (form::action("/system/updates", "Install it", &[("do", "install")], Some("Listenarr restarts with the new build. Downloads go on meanwhile."))) " " }
            } @else if state.checked.is_some() { p { "This is the newest build." } }
            (form::action("/system/updates", "Look for a new build", &[("do", "check")], None))
        }
        section.panel {
            form.settings-form method="post" action="/system/updates" {
                (form::tick("automatic", "Install new builds by themselves", update::is_automatic(&app), "Only when nothing is being imported. If a new build does not start, the old one comes back."))
                div.buttons { button.button.primary name="do" value="save" { "Save" } }
            }
        }
    };
    layout::page(&frame, "/system/updates", "Updates", &html! {}, &body)
}

pub async fn update(State(app): State<Shared>, fields: Fields) -> Response {
    const TO: &str = "/system/updates";
    match fields.get("do").unwrap_or_default() {
        "check" => finish(TO, update::check(&app).await, |()| {
            "Looked for a new build.".to_owned()
        }),
        "install" => {
            tokio::spawn(async move {
                if let Err(error) = update::install(&app).await {
                    tracing::error!("The update did not work: {}", error.message());
                }
            });
            finish(TO, Ok(()), |()| {
                "The new build is being installed. This page shows how it goes.".to_owned()
            })
        }
        _ => finish(
            TO,
            update::set_automatic(&app, fields.is_ticked("automatic")),
            |()| "Saved.".to_owned(),
        ),
    }
}

pub async fn about(frame: Frame) -> Result<Markup> {
    let body = html! {
        section.panel {
            dl {
                dt { "Version" } dd { "Rust, build " (VERSION) }
                dt { "Source code" } dd { a href="https://github.com/BestYohman/Listenarr/tree/rust/rust" { "BestYohman/Listenarr" } }
                dt { "License" } dd { a href="https://www.gnu.org/licenses/agpl-3.0.html" { "GNU AGPL, version 3 or later" } }
            }
        }
        section.panel { h2 { "What's new" } (written(include_str!("../../WHATS-NEW.md"))) }
    };
    Ok(layout::page(
        &frame,
        "/system/about",
        "About",
        &html! {},
        &body,
    ))
}
