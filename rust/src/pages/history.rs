//! What happened, the last first.

use std::collections::BTreeMap;

use axum::{
    Extension,
    extract::{Query, State},
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, address, empty, layout, pager, time};
use crate::{
    Shared,
    auth::Visitor,
    error::Result,
    history::{self, Entry, Facts, Filter},
    icons::{Icon, icon},
};

const PAGE: i64 = 50;

/// The events of one kind go together in the filter.
const KINDS: [(&str, &str, &str); 7] = [
    ("", "All", ""),
    ("grabbed", "Grabbed", "Grabbed"),
    ("imported", "Imported", "Imported"),
    ("upgraded", "Upgraded", "ReleaseUpgraded"),
    ("failed", "Failed", "DownloadFailed,ImportFailed"),
    ("skipped", "Skipped", "QualitySkipped,FileSkipped"),
    ("deleted", "Deleted", "Deleted"),
];

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct View {
    kind: String,
    indexer: String,
    search: String,
    offset: i64,
}

fn sign(entry: &Entry) -> Icon {
    match (entry.event.as_str(), entry.outcome) {
        (_, "Failed") => Icon::WarningCircle,
        ("Grabbed", _) => Icon::DownloadSimple,
        ("ReleaseUpgraded", _) => Icon::ArrowCircleUp,
        ("Deleted", _) => Icon::Trash,
        ("Added", _) => Icon::Plus,
        (_, "Skipped") => Icon::SkipForward,
        (_, "Succeeded") => Icon::CheckCircle,
        _ => Icon::Info,
    }
}

/// "DownloadFailed" as "Download failed".
pub fn name(event: &str) -> String {
    let mut name = String::new();
    for letter in event.chars() {
        if letter.is_uppercase() && !name.is_empty() {
            name.push(' ');
            name.extend(letter.to_lowercase());
        } else {
            name.push(letter);
        }
    }
    name
}

fn from<'a>(entry: &Entry, facts: &'a BTreeMap<String, Facts>) -> Option<&'a Facts> {
    facts.get(&entry.download_id.as_ref()?.to_uppercase())
}

/// One event on the page of its book.
pub fn happening(entry: &Entry, facts: &BTreeMap<String, Facts>) -> Markup {
    html! {
        (icon(sign(entry)))
        div {
            strong { (name(&entry.event)) }
            @if let Some(indexer) = from(entry, facts).and_then(|facts| facts.indexer.as_ref()) { " from " (indexer) }
            @if let Some(title) = &entry.source_title { div { (title) } }
            @if let Some(message) = entry.error.as_ref().or(entry.message.as_ref()) { div.quiet { (message) } }
        }
    }
}

pub async fn show(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
    Query(view): Query<View>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let events = KINDS
        .iter()
        .find(|(kind, ..)| *kind == view.kind)
        .map_or("", |(.., events)| events);
    let page = history::page(
        &app.db,
        &Filter {
            limit: Some(PAGE),
            offset: Some(view.offset),
            event_types: Some(events.to_owned()),
            indexer: Some(view.indexer.clone()),
            search: Some(view.search.clone()),
            ..Filter::default()
        },
    )
    .await?;
    let facts = history::facts_of(&app.db, &page.entries).await?;
    let indexers = history::indexer_names(&app.db).await?;
    let tools = html! {
        form.filters {
            label { span { "Event" } select name="kind" {
                @for (kind, label, _) in KINDS { option value=(kind) selected[kind == view.kind] { (label) } }
            } }
            label { span { "Indexer" } select name="indexer" {
                option value="" { "All" }
                @for indexer in &indexers { option value=(indexer) selected[*indexer == view.indexer] { (indexer) } }
            } }
            label { span { "Search" } input type="search" name="search" value=(view.search); }
            button.button type="submit" { "Show" }
        }
    };
    let body = html! {
        @if page.entries.is_empty() {
            (empty(Icon::ClockCounterClockwise, "Nothing here", "No event fits this filter."))
        } @else {
            div.table { table {
                thead { tr { th { "Event" } th { "Book" } th { "Release" } th { "Indexer" } th { "Quality" } th { "Date" } } }
                tbody {
                    @for entry in &page.entries {
                        @let facts = from(entry, &facts);
                        tr {
                            td.event.{ "was-" (entry.outcome.to_lowercase()) } { (icon(sign(entry))) (name(&entry.event)) }
                            td {
                                @let title = entry.book_title.as_deref().unwrap_or("Unknown book");
                                @if let Some(id) = entry.book_id { a href={ "/audiobooks/" (id) } { (title) } } @else { (title) }
                            }
                            td {
                                (entry.source_title.as_deref().unwrap_or_default())
                                @if let Some(message) = entry.error.as_ref().or(entry.message.as_ref()) { div.quiet { (message) } }
                            }
                            td { (facts.and_then(|facts| facts.indexer.as_deref()).unwrap_or_default()) }
                            td { (facts.and_then(|facts| facts.quality.as_deref()).unwrap_or_default()) }
                            td.date { (time(&entry.at)) }
                        }
                    }
                }
            } }
        }
        (pager(page.offset, page.limit, page.total, |offset| address("/history", &[
            ("kind", &view.kind),
            ("indexer", &view.indexer),
            ("search", &view.search),
            ("offset", &offset.to_string()),
        ])))
    };
    Ok(layout::page(&frame, "/history", "History", &tools, &body))
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_events_in_words() {
        assert_eq!(super::name("DownloadFailed"), "Download failed");
        assert_eq!(super::name("Imported"), "Imported");
    }
}
