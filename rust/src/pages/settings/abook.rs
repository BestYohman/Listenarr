//! How abook.link and NZBKing are doing, with everything that can be set for them.

use axum::{extract::State, response::Response};
use maud::{Markup, html};

use super::super::{Frame, form, layout, time};
use crate::{
    App, Shared,
    abook::{
        budget::BOOK_REST,
        nzbking::{self, Account},
    },
    dates::{self, Moment},
    error::{Error, Result},
    forms::{Fields, done, finish},
};

const PAGE: &str = "/settings/abook";

fn at(at: Moment) -> Markup {
    time(&crate::json::date(&dates::stored(at.0)))
}

/// A few lines on the page of the indexers.
pub fn section(app: &App) -> Markup {
    let usage = app.abook.budget.usage(Moment::now());
    html! {
        section.panel {
            h2 { "abook.link" }
            p {
                (usage.unlocks_today) " of " (usage.most_unlocks_a_day) " unlocks and "
                (usage.requests_today) " of " (usage.most_requests_a_day) " requests in the last 24 hours."
            }
            @if let Some(problem) = &usage.problem { p.problem { (problem) } }
            p { a.button href=(PAGE) { "Limits, NZBKing and books that were not found" } }
        }
    }
}

pub async fn show(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let abook = &app.abook;
    let usage = abook.budget.usage(Moment::now());
    let king = abook.nzbking.status();
    let is_on = crate::abook::indexer(&app.db).await?.is_some();
    let latest = abook.schedule.latest();
    let missing = abook.not_found.current();
    let first = abook.first.items();
    let body = html! {
        section.panel {
            h2 { "Looking books up" }
            dl.facts {
                dt { "Searching by itself" } dd { @if is_on { "On" } @else { "Off. Switch it on in its indexer." } }
                dt { "Unlocks" } dd { (usage.unlocks_today) " of " (usage.most_unlocks_a_day) " in 24 hours" }
                dt { "Requests" } dd { (usage.requests_today) " of " (usage.most_requests_a_day) " in 24 hours" }
                dt { "Looked up" } dd { (crate::text::count(usage.books_looked_up, "book", "books")) " in " (BOOK_REST.as_secs() / 86_400) " days" }
                @if let Some(next) = abook.schedule.next() { dt { "Next book" } dd { (at(next)) } }
                @if !first.is_empty() { dt { "Before all others" } dd { (crate::text::count(first.len(), "book", "books")) " from the list of failed ones" } }
                @if let Some(until) = usage.paused_until { dt { "Resting until" } dd { (at(until)) } }
            }
            @if let Some(problem) = &usage.problem { p.problem { (problem) } }
            p.quiet {
                "Books are looked up one at a time, 20 to 60 minutes apart, and never right after midnight. \
                 A book is looked up once in 30 days, and only when no other indexer has it."
            }
            @if is_on { (form::action(PAGE, "Get one book now", &[("do", "next")], None)) }
        }
        @if !latest.is_empty() {
            section.panel {
                h2 { "The last books" }
                ul.plain { @for outcome in &latest { li { strong { (outcome.title) } " " (outcome.result) " " span.quiet { (at(outcome.at)) } } } }
            }
        }
        section.panel {
            h2 { "NZBKing" }
            p { "Finds books on Usenet that the open sites do not have. Listenarr signs in with your account." }
            @if let Some(problem) = &king.problem { p.problem { (problem) } }
            @if king.has_feed_key {
                p.quiet {
                    (king.searches_today) " of " (king.most_searches_a_day) " searches and " (king.downloads_today) " of "
                    (king.most_downloads_a_day) " NZB files in 24 hours. About " (king.searches_left) " searches are left on your key."
                }
            }
            form.settings-form method="post" action=(PAGE) {
                (form::secret("key", "Feed key", king.has_feed_key, "From your account page there."))
                (form::text("name", "Name", &king.user_name, ""))
                (form::secret("password", "Password", king.has_password, ""))
                div.buttons {
                    button.button.primary name="do" value="save" { "Save" }
                    button.button name="do" value="test" { "Save and test" }
                }
            }
        }
        section.panel {
            h2 { "Files that were not found" }
            p { "These were unlocked, but no site had their files. Keep the passwords to yourself." }
            @if missing.is_empty() { p.quiet { "None." } } @else {
                @for item in &missing {
                    details.fold {
                        summary { (item.title) " " span.quiet { (at(item.at)) } }
                        dl.facts {
                            dt { "Search string" } dd { code { (item.search_string) } }
                            @if item.searched_for != item.search_string { dt { "Searched for" } dd { code { (item.searched_for) } } }
                            @if let Some(password) = &item.password { dt { "Password" } dd { code { (password) } } }
                            dt { "Result" } dd { (item.report) }
                        }
                        (form::action(PAGE, "Forget", &[("do", "forget"), ("id", &item.id.to_string())], None))
                    }
                }
                (form::action(PAGE, "Forget all", &[("do", "forget-all")], Some("Forget all search strings and passwords of this list?")))
            }
        }
    };
    Ok(layout::page(
        &frame,
        "/settings/indexers",
        "abook.link",
        &html! {},
        &body,
    ))
}

pub async fn save(State(app): State<Shared>, fields: Fields) -> Response {
    let account = || Account {
        feed_key: fields.filled("key"),
        user_name: fields.filled("name"),
        password: fields.filled("password"),
    };
    match fields.get("do").unwrap_or_default() {
        "next" => {
            app.abook.schedule.ask_now();
            done(
                PAGE,
                "The next book is looked up within a minute, unless a limit is reached.",
            )
        }
        "forget" => {
            let result = fields
                .number("id")
                .map(|id| app.abook.not_found.forget(Some(id)));
            finish(PAGE, result, |()| "Forgotten.".to_owned())
        }
        "forget-all" => {
            app.abook.not_found.forget(None);
            done(PAGE, "The list is empty.")
        }
        "test" => {
            app.abook.nzbking.save(&account());
            let problem = nzbking::find_problem(&app).await;
            let result = problem.map_or(Ok(()), |problem| Err(Error::bad(problem)));
            finish(PAGE, result, |()| {
                "NZBKing works. Listenarr can search it and sign in.".to_owned()
            })
        }
        _ => {
            app.abook.nzbking.save(&account());
            done(PAGE, "Saved.")
        }
    }
}
