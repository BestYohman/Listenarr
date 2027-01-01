//! Releases that are not downloaded again.

use axum::{
    Extension,
    extract::{Query, State},
};
use maud::{Markup, html};

use super::{Frame, address, empty, layout, pager, time};
use crate::{
    Shared,
    auth::Visitor,
    blocklist::{self, Filter},
    error::Result,
    icons::Icon,
    text,
};

pub async fn show(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
    Query(filter): Query<Filter>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let page = blocklist::page(&app.db, &filter).await?;
    let search = filter.search.as_deref().unwrap_or_default();
    let tools = html! {
        form.filters {
            label { span { "Search" } input type="search" name="search" value=(search); }
            button.button type="submit" { "Show" }
        }
    };
    let body = html! {
        @if page.records.is_empty() {
            (empty(Icon::Prohibit, "Nothing here", "No blocked release fits."))
        } @else {
            div.table { table {
                thead { tr { th { "Book" } th { "Release" } th { "Size" } th { "Date" } } }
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
