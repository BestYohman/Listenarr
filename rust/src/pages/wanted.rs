//! Books that are missing, and ones that could be better.

use axum::{Extension, extract::State};
use maud::{Markup, html};

use super::{
    Frame, empty, layout,
    library::{label, names_of_series},
    time,
};
use crate::{
    Shared,
    auth::Visitor,
    error::Result,
    icons::Icon,
    library::{self, Book},
    quality::Status,
    text,
};

fn list(books: &[Book], nothing: &str) -> Markup {
    html! {
        @if books.is_empty() { (empty(Icon::Heart, nothing, "There is nothing to look for.")) }
        @else {
            p.quiet { (text::count(books.len(), "book", "books")) }
            div.table { table {
                thead { tr { th { "Book" } th { "Author" } th { "Series" } th { "Status" } th { "Added" } } }
                tbody {
                    @for book in books {
                        tr {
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

pub async fn missing(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let mut books = library::all(&app.db).await?;
    books.retain(|book| book.wanted);
    Ok(layout::page(
        &frame,
        "/wanted",
        "Missing",
        &html! {},
        &list(&books, "No book is missing"),
    ))
}

pub async fn cutoff(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let mut books = library::all(&app.db).await?;
    books.retain(|book| book.monitored && book.status == Status::Mismatch);
    Ok(layout::page(
        &frame,
        "/wanted/cutoff",
        "Cutoff Unmet",
        &html! {},
        &list(&books, "Every book is good enough"),
    ))
}
