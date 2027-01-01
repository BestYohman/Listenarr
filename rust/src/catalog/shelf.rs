//! Every book of an author or a series. What was found is kept in the database, as the C# version does.

use serde::{Deserialize, Serialize};
use sqlx::Row;

use super::{
    Book, Genre, InSeries, Owned, Person, audible, audible::Entry, audnexus, language, owned,
};
use crate::{
    App, dates,
    db::get,
    error::{Error, Result},
    text::sort_key,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Author,
    Series,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Author => "Author",
            Self::Series => "Series",
        }
    }

    /// Where its shelf is kept.
    fn table(self) -> &'static str {
        match self {
            Self::Author => "AuthorCacheEntries",
            Self::Series => "SeriesCacheEntries",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub entry: Entry,
    pub books: Vec<Book>,
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct KeptSeries {
    asin: Option<String>,
    name: Option<String>,
    position: Option<String>,
}

/// A book in the form of `CachedAuthorCatalogBook`.
#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Kept {
    asin: Option<String>,
    title: String,
    subtitle: Option<String>,
    authors: Vec<String>,
    image_url: Option<String>,
    runtime: Option<i64>,
    language: Option<String>,
    publisher: Option<String>,
    narrators: Vec<String>,
    genres: Vec<String>,
    series: Option<String>,
    series_number: Option<String>,
    series_entries: Option<Vec<KeptSeries>>,
    published_date: Option<String>,
    isbn: Option<String>,
    link: Option<String>,
    metadata_source: Option<String>,
}

fn names(people: &[Person]) -> Vec<String> {
    people.iter().map(|person| person.name.clone()).collect()
}

fn people(names: Vec<String>) -> Vec<Person> {
    names
        .into_iter()
        .filter(|name| !name.trim().is_empty())
        .map(|name| Person { asin: None, name })
        .collect()
}

impl From<&Book> for Kept {
    fn from(book: &Book) -> Self {
        let main = book.series.first();
        Self {
            asin: Some(book.asin.clone()),
            title: book.title.clone(),
            subtitle: book.subtitle.clone(),
            authors: names(&book.authors),
            image_url: book.image.clone(),
            runtime: book.minutes,
            language: book.language.clone(),
            publisher: book.publisher.clone(),
            narrators: names(&book.narrators),
            genres: book.genres.iter().map(|genre| genre.name.clone()).collect(),
            series: main.map(|series| series.name.clone()),
            series_number: main.and_then(|series| series.position.clone()),
            series_entries: Some(
                book.series
                    .iter()
                    .map(|series| KeptSeries {
                        asin: series.asin.clone(),
                        name: Some(series.name.clone()),
                        position: series.position.clone(),
                    })
                    .collect(),
            ),
            published_date: book.released.clone(),
            isbn: book.isbn.clone(),
            link: Some(book.link()),
            metadata_source: Some("Audible".to_owned()),
        }
    }
}

impl Kept {
    fn book(self, region: &str) -> Book {
        let all = self.series_entries.unwrap_or_default();
        let mut series: Vec<InSeries> = all
            .into_iter()
            .filter_map(|series| {
                Some(InSeries {
                    asin: series.asin,
                    name: series.name?,
                    position: series.position,
                })
            })
            .collect();
        if let (true, Some(name)) = (series.is_empty(), self.series) {
            series.push(InSeries {
                asin: None,
                name,
                position: self.series_number,
            });
        }
        Book {
            asin: self.asin.unwrap_or_default(),
            title: self.title,
            subtitle: self.subtitle,
            authors: people(self.authors),
            image: self.image_url,
            minutes: self.runtime,
            language: self.language,
            publisher: self.publisher,
            narrators: people(self.narrators),
            genres: self
                .genres
                .into_iter()
                .map(|name| Genre {
                    asin: None,
                    name,
                    kind: None,
                })
                .collect(),
            series,
            released: self.published_date,
            isbn: self.isbn,
            region: Some(region.to_owned()),
            ..Book::default()
        }
    }
}

/// Only letters, digits and single spaces, in small letters. As `NormalizeAuthorCacheKey`.
fn key(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|letter| letter.is_alphanumeric() || letter.is_whitespace())
        .collect();
    clean
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

async fn kept(app: &App, kind: Kind, name: &str, region: &str) -> Result<Option<Shelf>> {
    let (table, word) = (kind.table(), kind.word());
    let row = sqlx::query(&format!(
        "SELECT * FROM {table} WHERE {word}NameNormalized = ? AND Region = ?"
    ))
    .bind(key(name))
    .bind(region)
    .fetch_optional(&app.db)
    .await?;
    Ok(row.map(|row| Shelf {
        entry: Entry {
            asin: row.get(format!("{word}Asin").as_str()),
            name: row.get(format!("{word}Name").as_str()),
            image: get(&row, "ImageUrl"),
            description: get(&row, "Description"),
            position: None,
        },
        books: serde_json::from_str::<Vec<Kept>>(
            &get::<Option<String>>(&row, "CatalogBooks").unwrap_or_default(),
        )
        .unwrap_or_default()
        .into_iter()
        .map(|book| book.book(region))
        .collect(),
    }))
}

async fn keep(app: &App, kind: Kind, name: &str, region: &str, shelf: &Shelf) -> Result<()> {
    let (table, word) = (kind.table(), kind.word());
    let books: Vec<Kept> = shelf.books.iter().map(Kept::from).collect();
    sqlx::query(&format!(
        "INSERT INTO {table} ({word}Name, {word}NameNormalized, {word}Asin, Region, ImageUrl, Description, CatalogBooks, CreatedAt, UpdatedAt, LastFetchedAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?8)
         ON CONFLICT ({word}NameNormalized, Region) DO UPDATE SET {word}Name = ?1, {word}Asin = ?3, ImageUrl = COALESCE(?5, ImageUrl),
            Description = COALESCE(?6, Description), CatalogBooks = ?7, UpdatedAt = ?8, LastFetchedAt = ?8"
    ))
    .bind(if shelf.entry.name.trim().is_empty() { name } else { &shelf.entry.name })
    .bind(key(name))
    .bind(&shelf.entry.asin)
    .bind(region)
    .bind(&shelf.entry.image)
    .bind(&shelf.entry.description)
    .bind(serde_json::to_string(&books)?)
    .bind(dates::now())
    .execute(&app.db)
    .await?;
    Ok(())
}

async fn fetch_author(
    app: &App,
    name: &str,
    region: &str,
    asin: Option<String>,
) -> Result<Option<Shelf>> {
    let catalog = &app.catalog;
    let found = match asin {
        Some(asin) => Some(Entry {
            asin: Some(asin),
            name: name.to_owned(),
            ..Entry::default()
        }),
        None => match audible::authors(catalog, name, region)
            .await?
            .into_iter()
            .find(|entry| entry.asin.is_some())
        {
            Some(found) => Some(found),
            None => audnexus::author(catalog, name, region).await?,
        },
    };
    let Some(mut entry) = found else {
        return Ok(None);
    };
    let asin = entry.asin.clone().unwrap_or_default();
    // A picture and some words are nice to have, but nothing depends on them.
    if let Ok(Some(more)) = audible::author(catalog, &asin, region).await {
        entry = Entry {
            asin: entry.asin,
            ..more
        };
    }
    let wanted = sort_key(name);
    let mut books: Vec<Book> = Vec::new();
    let mut pages = 10;
    let mut page = 1;
    while page <= pages {
        let (found, total) = audible::search(
            catalog,
            &[("author", name)],
            "BestSellers",
            page,
            50,
            region,
        )
        .await?;
        pages = pages.min(total.div_ceil(50));
        let is_last = found.len() < 50;
        for book in found {
            let is_theirs = book.authors.iter().any(|author| {
                author
                    .asin
                    .as_deref()
                    .is_some_and(|known| known.eq_ignore_ascii_case(&asin))
                    || sort_key(&author.name) == wanted
            });
            if is_theirs && !book.is_podcast() && !books.iter().any(|known| known.asin == book.asin)
            {
                books.push(book);
            }
        }
        if is_last {
            break;
        }
        page += 1;
    }
    Ok(Some(Shelf { entry, books }))
}

async fn fetch_series(
    app: &App,
    name: &str,
    region: &str,
    asin: Option<String>,
) -> Result<Option<Shelf>> {
    let asin = match asin {
        Some(asin) => Some(asin),
        None => audible::all_series(&app.catalog, name, region)
            .await?
            .into_iter()
            .find_map(|entry| entry.asin),
    };
    let Some(asin) = asin else { return Ok(None) };
    let Some((mut entry, mut books)) = audible::series(&app.catalog, &asin, region).await? else {
        return Ok(None);
    };
    books.truncate(500);
    for book in &mut books {
        // The series of this shelf counts first, whatever else a book is in.
        let place = book.series.iter().position(|series| {
            series
                .asin
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(&asin))
        });
        let place = place.or_else(|| {
            book.series
                .iter()
                .position(|series| sort_key(&series.name) == sort_key(&entry.name))
        });
        if let Some(place) = place {
            let main = book.series.remove(place);
            book.series.insert(0, main);
        }
    }
    entry.image = entry
        .image
        .or_else(|| books.iter().find_map(|book| book.image.clone()));
    Ok(Some(Shelf { entry, books }))
}

/// `known` is a number that the library has for it already.
pub async fn load(
    app: &App,
    kind: Kind,
    name: &str,
    region: &str,
    known: Option<String>,
    is_fresh: bool,
) -> Result<Option<Shelf>> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::bad(format!("{} name is required", kind.word())));
    }
    let kept = kept(app, kind, name, region).await?;
    if let (false, Some(shelf)) = (
        is_fresh,
        kept.as_ref().filter(|shelf| !shelf.books.is_empty()),
    ) {
        return Ok(Some(shelf.clone()));
    }
    let asin = kept
        .as_ref()
        .and_then(|shelf| shelf.entry.asin.clone())
        .or(known)
        .filter(|asin| !asin.trim().is_empty());
    let fetched = match kind {
        Kind::Author => fetch_author(app, name, region, asin).await,
        Kind::Series => fetch_series(app, name, region, asin).await,
    };
    match fetched {
        Ok(Some(shelf)) if !shelf.books.is_empty() || kept.is_none() => {
            keep(app, kind, name, region, &shelf).await?;
            Ok(Some(shelf))
        }
        // An old list is better than none.
        Ok(_) => Ok(kept),
        Err(error) => match kept.filter(|shelf| !shelf.books.is_empty() && !is_fresh) {
            Some(shelf) => Ok(Some(shelf)),
            None => Err(error),
        },
    }
}

fn digits(title: &str) -> Vec<String> {
    title
        .split(|letter: char| !letter.is_numeric())
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn letters(text: &str) -> String {
    sort_key(text)
        .chars()
        .filter(|letter| letter.is_alphanumeric())
        .collect()
}

fn letters_of(people: &[Person]) -> Vec<String> {
    let mut all: Vec<String> = people
        .iter()
        .map(|person| letters(&person.name))
        .filter(|name| !name.is_empty())
        .collect();
    all.sort();
    all.dedup();
    all
}

/// Whether both have the same number in a series that both are in. Nothing when they share none.
fn same_place(a: &Book, b: &Book) -> Option<bool> {
    let mut places = a.series.iter().flat_map(|one| {
        b.series
            .iter()
            .filter(move |other| {
                letters(&one.name) == letters(&other.name) && !letters(&one.name).is_empty()
            })
            .filter_map(move |other| {
                Some(one.position.as_ref()?.trim() == other.position.as_ref()?.trim())
            })
    });
    let first = places.next()?;
    Some(first && places.all(|same| same))
}

/// Shops sell the same recording more than once.
fn is_same_recording(a: &Book, b: &Book) -> bool {
    let (Some(one), Some(other)) = (
        a.minutes.filter(|minutes| *minutes > 0),
        b.minutes.filter(|minutes| *minutes > 0),
    ) else {
        return false;
    };
    let language = |book: &Book| letters(book.language.as_deref().unwrap_or_default());
    let (narrators, authors) = (letters_of(&a.narrators), letters_of(&b.authors));
    if (one - other).abs() > 1
        || language(a) != language(b)
        || !letters_of(&a.authors)
            .iter()
            .any(|author| authors.contains(author))
        || narrators.is_empty()
        || narrators != letters_of(&b.narrators)
        || digits(&a.title) != digits(&b.title)
    {
        return false;
    }
    let place = same_place(a, b);
    if letters(&a.title) == letters(&b.title) {
        return place != Some(false);
    }
    place == Some(true) && a.released.is_some() && a.released == b.released
}

/// Leaves one of each recording, which is the one in the library where there is one.
pub fn without_doubles(books: Vec<Book>, owned: &[Owned]) -> Vec<Book> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (place, book) in books.iter().enumerate() {
        match groups
            .iter_mut()
            .find(|group| is_same_recording(&books[group[0]], book))
        {
            Some(group) => group.push(place),
            None => groups.push(vec![place]),
        }
    }
    let mut kept: Vec<usize> = Vec::new();
    for group in groups {
        let by_number: Vec<usize> = group
            .iter()
            .copied()
            .filter(|place| {
                owned
                    .iter()
                    .any(|known| known.asins.contains(&books[*place].asin.to_uppercase()))
            })
            .collect();
        if by_number.is_empty() {
            let known = group.iter().copied().find(|place| {
                owned
                    .iter()
                    .any(|known| known.is_listing_of(&books[*place]))
            });
            kept.push(known.unwrap_or(group[0]));
        } else {
            kept.extend(by_number);
        }
    }
    books
        .into_iter()
        .enumerate()
        .filter(|(place, _)| kept.contains(place))
        .map(|(_, book)| book)
        .collect()
}

/// The books in a language, each once.
pub async fn clean(app: &App, mut books: Vec<Book>, wanted: Option<&str>) -> Result<Vec<Book>> {
    if let Some(wanted) = wanted.and_then(language) {
        books.retain(|book| book.language.as_deref().and_then(language).as_ref() == Some(&wanted));
    }
    Ok(without_doubles(books, &owned(app).await?))
}
