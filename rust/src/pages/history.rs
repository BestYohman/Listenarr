//! What happened, the last first.

use std::collections::BTreeMap;

use axum::extract::{Query, State};
use axum::response::Response;
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, address, empty, form, layout, pager, time};
use crate::{
    Shared,
    error::Result,
    forms::{Fields, finish},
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
    sort: String,
    up: bool,
    offset: i64,
}

impl View {
    fn address(&self, changes: &[(&str, &str)]) -> String {
        let (offset, up) = (self.offset.to_string(), if self.up { "true" } else { "" });
        let mut values = [
            ("kind", self.kind.as_str()),
            ("indexer", &self.indexer),
            ("search", &self.search),
            ("sort", &self.sort),
            ("up", up),
            ("offset", &offset),
        ];
        for (name, value) in &mut values {
            if let Some((_, new)) = changes.iter().find(|(known, _)| known == name) {
                *value = new;
            }
        }
        address("/history", &values)
    }

    /// The head of a column, which puts the list in its order, and turns it around the second time.
    fn head(&self, name: &str, label: &str) -> Markup {
        let is_chosen = self.sort == name;
        // Words start with A, and dates with the newest.
        let up = if is_chosen {
            !self.up
        } else {
            !name.is_empty()
        };
        let order = is_chosen.then_some(if self.up { "ascending" } else { "descending" });
        html! {
            th aria-sort=[order] {
                a href=(self.address(&[("sort", name), ("up", if up { "true" } else { "" }), ("offset", "0")])) { (label) @if is_chosen { (if self.up { " ▲" } else { " ▼" }) } }
            }
        }
    }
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
    frame: Frame,
    Query(view): Query<View>,
) -> Result<Markup> {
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
            sort_by: Some(view.sort.clone()),
            sort_direction: Some(if view.up { "asc" } else { "desc" }.to_owned()),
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
        @if page.total > 0 {
            (form::action("/history", "Clear", &[("do", "clear")], Some("Remove the whole history? Your books and downloads stay.")))
        }
    };
    let body = html! {
        @if page.entries.is_empty() {
            (empty(Icon::ClockCounterClockwise, "Nothing here", "No event fits this filter."))
        } @else {
            div.table { table {
                thead { tr { (view.head("eventtype", "Event")) (view.head("book", "Book")) (view.head("title", "Release")) th { "Indexer" } th { "Quality" } (view.head("", "Date")) th { span.hidden { "Remove" } } } }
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
                            td { (form::action("/history", "Remove", &[("id", &entry.id.to_string())], None)) }
                        }
                    }
                }
            } }
        }
        (pager(page.offset, page.limit, page.total, |offset| view.address(&[("offset", &offset.to_string())])))
    };
    Ok(layout::page(&frame, "/history", "History", &tools, &body))
}

pub async fn act(State(app): State<Shared>, fields: Fields) -> Response {
    let result: Result<u64> = async {
        let query = if fields.get("do") == Some("clear") {
            sqlx::query("DELETE FROM History")
        } else {
            sqlx::query("DELETE FROM History WHERE Id = ?").bind(fields.number("id")?)
        };
        Ok(query.execute(&app.db).await?.rows_affected())
    }
    .await;
    finish("/history", result, |count| format!("{count} removed."))
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_events_in_words() {
        assert_eq!(super::name("DownloadFailed"), "Download failed");
        assert_eq!(super::name("Imported"), "Imported");
    }
}
