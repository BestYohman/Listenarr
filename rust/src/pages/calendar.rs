//! Books by the day that they come out.

use std::collections::BTreeMap;

use axum::extract::{Query, State};
use maud::{Markup, html};
use serde::Deserialize;
use time::{Date, Month, OffsetDateTime};

use super::{Frame, layout, library::label};
use crate::{
    Shared,
    error::Result,
    icons::{Icon, icon},
    library::{self, Book},
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    /// Such as "2027-01".
    month: String,
}

fn read(text: &str) -> Option<(i32, Month)> {
    let (year, month) = text.split_once('-')?;
    Some((
        year.parse()
            .ok()
            .filter(|year| (1900..2200).contains(year))?,
        Month::try_from(month.parse::<u8>().ok()?).ok()?,
    ))
}

fn address(year: i32, month: Month) -> String {
    format!("/calendar?month={year}-{:02}", u8::from(month))
}

pub async fn show(
    State(app): State<Shared>,
    frame: Frame,
    Query(asked): Query<Asked>,
) -> Result<Markup> {
    let today = OffsetDateTime::now_utc().date();
    let (year, month) = read(&asked.month).unwrap_or((today.year(), today.month()));
    let start = format!("{year}-{:02}-", u8::from(month));
    let books = library::all(&app.db).await?;
    let mut days: BTreeMap<u8, Vec<&Book>> = BTreeMap::new();
    for book in &books {
        let day = book
            .published_date
            .as_deref()
            .and_then(|date| date.strip_prefix(&start))
            .and_then(|day| day.get(..2)?.parse().ok());
        if let Some(day) = day {
            days.entry(day).or_default().push(book);
        }
    }
    let first = Date::from_calendar_date(year, month, 1)
        .map_or(0, |first| first.weekday().number_days_from_monday());
    let count = month.length(year);
    let cells: Vec<Option<u8>> = std::iter::repeat_n(None, usize::from(first))
        .chain((1..=count).map(Some))
        .collect();
    let before = if month == Month::January {
        (year - 1, Month::December)
    } else {
        (year, month.previous())
    };
    let after = if month == Month::December {
        (year + 1, Month::January)
    } else {
        (year, month.next())
    };
    let body = html! {
        div.table { table.calendar {
            thead { tr { @for day in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] { th { (day) } } } }
            tbody {
                @for week in cells.chunks(7) {
                    tr {
                        @for day in week {
                            @match day {
                                None => td {},
                                Some(day) => td.today[(year, month, *day) == (today.year(), today.month(), today.day())].full[days.contains_key(day)] {
                                    span.day { (day) }
                                    @for book in days.get(day).into_iter().flatten() {
                                        a.{ "is-" (book.status.name()) } href={ "/audiobooks/" (book.id) } title=(label(book.status)) { (book.title()) }
                                    }
                                },
                            }
                        }
                        @for _ in week.len()..7 { td {} }
                    }
                }
            }
        } }
        @if days.is_empty() { p.quiet { "No book of your library came or comes out this month." } }
    };
    let tools = html! {
        span.space {}
        a.button href=(address(before.0, before.1)) rel="prev" { (icon(Icon::CaretLeft)) span.hidden { "The month before" } }
        a.button href="/calendar" { "Today" }
        a.button href=(address(after.0, after.1)) rel="next" { (icon(Icon::CaretRight)) span.hidden { "The month after" } }
    };
    Ok(layout::page(
        &frame,
        "/calendar",
        &format!("{month} {year}"),
        &tools,
        &body,
    ))
}
