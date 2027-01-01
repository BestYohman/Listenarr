//! The library, by book, author or series.

use std::collections::BTreeMap;

use axum::{
    Extension,
    extract::{Query, State},
};
use maud::{Markup, html};
use serde::Deserialize;

use super::{Frame, address, empty, layout};
use crate::{
    Shared,
    auth::Visitor,
    error::Result,
    icons::{Icon, icon},
    library::{self, Book},
    quality::Status,
    text,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct View {
    group: String,
    search: String,
    show: String,
    sort: String,
    author: String,
    series: String,
}

pub fn label(status: Status) -> &'static str {
    match status {
        Status::Downloading => "Downloading",
        Status::NoFile => "Missing",
        Status::Mismatch => "Below Cutoff",
        Status::Match => "Downloaded",
    }
}

const SHOWS: [(&str, &str); 6] = [
    ("", "All"),
    ("monitored", "Monitored"),
    ("unmonitored", "Unmonitored"),
    ("missing", "Missing"),
    ("below", "Below Cutoff"),
    ("downloaded", "Downloaded"),
];
const SORTS: [(&str, &str); 4] = [
    ("", "Title"),
    ("author", "Author"),
    ("added", "Date added"),
    ("published", "Release date"),
];

impl View {
    fn matches(&self, book: &Book) -> bool {
        let is_shown = match self.show.as_str() {
            "monitored" => book.monitored,
            "unmonitored" => !book.monitored,
            "missing" => book.wanted,
            "below" => book.status == Status::Mismatch,
            "downloaded" => matches!(book.status, Status::Mismatch | Status::Match),
            _ => true,
        };
        let authors = || book.authors.iter().flatten();
        is_shown
            && (self.author.is_empty()
                || authors().any(|author| text::sort_key(author) == text::sort_key(&self.author)))
            && (self.series.is_empty()
                || names_of_series(book)
                    .any(|(name, _)| text::sort_key(name) == text::sort_key(&self.series)))
            && text::sort_key(&self.search).split_whitespace().all(|word| {
                let all = authors()
                    .chain(book.narrators.iter().flatten())
                    .map(String::as_str)
                    .chain(names_of_series(book).map(|(name, _)| name))
                    .chain([book.title()])
                    .map(text::sort_key);
                all.into_iter().any(|text| text.contains(word))
            })
    }

    fn sort(&self, books: &mut [Book]) {
        // Newest first, and books without a date last.
        let newest = |date: &Option<String>| std::cmp::Reverse(date.clone());
        match self.sort.as_str() {
            _ if !self.series.is_empty() => {
                let number = |book: &Book| {
                    names_of_series(book)
                        .find(|(name, _)| text::sort_key(name) == text::sort_key(&self.series))
                        .and_then(|(_, number)| series_number(number?))
                };
                books.sort_by(|a, b| {
                    let key = |book| number(book).unwrap_or(f64::MAX);
                    key(a)
                        .total_cmp(&key(b))
                        .then_with(|| text::title_key(a.title()).cmp(&text::title_key(b.title())))
                });
            }
            "author" => books.sort_by_cached_key(|book| {
                (
                    text::sort_key(&book.author()),
                    text::title_key(book.title()),
                )
            }),
            "added" => books.sort_by_cached_key(|book| newest(&book.added)),
            "published" => books.sort_by_cached_key(|book| {
                newest(
                    &book
                        .published_date
                        .clone()
                        .or_else(|| book.publish_year.clone()),
                )
            }),
            _ => books.sort_by_cached_key(|book| text::title_key(book.title())),
        }
    }

    fn address(&self, changes: &[(&str, &str)]) -> String {
        let mut values: Vec<(&str, &str)> = vec![
            ("group", &self.group),
            ("author", &self.author),
            ("series", &self.series),
            ("search", &self.search),
            ("show", &self.show),
            ("sort", &self.sort),
        ];
        for (name, value) in changes {
            if let Some(known) = values.iter_mut().find(|(known, _)| known == name) {
                known.1 = value;
            }
        }
        address("/audiobooks", &values)
    }
}

/// A book can be in more than one series. Older books only name one, in their own fields.
pub fn names_of_series(book: &Book) -> impl Iterator<Item = (&str, Option<&str>)> {
    let own = book
        .series
        .as_deref()
        .filter(|_| book.memberships.is_empty())
        .map(|name| (name, book.series_number.as_deref()));
    book.memberships
        .iter()
        .filter_map(|series| Some((series.name.as_deref()?, series.number.as_deref())))
        .chain(own)
        .filter(|(name, _)| !name.trim().is_empty())
}

/// "2", "2.5" and "2-3" all start with a number.
fn series_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let end = text
        .find(|letter: char| !letter.is_ascii_digit() && letter != '.')
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

fn cover(image: Option<&str>) -> Markup {
    html! {
        div.cover {
            @if let Some(image) = image { img src=(image) alt="" loading="lazy" decoding="async"; }
            @else { (icon(Icon::BookOpen)) }
        }
    }
}

fn card(book: &Book) -> Markup {
    html! {
        li {
            a.card.{ "is-" (book.status.name()) } href={ "/audiobooks/" (book.id) } {
                (cover(book.image.as_deref()))
                span.words {
                    strong { (book.title()) }
                    span { (book.author()) }
                    span.hidden { (label(book.status)) @if !book.monitored { ", not monitored" } }
                }
            }
        }
    }
}

fn legend(books: &[Book]) -> Markup {
    let monitored = books.iter().filter(|book| book.monitored).count();
    let missing = books.iter().filter(|book| book.wanted).count();
    html! {
        footer.legend {
            strong { (text::count(books.len(), "book", "books")) }
            strong { (monitored) " monitored" }
            strong { (missing) " missing" }
            @for status in [Status::Downloading, Status::NoFile, Status::Mismatch, Status::Match] {
                span { span.dot.{ "is-" (status.name()) } {} (label(status)) }
            }
        }
    }
}

fn choices(
    title: &str,
    sign: Icon,
    name: &str,
    current: &str,
    all: &[(&str, &str)],
    view: &View,
) -> Markup {
    let chosen = all
        .iter()
        .find(|(value, _)| *value == current)
        .map_or("All", |(_, label)| label);
    html! {
        details.choices {
            summary { (icon(sign)) span { (title) ": " (chosen) } }
            ul {
                @for (value, label) in all {
                    li { a href=(view.address(&[(name, value)])) aria-current=[(*value == current).then_some("true")] { (label) } }
                }
            }
        }
    }
}

struct Group {
    books: usize,
    have: usize,
    image: Option<String>,
}

/// Authors or series, each with its books.
fn groups(books: &[Book], by: impl Fn(&Book) -> Vec<String>) -> Vec<(String, Group)> {
    let mut groups: BTreeMap<String, (String, Group)> = BTreeMap::new();
    for book in books {
        for name in by(book) {
            let (_, group) = groups.entry(text::title_key(&name)).or_insert_with(|| {
                (
                    name,
                    Group {
                        books: 0,
                        have: 0,
                        image: None,
                    },
                )
            });
            group.books += 1;
            group.have += usize::from(matches!(book.status, Status::Match | Status::Mismatch));
            if group.image.is_none() {
                group.image.clone_from(&book.image);
            }
        }
    }
    groups.into_values().collect()
}

fn group_list(groups: &[(String, Group)], name: &str) -> Markup {
    html! {
        ul.cards {
            @for (title, group) in groups {
                li {
                    a.card.{ "is-" (if group.have == group.books { "quality-match" } else { "no-file" }) }
                        href=(address("/audiobooks", &[(name, title)])) {
                        (cover(group.image.as_deref()))
                        span.words {
                            strong { (title) }
                            span { (group.have) " of " (text::count(group.books, "book", "books")) }
                        }
                    }
                }
            }
        }
    }
}

pub async fn show(
    State(app): State<Shared>,
    Extension(visitor): Extension<Visitor>,
    Query(view): Query<View>,
) -> Result<Markup> {
    let frame = Frame::of(&app, visitor).await?;
    let all = library::all(&app.db).await?;
    let is_empty = all.is_empty();
    let mut books: Vec<Book> = all.into_iter().filter(|book| view.matches(book)).collect();
    view.sort(&mut books);
    let is_group = view.author.is_empty()
        && view.series.is_empty()
        && matches!(view.group.as_str(), "authors" | "series");
    let title = match (
        view.author.as_str(),
        view.series.as_str(),
        view.group.as_str(),
    ) {
        ("", "", "authors") => "Authors",
        ("", "", "series") => "Series",
        ("", "", _) => "Audiobooks",
        ("", series, _) => series,
        (author, ..) => author,
    };
    let body = if is_empty {
        empty(
            Icon::BookOpen,
            "Your library is empty",
            "Books you add in the current version show up here.",
        )
    } else if books.is_empty() {
        empty(
            Icon::Funnel,
            "No book fits",
            "Try another filter or search.",
        )
    } else if is_group && view.group == "authors" {
        group_list(
            &groups(&books, |book| book.authors.clone().unwrap_or_default()),
            "author",
        )
    } else if is_group {
        group_list(
            &groups(&books, |book| {
                names_of_series(book)
                    .map(|(name, _)| name.to_owned())
                    .collect()
            }),
            "series",
        )
    } else {
        html! { ul.cards { @for book in &books { (card(book)) } } (legend(&books)) }
    };
    let tools = html! {
        @if !view.search.is_empty() {
            a.button href=(view.address(&[("search", "")])) { "Search: " (view.search) span.hidden { ". Clear" } " ×" }
        }
        span.space {}
        (choices("Filter", Icon::Funnel, "show", &view.show, &SHOWS, &view))
        @if !is_group && view.series.is_empty() {
            (choices("Sort", Icon::SortAscending, "sort", &view.sort, &SORTS, &view))
        }
    };
    let path = match view.group.as_str() {
        "authors" => "/audiobooks?group=authors",
        "series" => "/audiobooks?group=series",
        _ if !view.author.is_empty() => "/audiobooks?group=authors",
        _ if !view.series.is_empty() => "/audiobooks?group=series",
        _ => "/audiobooks",
    };
    Ok(layout::page(&frame, path, title, &tools, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_number_in_a_series() {
        for (text, expected) in [
            ("2", Some(2.0)),
            ("2.5", Some(2.5)),
            ("10-12", Some(10.0)),
            ("Prequel", None),
            ("", None),
        ] {
            assert_eq!(series_number(text), expected, "{text}");
        }
    }
}
