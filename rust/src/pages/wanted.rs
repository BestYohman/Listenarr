//! Books that are missing, and ones that could be better.

use axum::{extract::State, response::Response};
use maud::{Markup, html};

use super::{
    Frame, empty, layout,
    library::{label, names_of_series},
    time,
};
use crate::{
    Shared,
    error::{Error, Result},
    forms::{Fields, finish},
    icons::Icon,
    library::{self, Book},
    quality::Status,
    search::automatic,
    text,
};

fn list(path: &str, books: &[Book], nothing: &str) -> Markup {
    html! {
        @if books.is_empty() { (empty(Icon::Heart, nothing, "There is nothing to look for.")) }
        @else {
            form.choose method="post" action=(path) {
            p.choosing {
                strong { (text::count(books.len(), "book", "books")) }
                button.button #choose-all type="button" { "All" }
                button.button.primary name="do" value="search" { "Search for the ticked ones" }
                button.button name="do" value="all" data-ask="Search for all of them? They are searched one after the other, which can take hours." { "Search for all" }
            }
            div.table { table {
                thead { tr { th { span.hidden { "Choose" } } th { "Book" } th { "Author" } th { "Series" } th { "Status" } th { "Added" } } }
                tbody {
                    @for book in books {
                        tr {
                            td { input type="checkbox" name="id" value=(book.id) aria-label={ "Choose " (book.title()) }; }
                            td { a href={ "/audiobooks/" (book.id) } { (book.title()) } }
                            td { (book.author()) }
                            td {
                                @if let Some((name, number)) = names_of_series(book).next() {
                                    (name) @if let Some(number) = number { " #" (number) }
                                }
                            }
                            td { span.tag.{ "is-" (book.status.name()) } { (label(book.status)) } }
                            td.date { @if let Some(added) = &book.added { (time(added)) } }
                        }
                    }
                }
            } }
            }
        }
    }
}

pub async fn search(State(app): State<Shared>, uri: axum::http::Uri, fields: Fields) -> Response {
    let is_cutoff = uri.path().ends_with("cutoff");
    let to = if is_cutoff {
        "/wanted/cutoff"
    } else {
        "/wanted"
    };
    let result = async {
        let ids = if fields.get("do") == Some("all") {
            books(&app, is_cutoff)
                .await?
                .iter()
                .map(|book| book.id)
                .collect()
        } else {
            fields.numbers("id")
        };
        if ids.is_empty() {
            return Err(Error::bad("Tick at least one book."));
        }
        let count = ids.len();
        automatic::several(&app, ids);
        Ok(count)
    }
    .await;
    finish(to, result, |count| {
        format!(
            "Listenarr is looking for {}. The queue shows what it finds.",
            text::count(count, "book", "books")
        )
    })
}

async fn books(app: &Shared, is_cutoff: bool) -> Result<Vec<Book>> {
    let mut books = library::all(&app.db).await?;
    books.retain(|book| {
        if is_cutoff {
            book.monitored && book.status == Status::Mismatch
        } else {
            book.wanted
        }
    });
    Ok(books)
}

pub async fn missing(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let books = books(&app, false).await?;
    Ok(layout::page(
        &frame,
        "/wanted",
        "Missing",
        &html! {},
        &list("/wanted", &books, "No book is missing"),
    ))
}

pub async fn cutoff(State(app): State<Shared>, frame: Frame) -> Result<Markup> {
    let books = books(&app, true).await?;
    Ok(layout::page(
        &frame,
        "/wanted/cutoff",
        "Cutoff Unmet",
        &html! {},
        &list("/wanted/cutoff", &books, "Every book is good enough"),
    ))
}
