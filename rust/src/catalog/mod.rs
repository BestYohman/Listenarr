//! What the shops say about books: Audible first, and Audnexus when it has no answer.

pub mod add;
pub mod answers;
pub mod audible;
pub mod audnexus;
pub mod booklist;
pub mod follow;
pub mod shelf;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    App,
    db::get,
    error::{Error, Result},
    http, library,
    settings::Settings,
    text::sort_key,
};

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Person {
    pub asin: Option<String>,
    pub name: String,
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Genre {
    pub asin: Option<String>,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
}

#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InSeries {
    pub asin: Option<String>,
    pub name: String,
    pub position: Option<String>,
}

/// A book in a shop. The names are the ones of the C# version's answers.
#[serde_with::skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Book {
    pub asin: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub authors: Vec<Person>,
    pub narrators: Vec<Person>,
    pub publisher: Option<String>,
    pub publish_date: Option<String>,
    pub description: Option<String>,
    #[serde(rename = "imageUrl")]
    pub image: Option<String>,
    #[serde(rename = "lengthMinutes")]
    pub minutes: Option<i64>,
    pub language: Option<String>,
    pub genres: Vec<Genre>,
    pub series: Vec<InSeries>,
    pub explicit: Option<bool>,
    #[serde(rename = "releaseDate")]
    pub released: Option<String>,
    pub isbn: Option<String>,
    pub region: Option<String>,
    #[serde(rename = "bookFormat")]
    pub format: Option<String>,
    pub content_type: Option<String>,
    pub content_delivery_type: Option<String>,
    pub episode_type: Option<String>,
    pub sku: Option<String>,
}

impl Book {
    pub fn link(&self) -> String {
        format!(
            "https://www.{}/pd/{}",
            audible::shop(self.region.as_deref().unwrap_or("us")),
            self.asin
        )
    }

    pub fn author(&self) -> String {
        self.authors
            .iter()
            .map(|author| author.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn is_podcast(&self) -> bool {
        let is = |text: &Option<String>, words: &[&str]| {
            text.as_deref().is_some_and(|text| {
                words
                    .iter()
                    .any(|word| text.trim().eq_ignore_ascii_case(word))
            })
        };
        if is(&self.content_type, &["Book", "Product"])
            || is(
                &self.content_delivery_type,
                &["SinglePartBook", "MultiPartBook", "BookSeries"],
            )
        {
            return false;
        }
        let says = |text: &Option<String>| {
            text.as_deref()
                .is_some_and(|text| text.to_lowercase().contains("podcast"))
        };
        says(&self.content_type)
            || says(&self.content_delivery_type)
            || says(&self.format)
            || self.episode_type.is_some()
            || self
                .sku
                .as_deref()
                .is_some_and(|sku| sku.to_uppercase().starts_with("PC_"))
            || self
                .genres
                .iter()
                .any(|genre| genre.name.to_lowercase().contains("podcast"))
    }
}

/// Where the shops are, and whether they asked to be left alone.
#[derive(Default)]
pub struct Catalog {
    /// Other addresses, for the tests.
    pub audible: Option<String>,
    pub audnexus: Option<String>,
    rest: Mutex<Option<Instant>>,
}

impl Catalog {
    fn rest_for(&self, time: Duration) {
        *self.rest.lock().unwrap() = Some(Instant::now() + time.min(Duration::from_secs(6 * 3600)));
    }

    fn resting(&self) -> Option<Duration> {
        self.rest
            .lock()
            .unwrap()
            .and_then(|until| until.checked_duration_since(Instant::now()))
    }

    /// Asks a shop. Nothing when it does not know the address.
    async fn ask(&self, address: &str) -> Result<Option<Value>> {
        if let Some(left) = self.resting() {
            return Err(Error::bad(format!(
                "The book catalog asked Listenarr to slow down. It is asked again {}.",
                crate::search::in_words(left)
            )));
        }
        let response = http::CLIENT
            .get(address)
            .timeout(Duration::from_secs(25))
            .send()
            .await?;
        let status = response.status();
        if status.as_u16() == 404 {
            return Ok(None);
        }
        if status.as_u16() == 429 {
            self.rest_for(http::retry_after(&response).unwrap_or(Duration::from_secs(600)));
        }
        if !status.is_success() {
            return Err(Error::bad(format!(
                "The book catalog has a problem. {}",
                http::explain_status(status)
            )));
        }
        let bytes = http::read(response, 32 << 20).await?;
        Ok(Some(serde_json::from_slice(&bytes).map_err(|_| {
            Error::bad("The book catalog gave an answer that cannot be read.")
        })?))
    }
}

pub fn string(value: &Value, name: &str) -> Option<String> {
    match value.get(name)? {
        Value::String(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

pub fn array<'a>(value: &'a Value, name: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(name)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// A letter-and-digit number with ten places that Audible could have given.
pub fn asin(text: &str) -> Option<String> {
    let text = text.trim();
    let is_one = text.len() == 10
        && text.chars().all(|letter| letter.is_ascii_alphanumeric())
        && (text.to_uppercase().starts_with("B0")
            || text.starts_with(|letter: char| letter.is_ascii_digit()));
    is_one.then(|| text.to_uppercase())
}

pub async fn region(app: &App, asked: Option<&str>) -> Result<String> {
    let asked = match asked.map(str::trim).filter(|asked| !asked.is_empty()) {
        Some(asked) => asked.to_owned(),
        None => Settings::load(&app.db).await?.default_search_region,
    };
    Ok(audible::region(&asked))
}

/// The word for a language that both sides use. Nothing when every language is fine.
pub fn language(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let code = text.split(['-', '_']).next().unwrap_or_default();
    let word = match code {
        "" | "all" | "any" => return None,
        "en" | "eng" | "english" => "english",
        "es" | "spa" | "spanish" => "spanish",
        "de" | "deu" | "ger" | "german" | "deutsch" => "german",
        "hu" | "hun" | "hungarian" | "magyar" => "hungarian",
        "fr" | "fra" | "fre" | "french" => "french",
        "pl" | "pol" | "polish" => "polish",
        "it" | "ita" | "italian" => "italian",
        "ru" | "rus" | "russian" => "russian",
        other => other,
    };
    Some(word.to_owned())
}

/// The sources that are switched on in the settings, in their order.
async fn sources(app: &App) -> Result<Vec<&'static str>> {
    let rows = sqlx::query("SELECT Name, BaseUrl, IsEnabled FROM ApiConfigurations WHERE Type = 'metadata' ORDER BY Priority, Name").fetch_all(&app.db).await?;
    let mut sources = Vec::new();
    for row in &rows {
        let words = format!(
            "{} {}",
            get::<String>(row, "Name"),
            get::<String>(row, "BaseUrl")
        )
        .to_lowercase();
        let source = if words.contains("audible") {
            "Audible"
        } else if words.contains("audnex") {
            "Audnexus"
        } else {
            continue;
        };
        if get(row, "IsEnabled") {
            sources.push(source);
        }
    }
    Ok(if rows.is_empty() {
        vec!["Audible", "Audnexus"]
    } else {
        sources
    })
}

/// A book by its number, and who knew it.
pub async fn by_asin(app: &App, asin: &str, region: &str) -> Result<Option<(Book, &'static str)>> {
    let mut problem = None;
    for source in sources(app).await? {
        let answer = match source {
            "Audible" => audible::by_asin(&app.catalog, asin, region).await,
            _ => audnexus::by_asin(&app.catalog, asin, region).await,
        };
        match answer {
            Ok(Some(book)) => return Ok(Some((book, source))),
            Ok(None) => {}
            Err(error) => problem = Some(error),
        }
    }
    problem.map_or(Ok(None), Err)
}

/// Books for the words that somebody typed: a number, a title, an author or some of each.
pub async fn search(
    app: &App,
    words: &str,
    region: &str,
    wanted: Option<&str>,
) -> Result<Vec<Book>> {
    let words = words.trim();
    if words.is_empty() {
        return Err(Error::bad("Type a title, an author or an ASIN."));
    }
    if let Some(asin) = asin(words)
        && let Some((book, _)) = by_asin(app, &asin, region).await?
    {
        return Ok(vec![book]);
    }
    let isbn = library::normalize("Isbn", words).filter(|isbn| isbn.len() == 13);
    let mut books = audible::search(
        &app.catalog,
        &[("keywords", isbn.as_deref().unwrap_or(words))],
        "Relevance",
        1,
        50,
        region,
    )
    .await?
    .0;
    if books.is_empty() && isbn.is_none() {
        books = audible::search(&app.catalog, &[("title", words)], "Title", 1, 50, region)
            .await?
            .0;
    }
    if let Some(isbn) = &isbn {
        let is_same = |book: &Book| {
            book.isbn
                .as_deref()
                .and_then(|known| library::normalize("Isbn", known))
                .as_ref()
                == Some(isbn)
        };
        if books.iter().any(is_same) {
            books.retain(is_same);
        }
    }
    if let Some(wanted) = wanted.and_then(language) {
        books.retain(|book| {
            book.language
                .as_deref()
                .is_none_or(|known| language(known).is_none_or(|known| known == wanted))
        });
    }
    books.retain(|book| !book.is_podcast());
    Ok(books)
}

/// One of the library, as far as it says whether a book of a shop is the same.
#[derive(Clone, Debug)]
pub struct Owned {
    pub id: i64,
    pub asins: Vec<String>,
    pub isbns: Vec<String>,
    key: String,
    people: Vec<String>,
    name: String,
}

fn name_key(
    title: &str,
    authors: impl IntoIterator<Item = impl AsRef<str>>,
) -> (String, Vec<String>) {
    let clean = |text: &str| {
        sort_key(text)
            .chars()
            .filter(|letter| letter.is_alphanumeric())
            .collect::<String>()
    };
    let mut people: Vec<String> = authors
        .into_iter()
        .map(|author| clean(author.as_ref()))
        .filter(|author| !author.is_empty())
        .collect();
    people.sort();
    people.dedup();
    (clean(title), people)
}

impl Owned {
    pub fn new(
        id: i64,
        title: Option<&str>,
        authors: &[String],
        asins: Vec<String>,
        isbns: Vec<String>,
    ) -> Self {
        let (name, people) = name_key(title.unwrap_or_default(), authors);
        Self {
            id,
            asins,
            isbns,
            key: format!("{name}::{}", people.join("|")),
            people,
            name,
        }
    }

    fn has_isbn_of(&self, book: &Book) -> bool {
        book.isbn
            .as_deref()
            .and_then(|isbn| library::normalize("Isbn", isbn))
            .is_some_and(|isbn| self.isbns.contains(&isbn))
    }

    /// The same title by one of the same people.
    fn is_listing_of(&self, book: &Book) -> bool {
        let (name, people) = name_key(&book.title, book.authors.iter().map(|author| &author.name));
        self.has_isbn_of(book)
            || (!name.is_empty()
                && name == self.name
                && people.iter().any(|person| self.people.contains(person)))
    }
}

pub async fn owned(app: &App) -> Result<Vec<Owned>> {
    let mut numbers: std::collections::HashMap<i64, (Vec<String>, Vec<String>)> =
        std::collections::HashMap::new();
    for row in sqlx::query("SELECT AudiobookId, Type, ValueNormalized FROM AudiobookExternalIdentifiers WHERE Type IN ('Asin', 'Isbn')").fetch_all(&app.db).await? {
        let (asins, isbns) = numbers.entry(get(&row, "AudiobookId")).or_default();
        if get::<String>(&row, "Type") == "Asin" { asins } else { isbns }.push(get(&row, "ValueNormalized"));
    }
    let rows = sqlx::query("SELECT Id, Title, Authors, Asin, Isbn FROM Audiobooks")
        .fetch_all(&app.db)
        .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let id = get(row, "Id");
            let (mut asins, mut isbns) = numbers.remove(&id).unwrap_or_default();
            asins.extend(
                get::<Option<String>>(row, "Asin")
                    .and_then(|asin| library::normalize("Asin", &asin)),
            );
            isbns.extend(
                crate::db::list(get(row, "Isbn"))
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|isbn| library::normalize("Isbn", isbn)),
            );
            Owned::new(
                id,
                get::<Option<String>>(row, "Title").as_deref(),
                &crate::db::list(get(row, "Authors")).unwrap_or_default(),
                asins,
                isbns,
            )
        })
        .collect())
}

/// The book of the library that this is, by its numbers first.
pub fn find_owned<'a>(owned: &'a [Owned], book: &Book) -> Option<&'a Owned> {
    let asin = book.asin.to_uppercase();
    let (name, people) = name_key(&book.title, book.authors.iter().map(|author| &author.name));
    let key = format!("{name}::{}", people.join("|"));
    owned
        .iter()
        .find(|known| !asin.is_empty() && known.asins.contains(&asin))
        .or_else(|| owned.iter().find(|known| known.has_isbn_of(book)))
        .or_else(|| {
            owned
                .iter()
                .find(|known| !name.is_empty() && known.key == key)
        })
}

#[cfg(test)]
mod tests;
