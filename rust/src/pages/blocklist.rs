//! Releases that are not downloaded again.

use axum::extract::{Query, State};
use axum::response::Response;
use maud::{Markup, html};

use super::{Frame, address, empty, form, layout, pager, time};
use crate::{
    Shared,
    blocklist::{self, Filter},
    error::Result,
    forms::{Fields, finish},
    icons::Icon,
    text,
};

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Query(filter): Query<Filter>,
) -> Result<Markup> {
    let page = blocklist::page(&app.db, &filter).await?;
    let search = filter.search.as_deref().unwrap_or_default();
    let tools = html! {
        form.filters {
            label { span { "Search" } input type="search" name="search" value=(search); }
            button.button type="submit" { "Show" }
        }
        @if page.total > 0 {
            (form::action("/blocklist", "Remove all", &[("do", "all")], Some("Allow every blocked release again?")))
        }
    };
    let body = html! {
        @if page.records.is_empty() {
            (empty(Icon::Prohibit, "Nothing here", "No blocked release fits."))
        } @else {
            div.table { table {
                thead { tr { th { "Book" } th { "Release" } th { "Size" } th { "Date" } th { span.hidden { "Remove" } } } }
                tbody {
                    @for blocked in &page.records {
                        tr {
                            td {
                                @if let Some(title) = &blocked.book_title { a href={ "/audiobooks/" (blocked.book_id) } { (title) } }
                                @else { "Book is gone" }
                            }
                            td { (blocked.title) div.quiet { (blocked.reason) } }
                            td { (blocked.size.map(text::size).unwrap_or_default()) }
                            td.date { (time(&blocked.at)) }
                            td { (form::action("/blocklist", "Allow again", &[("id", &blocked.id.to_string())], None)) }
                        }
                    }
                }
            } }
        }
        (pager(page.offset, page.limit, page.total, |offset| {
            address("/blocklist", &[("search", search), ("offset", &offset.to_string())])
        }))
    };
    Ok(layout::page(
        &frame,
        "/blocklist",
        "Blocklist",
        &tools,
        &body,
    ))
}

pub async fn act(State(app): State<Shared>, fields: Fields) -> Response {
    let result: Result<u64> = async {
        if fields.get("do") == Some("all") {
            return Ok(sqlx::query("DELETE FROM BlockedReleases")
                .execute(&app.db)
                .await?
                .rows_affected());
        }
        blocklist::remove(&app.db, &fields.numbers("id")).await
    }
    .await;
    finish("/blocklist", result, |count| {
        format!(
            "{} can be downloaded again.",
            text::count(usize::try_from(count).unwrap_or(0), "release", "releases")
        )
    })
}
