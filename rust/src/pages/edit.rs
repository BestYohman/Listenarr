//! Changing one book, and removing it.

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use maud::{Markup, html};

use super::{Frame, form, layout};
use crate::{
    App, Shared,
    db::get,
    edit::{self, Change, HowToRemove, IdentifierChange, REGIONS, SeriesChange},
    error::{Error, Result},
    forms::{Fields, done, problem},
    library::{self, Details},
    profiles,
};

/// A series in one line: its name, and the number after a "#".
fn series_line(series: &library::Series) -> String {
    let name = series.name.as_deref().unwrap_or_default();
    series
        .number
        .as_deref()
        .map_or_else(|| name.to_owned(), |number| format!("{name} #{number}"))
}

fn series_of(lines: &[String], known: &[library::Series]) -> Vec<SeriesChange> {
    lines
        .iter()
        .enumerate()
        .map(|(place, line)| {
            let (name, number) = line
                .rsplit_once('#')
                .map_or((line.as_str(), None), |(name, number)| (name, Some(number)));
            let name = name.trim();
            SeriesChange {
                series_name: name.to_owned(),
                series_number: number.map(|number| number.trim().to_owned()),
                // The shop's number of a series is kept with its name.
                series_asin: known
                    .iter()
                    .find(|known| {
                        known
                            .name
                            .as_deref()
                            .is_some_and(|known| known.eq_ignore_ascii_case(name))
                    })
                    .and_then(|known| known.asin.clone()),
                is_primary: place == 0,
            }
        })
        .collect()
}

async fn find(app: &App, id: i64) -> Result<Details> {
    library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("This book is not in your library"))
}

async fn page(app: &App, frame: &Frame, id: i64, book: &Details) -> Result<Markup> {
    let text = |column: &str| book.text(column).unwrap_or_default();
    let lines = |column: &str| book.words(column).unwrap_or_default().join("\n");
    let mut profiles: Vec<_> = profiles::all(&app.db).await?.into_values().collect();
    profiles.sort_by_key(|profile| profile.name.to_lowercase());
    let profiles: Vec<(String, String)> = profiles
        .into_iter()
        .map(|profile| (profile.id.to_string(), profile.name))
        .collect();
    let profile = get::<Option<i64>>(&book.row, "QualityProfileId")
        .map(|id| id.to_string())
        .unwrap_or_default();
    let asin = book.identifiers.iter().find(|item| item.kind == "Asin");
    let series: Vec<String> = if book.series.is_empty() {
        book.text("Series")
            .map(|name| {
                series_line(&library::Series {
                    name: Some(name),
                    number: book.text("SeriesNumber"),
                    ..library::Series::default()
                })
            })
            .into_iter()
            .collect()
    } else {
        book.series.iter().map(series_line).collect()
    };
    let to = format!("/audiobooks/{id}");
    Ok(layout::page(
        frame,
        "/audiobooks/0",
        "Edit",
        &html! {},
        &html! {
            form.settings-form method="post" action={ (to) "/edit" } {
                (form::tick("monitored", "Monitored", get(&book.row, "Monitored"), "Search for this book, and for better copies of it."))
                (form::select("profile", "Quality profile", &profile, profiles.iter().map(|(id, name)| (id.as_str(), name.as_str())), ""))
                (form::text("title", "Title", &text("Title"), ""))
                (form::text("subtitle", "Subtitle", &text("Subtitle"), ""))
                (form::area("authors", "Authors", &lines("Authors"), "One in each line."))
                (form::area("narrators", "Narrators", &lines("Narrators"), "One in each line."))
                (form::area("series", "Series", &series.join("\n"), "One in each line, with its number after a #, such as Harbor Lane #2. The first is the main one."))
                (form::text("published", "Released", &text("PublishedDate"), "Such as 2019-05-04."))
                (form::text("publisher", "Publisher", &text("Publisher"), ""))
                (form::text("language", "Language", &text("Language"), ""))
                (form::text("genres", "Genres", &book.words("Genres").unwrap_or_default().join(", "), ""))
                (form::area("description", "About the book", &crate::text::paragraphs(&text("Description")).join("\n\n"), ""))
                (form::text("asin", "ASIN", asin.map_or("", |asin| &asin.value), "Ten letters and digits. It finds the details and the right release."))
                (form::select("region", "Audible shop", asin.and_then(|asin| asin.region.as_deref()).unwrap_or("us"), REGIONS, ""))
                (form::text("isbn", "ISBN", &book.words("Isbn").unwrap_or_default().join(", "), ""))
                (form::folder("folder", "Folder", &text("BasePath"), "Only change this when you moved the files yourself. To let Listenarr move them, use Organize on the page of the book."))
                (form::buttons(&to, false, None))
            }
        },
    ))
}

pub async fn show(State(app): State<Shared>, frame: Frame, Path(id): Path<i64>) -> Result<Markup> {
    let book = find(&app, id).await?;
    page(&app, &frame, id, &book).await
}

pub async fn save(
    State(app): State<Shared>,
    Path(id): Path<i64>,
    fields: Fields,
) -> Result<Response> {
    let book = find(&app, id).await?;
    let text = |name: &str| fields.get(name).map(str::to_owned);
    let lines = |name: &str| fields.get(name).map(|_| fields.lines(name));
    // What was not touched is not written, so a description keeps its markup.
    let description = text("description").map(|text| text.replace("\r\n", "\n"));
    let was = crate::text::paragraphs(&book.text("Description").unwrap_or_default()).join("\n\n");
    let change = Change {
        title: text("title"),
        subtitle: text("subtitle"),
        authors: lines("authors"),
        narrators: lines("narrators"),
        series_memberships: lines("series").map(|lines| series_of(&lines, &book.series)),
        publish_year: fields
            .filled("published")
            .map(|date| date.chars().take(4).collect()),
        published_date: text("published"),
        publisher: text("publisher"),
        language: text("language"),
        genres: fields.get("genres").map(|_| fields.words("genres")),
        description: description.filter(|description| description.trim() != was.trim()),
        monitored: Some(fields.is_ticked("monitored")),
        quality_profile_id: fields.filled("profile").and_then(|id| id.parse().ok()),
        base_path: fields.filled("folder"),
        ..Change::default()
    };
    let mut identifiers: Vec<IdentifierChange> = book
        .identifiers
        .iter()
        .filter(|item| item.kind == "OpenLibraryId" || item.kind == "Asin" && !item.is_primary)
        .map(|item| IdentifierChange {
            kind: item.kind.to_owned(),
            value: item.value.clone(),
            region: item.region.clone(),
            is_primary: item.is_primary,
            source: Some(item.source.clone()),
        })
        .collect();
    let old = book
        .identifiers
        .iter()
        .find(|item| item.kind == "Asin" && item.is_primary);
    if let Some(value) = fields.filled("asin") {
        identifiers.push(IdentifierChange {
            kind: "Asin".to_owned(),
            source: old
                .filter(|old| old.value.eq_ignore_ascii_case(&value))
                .map(|old| old.source.clone()),
            value,
            region: fields.filled("region"),
            is_primary: true,
        });
    }
    for value in fields.words("isbn") {
        let source = book
            .identifiers
            .iter()
            .find(|item| item.kind == "Isbn" && item.value == value)
            .map(|item| item.source.clone());
        identifiers.push(IdentifierChange {
            kind: "Isbn".to_owned(),
            value,
            source,
            ..IdentifierChange::default()
        });
    }
    let result = async {
        edit::set_identifiers(&app, id, &identifiers).await?;
        edit::change(&app, id, &change).await
    };
    Ok(match result.await {
        Ok(()) => done(&format!("/audiobooks/{id}"), "Saved."),
        Err(error) => problem(&format!("/audiobooks/{id}/edit"), &error),
    })
}

pub async fn ask_remove(
    State(app): State<Shared>,
    frame: Frame,
    Path(id): Path<i64>,
) -> Result<Markup> {
    let book = find(&app, id).await?;
    let title = book.text("Title").unwrap_or_else(|| "this book".to_owned());
    let folder = book.text("BasePath").unwrap_or_default();
    Ok(layout::page(
        &frame,
        "/audiobooks/0",
        "Remove",
        &html! {},
        &html! {
            form.settings-form method="post" action={ "/audiobooks/" (id) "/remove" } {
                p { "Remove " strong { (title) } " from Listenarr?" }
                @if !book.files.is_empty() {
                    label.tick { input type="checkbox" name="files"; span { "Also delete its " (crate::text::count(book.files.len(), "file", "files")) } }
                }
                @if !folder.is_empty() {
                    label.tick { input type="checkbox" name="folder"; span { "Also delete everything else in " code { (folder) } } }
                }
                p.help { "Deleted files do not go to a recycle bin." }
                div.buttons {
                    button.button.danger { "Remove" }
                    a.button href={ "/audiobooks/" (id) } { "Cancel" }
                }
            }
        },
    ))
}

pub async fn remove(State(app): State<Shared>, Path(id): Path<i64>, fields: Fields) -> Response {
    let how = HowToRemove {
        delete_files: fields.is_ticked("files"),
        delete_folder: fields.is_ticked("folder"),
    };
    match edit::remove(&app, id, how).await {
        Ok(removed) => done(
            "/audiobooks",
            match removed.files {
                0 => "The book is removed.".to_owned(),
                files => format!(
                    "The book is removed, with {}.",
                    crate::text::count(files, "file", "files")
                ),
            },
        ),
        Err(error) => problem(&format!("/audiobooks/{id}"), &error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_series_lines() {
        let known = [library::Series {
            name: Some("Harbor Lane".into()),
            asin: Some("B0SER00001".into()),
            ..library::Series::default()
        }];
        let series = series_of(
            &[
                "harbor lane #2".into(),
                "C# for Dummies #3".into(),
                "Tides".into(),
            ],
            &known,
        );
        assert_eq!(series[0].series_asin.as_deref(), Some("B0SER00001"));
        assert!(series[0].is_primary && !series[1].is_primary);
        assert_eq!(
            (
                series[1].series_name.as_str(),
                series[1].series_number.as_deref()
            ),
            ("C# for Dummies", Some("3"))
        );
        assert_eq!(series[2].series_number, None);
    }
}
