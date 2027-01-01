//! Audnexus keeps copies of what Audible says, and answers when Audible does not.

use serde_json::Value;

use super::{Book, Catalog, Genre, InSeries, Person, array, audible::Entry, string};
use crate::error::Result;

fn base(catalog: &Catalog) -> String {
    catalog
        .audnexus
        .clone()
        .unwrap_or_else(|| "https://api.audnex.us".to_owned())
}

fn people(book: &Value, name: &str) -> Vec<Person> {
    array(book, name)
        .filter_map(|person| {
            Some(Person {
                asin: string(person, "asin"),
                name: string(person, "name")?,
            })
        })
        .collect()
}

fn read(book: &Value, region: &str) -> Option<Book> {
    Some(Book {
        asin: string(book, "asin")?,
        title: string(book, "title")?,
        subtitle: string(book, "subtitle"),
        authors: people(book, "authors"),
        narrators: people(book, "narrators"),
        publisher: string(book, "publisherName"),
        description: string(book, "summary").or_else(|| string(book, "description")),
        image: string(book, "image"),
        minutes: book.get("runtimeLengthMin").and_then(Value::as_i64),
        language: string(book, "language"),
        genres: array(book, "genres")
            .filter_map(|genre| {
                Some(Genre {
                    asin: string(genre, "asin"),
                    name: string(genre, "name")?,
                    kind: string(genre, "type"),
                })
            })
            .collect(),
        series: ["seriesPrimary", "seriesSecondary"]
            .iter()
            .filter_map(|name| book.get(name))
            .filter_map(|series| {
                Some(InSeries {
                    asin: string(series, "asin"),
                    name: string(series, "name")?,
                    position: string(series, "position"),
                })
            })
            .collect(),
        explicit: book.get("isAdult").and_then(Value::as_bool),
        released: string(book, "releaseDate").or_else(|| string(book, "copyright")),
        isbn: string(book, "isbn"),
        region: string(book, "region").or_else(|| Some(region.to_owned())),
        format: string(book, "formatType"),
        ..Book::default()
    })
}

pub async fn by_asin(catalog: &Catalog, asin: &str, region: &str) -> Result<Option<Book>> {
    let address = format!(
        "{}/books/{}?region={region}&seedAuthors=1&update=0",
        base(catalog),
        urlencoding::encode(asin)
    );
    Ok(catalog
        .ask(&address)
        .await?
        .as_ref()
        .and_then(|answer| read(answer, region)))
}

pub async fn author(catalog: &Catalog, name: &str, region: &str) -> Result<Option<Entry>> {
    let address = format!(
        "{}/authors?name={}&region={region}",
        base(catalog),
        urlencoding::encode(name)
    );
    let Some(Value::Array(all)) = catalog.ask(&address).await? else {
        return Ok(None);
    };
    let wanted = crate::text::sort_key(name);
    let found = all.iter().find(|author| {
        string(author, "name").is_some_and(|known| crate::text::sort_key(&known) == wanted)
    });
    Ok(found.and_then(|author| {
        Some(Entry {
            asin: string(author, "asin"),
            name: string(author, "name")?,
            image: string(author, "image"),
            description: string(author, "description"),
            position: None,
        })
    }))
}
