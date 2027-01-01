//! Putting a book into the library, and reading its details again.

use std::path::PathBuf;

use serde::Deserialize;
use sha1::{Digest, Sha1};

use super::{Book, by_asin};
use crate::{
    App, Shared, dates,
    edit::{self, Change, SeriesChange},
    error::{Error, Result},
    folders,
    history::{self, Event},
    images, library, naming, notify, paths, profiles,
    search::automatic,
    settings::Settings,
};

/// What is known about a book that is to be added. The names are the ones of `AudibleBookMetadata`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Metadata {
    pub asin: Option<String>,
    pub region: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub authors: Option<Vec<String>>,
    pub author: Option<String>,
    pub author_asins: Option<Vec<String>>,
    pub image_url: Option<String>,
    pub publish_year: Option<String>,
    pub published_date: Option<String>,
    pub series: Option<String>,
    pub series_number: Option<String>,
    pub series_asin: Option<String>,
    pub series_memberships: Option<Vec<SeriesChange>>,
    pub description: Option<String>,
    pub genres: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub narrators: Option<Vec<String>>,
    pub narrator: Option<String>,
    pub isbn: Option<Vec<String>>,
    pub open_library_id: Option<String>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub runtime: Option<i64>,
    pub edition: Option<String>,
    pub version: Option<String>,
    pub explicit: bool,
    pub abridged: bool,
}

/// The first four digits in a row.
fn year(text: &str) -> Option<String> {
    let mut digits = String::new();
    for letter in text.chars() {
        if letter.is_ascii_digit() {
            digits.push(letter);
            if digits.len() == 4 {
                return Some(digits);
            }
        } else {
            digits.clear();
        }
    }
    None
}

impl From<&Book> for Metadata {
    fn from(book: &Book) -> Self {
        let released = book.released.clone().or_else(|| book.publish_date.clone());
        let is_abridged = book.format.as_deref().is_some_and(|format| {
            let format = format.to_lowercase();
            format.contains("abridged") && !format.contains("unabridged")
        });
        Self {
            asin: Some(book.asin.clone()).filter(|asin| !asin.is_empty()),
            region: book.region.clone(),
            title: Some(book.title.clone()),
            subtitle: book.subtitle.clone(),
            authors: Some(
                book.authors
                    .iter()
                    .map(|author| author.name.clone())
                    .collect(),
            ),
            author_asins: Some(
                book.authors
                    .iter()
                    .filter_map(|author| author.asin.clone())
                    .collect(),
            ),
            image_url: book.image.clone(),
            publish_year: released.as_deref().and_then(year),
            published_date: released
                .as_deref()
                .and_then(|date| date.get(..10))
                .filter(|date| date.matches('-').count() == 2)
                .map(str::to_owned),
            series_memberships: Some(
                book.series
                    .iter()
                    .enumerate()
                    .map(|(place, series)| SeriesChange {
                        series_name: series.name.clone(),
                        series_number: series.position.clone(),
                        series_asin: series.asin.clone(),
                        is_primary: place == 0,
                    })
                    .collect(),
            ),
            description: book.description.clone(),
            genres: Some(book.genres.iter().map(|genre| genre.name.clone()).collect()),
            narrators: Some(
                book.narrators
                    .iter()
                    .map(|narrator| narrator.name.clone())
                    .collect(),
            ),
            isbn: Some(book.isbn.iter().cloned().collect()),
            publisher: book.publisher.clone(),
            language: book.language.clone(),
            runtime: book.minutes.filter(|minutes| *minutes > 0),
            explicit: book.explicit.unwrap_or(false),
            abridged: is_abridged,
            ..Self::default()
        }
    }
}

fn clean(words: Option<&Vec<String>>, one: Option<&String>) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for word in words
        .into_iter()
        .flatten()
        .map(|word| word.trim())
        .filter(|word| !word.is_empty())
    {
        if !clean
            .iter()
            .any(|known| known.to_lowercase() == word.to_lowercase())
        {
            clean.push(word.to_owned());
        }
    }
    if clean.is_empty() {
        one.map(|one| one.trim().to_owned())
            .filter(|one| !one.is_empty())
            .into_iter()
            .collect()
    } else {
        clean
    }
}

impl Metadata {
    /// Only the people who wrote it, without "translator" and the like behind their names.
    fn people(&self) -> Vec<String> {
        naming::plain_authors(&clean(self.authors.as_ref(), self.author.as_ref()))
    }

    fn readers(&self) -> Vec<String> {
        clean(self.narrators.as_ref(), self.narrator.as_ref())
    }

    fn all_series(&self) -> Vec<SeriesChange> {
        let series = edit::clean_series(self.series_memberships.as_deref().unwrap_or_default());
        if !series.is_empty() {
            return series;
        }
        let own = SeriesChange {
            series_name: self.series.clone().unwrap_or_default(),
            series_number: self.series_number.clone(),
            series_asin: self.series_asin.clone(),
            is_primary: true,
        };
        edit::clean_series(&[own])
    }

    fn names(&self) -> naming::Names {
        let text = |text: &Option<String>| text.clone().unwrap_or_default();
        let series = self.all_series();
        let main = series.iter().find(|series| series.is_primary);
        naming::Names {
            author: naming::first_author(&self.people()),
            title: text(&self.title),
            subtitle: text(&self.subtitle),
            edition: text(&self.edition),
            series: main
                .map(|series| series.series_name.clone())
                .unwrap_or_default(),
            series_number: main
                .and_then(|series| series.series_number.clone())
                .unwrap_or_default(),
            narrator: self.readers().join(", "),
            publisher: text(&self.publisher),
            language: text(&self.language),
            asin: text(&self.asin),
            year: text(&self.publish_year),
            ..naming::Names::default()
        }
    }

    /// Everything that it knows. What it does not know stays as it is.
    fn change(&self) -> Change {
        let text = |text: &Option<String>| text.clone().filter(|text| !text.trim().is_empty());
        let words = |words: Vec<String>| Some(words).filter(|words| !words.is_empty());
        Change {
            title: text(&self.title),
            subtitle: text(&self.subtitle),
            authors: words(self.people()),
            publish_year: text(&self.publish_year),
            published_date: text(&self.published_date),
            description: text(&self.description),
            genres: words(clean(self.genres.as_ref(), None)),
            tags: words(clean(self.tags.as_ref(), None)),
            narrators: words(self.readers()),
            isbn: words(clean(self.isbn.as_ref(), None)),
            asin: text(&self.asin),
            open_library_id: text(&self.open_library_id),
            publisher: text(&self.publisher),
            language: text(&self.language),
            runtime: self.runtime.filter(|minutes| *minutes > 0),
            edition: text(&self.edition),
            version: text(&self.version),
            series_memberships: Some(self.all_series()).filter(|series| !series.is_empty()),
            ..Change::default()
        }
    }
}

/// How a book is added. The names are the ones of the C# version's address.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Request {
    pub metadata: Metadata,
    pub monitored: bool,
    pub quality_profile_id: Option<i64>,
    pub auto_search: bool,
    pub destination_path: Option<String>,
    pub destination_root: Option<String>,
    /// Its files are in that folder already.
    pub files_stay_in_place: bool,
    #[serde(skip)]
    pub source: &'static str,
    #[serde(skip)]
    pub message: Option<String>,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            metadata: Metadata::default(),
            monitored: true,
            quality_profile_id: None,
            auto_search: false,
            destination_path: None,
            destination_root: None,
            files_stay_in_place: false,
            source: "AddNew",
            message: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    New(i64),
    Known(i64),
}

/// The book in the library with one of these numbers.
pub async fn known(app: &App, asin: Option<&str>, isbns: &[String]) -> Result<Option<i64>> {
    let numbers = asin
        .into_iter()
        .map(|asin| ("Asin", asin))
        .chain(isbns.iter().map(|isbn| ("Isbn", isbn.as_str())));
    for (kind, number) in numbers {
        let Some(number) = library::normalize(kind, number) else {
            continue;
        };
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT Id FROM Audiobooks AS a WHERE (?1 = 'Asin' AND upper(trim(Asin)) = ?2)
                OR (?1 = 'Isbn' AND replace(coalesce(Isbn, ''), '-', '') LIKE '%\"' || ?2 || '\"%')
                OR EXISTS (SELECT 1 FROM AudiobookExternalIdentifiers AS i WHERE i.AudiobookId = a.Id AND i.Type = ?1 AND i.ValueNormalized = ?2)
             ORDER BY Id LIMIT 1",
        )
        .bind(kind)
        .bind(number)
        .fetch_optional(&app.db)
        .await?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The folder that a book will get.
pub async fn destination(
    app: &App,
    metadata: &Metadata,
    path: Option<&str>,
    root: Option<&str>,
) -> Result<PathBuf> {
    let filled = |text: Option<&str>| {
        text.map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let roots = folders::all(&app.db).await?;
    if roots.is_empty() {
        return Err(Error::bad(
            "There is no library folder yet. Add one in Settings, Root Folders.",
        ));
    }
    let root = match filled(root) {
        Some(typed) => {
            let typed = paths::typed_folder(&typed).map_err(Error::bad)?;
            Some(
                roots
                    .iter()
                    .find(|root| paths::is_same(root.folder(), &typed))
                    .ok_or_else(|| {
                        Error::bad("DestinationRoot must be one of your library folders.")
                    })?,
            )
        }
        None => None,
    };
    if let Some(typed) = filled(path) {
        let folder = paths::typed_folder(&typed).map_err(Error::bad)?;
        let owner = root.or_else(|| folders::of(&roots, &folder));
        if owner.is_none_or(|owner| {
            !paths::is_in(&folder, owner.folder()) || paths::is_same(&folder, owner.folder())
        }) {
            return Err(Error::bad(
                "The folder must be inside one of your library folders.",
            ));
        }
        return Ok(folder);
    }
    let settings = Settings::load(&app.db).await?;
    let root = root
        .or_else(|| roots.iter().find(|root| root.is_default))
        .unwrap_or(&roots[0]);
    Ok(root
        .folder()
        .join(naming::folder(&settings, &metadata.names())))
}

pub async fn add(app: &Shared, request: &Request) -> Result<Added> {
    let metadata = &request.metadata;
    let title = metadata
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .ok_or_else(|| Error::bad("The book needs a title."))?;
    if metadata
        .asin
        .as_deref()
        .is_some_and(|asin| !asin.trim().is_empty() && library::normalize("Asin", asin).is_none())
    {
        return Err(Error::bad("An ASIN has 10 letters or digits."));
    }
    let isbns = clean(metadata.isbn.as_ref(), None);
    if let Some(known) = known(app, metadata.asin.as_deref(), &isbns).await? {
        return Ok(Added::Known(known));
    }
    let profile = match request.quality_profile_id {
        Some(id) => edit::profile(app, id).await?,
        None => profiles::default_id(&app.db).await?.ok_or_else(|| {
            Error::bad("There is no quality profile. Make one in Settings, Quality Profiles.")
        })?,
    };
    let folder = destination(
        app,
        metadata,
        request.destination_path.as_deref(),
        request.destination_root.as_deref(),
    )
    .await?;
    if !request.files_stay_in_place
        && let Some(other) = edit::taken_by(app, 0, &folder).await?
    {
        return Err(Error::conflict(format!(
            "\"{other}\" has the folder {} already.",
            folder.display()
        )));
    }
    // Two requests at once must not both add it.
    let _turn = app.files_turn.lock().await;
    if let Some(known) = self::known(app, metadata.asin.as_deref(), &isbns).await? {
        return Ok(Added::Known(known));
    }
    let mut db = app.db.begin().await?;
    let id = sqlx::query(
        "INSERT INTO Audiobooks (Title, Authors, Explicit, Abridged, Monitored, QualityProfileId, BasePath, AuthorAsins, ImageUrl, Added)
         VALUES (?, '[]', ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(title)
    .bind(metadata.explicit)
    .bind(metadata.abridged)
    .bind(request.monitored)
    .bind(profile)
    .bind(folder.to_string_lossy())
    .bind(serde_json::to_string(&clean(metadata.author_asins.as_ref(), None))?)
    .bind(metadata.image_url.as_deref().filter(|image| image.starts_with("http")))
    .bind(dates::now())
    .execute(&mut *db)
    .await?
    .last_insert_rowid();
    edit::write_change(
        &mut db,
        id,
        &metadata.change(),
        metadata.region.as_deref().unwrap_or("us"),
    )
    .await?;
    let message = request
        .message
        .clone()
        .unwrap_or_else(|| format!("Audiobook '{title}' added to library from Add New page"));
    let event = Event {
        book: Some(id),
        book_title: Some(title.to_owned()),
        event: "Added",
        message: Some(message),
        source: request.source,
        ..Event::default()
    };
    history::add(&mut db, &event).await?;
    db.commit().await?;
    drop(_turn);
    app.changed();
    tracing::info!("Added \"{title}\"");
    let (app, image, asin, title) = (
        app.clone(),
        metadata.image_url.clone(),
        metadata.asin.clone(),
        title.to_owned(),
    );
    let is_searched = request.auto_search;
    let more = async move {
        if let Some(image) = image {
            set_cover(&app, id, asin.as_deref().unwrap_or(&image), &image).await;
        }
        match crate::downloads::news(&app, Some(id), &title, String::new()).await {
            Ok(news) => notify::tell(&app, "book-added", news),
            Err(error) => tracing::warn!("Nobody was told about a new book: {}", error.message()),
        }
        if is_searched {
            match automatic::now(&app, id).await {
                Ok(outcome) => tracing::info!("{title}: {}", outcome.text()),
                Err(error) => tracing::warn!("{title}: {}", error.message()),
            }
        }
    };
    if cfg!(test) {
        more.await;
    } else {
        tokio::spawn(more);
    }
    Ok(Added::New(id))
}

/// Keeps the picture here, so that it is there without the internet too.
async fn set_cover(app: &Shared, id: i64, key: &str, address: &str) {
    if !address.starts_with("http") {
        return;
    }
    let key = if library::normalize("Asin", key).is_some() {
        key.trim().to_uppercase()
    } else {
        format!("img-{}", &format!("{:x}", Sha1::digest(key))[..16])
    };
    match images::keep(app, "library", &key, address).await {
        Ok(place) => {
            let result = sqlx::query("UPDATE Audiobooks SET ImageUrl = ? WHERE Id = ?")
                .bind(place)
                .bind(id)
                .execute(&app.db)
                .await;
            if let Err(error) = result {
                tracing::warn!("A cover was not written down: {error}");
            }
            app.changed();
        }
        Err(error) => tracing::warn!("A cover could not be kept: {}", error.message()),
    }
}

/// Asks the shops again about a book of the library, and takes over what they say.
pub async fn refresh(app: &Shared, id: i64) -> Result<(Book, &'static str)> {
    let book = library::details(&app.db, id)
        .await?
        .ok_or_else(|| Error::not_found("Audiobook not found"))?;
    let asins = book
        .identifiers
        .iter()
        .filter(|number| number.kind == "Asin");
    let mut problem = None;
    let mut found = None;
    let mut tries = 0;
    'all: for number in asins {
        let regions: Vec<&str> = number
            .region
            .as_deref()
            .map_or_else(|| vec!["us", "uk"], |region| vec![region]);
        for region in regions {
            tries += 1;
            match by_asin(app, &number.normalized, region).await {
                Ok(Some(answer)) => {
                    found = Some(answer);
                    break 'all;
                }
                Ok(None) => {}
                Err(error) => problem = Some(error),
            }
            if tries == 8 {
                break 'all;
            }
        }
    }
    let Some((fresh, source)) = found else {
        return Err(problem.unwrap_or_else(|| {
            if tries == 0 { Error::bad("This book has no ASIN, so nobody can be asked about it. Give it one with Edit.") } else { Error::not_found("No shop knows this book by its ASIN.") }
        }));
    };
    let metadata = Metadata::from(&fresh);
    let mut change = metadata.change();
    // Which of its series counts first stays as it is.
    if let (Some(series), Some(main)) = (
        &mut change.series_memberships,
        book.series.iter().find(|series| series.is_primary),
    ) {
        let is_main = |item: &SeriesChange| {
            (main.asin.is_some() && item.series_asin == main.asin)
                || main
                    .name
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&item.series_name))
        };
        if series.iter().any(is_main) {
            for item in series.iter_mut() {
                item.is_primary = is_main(item);
            }
        }
    }
    let mut db = app.db.begin().await?;
    edit::write_change(
        &mut db,
        id,
        &change,
        metadata.region.as_deref().unwrap_or("us"),
    )
    .await?;
    db.commit().await?;
    if let Some(image) = &fresh.image
        && !images::is_there(app, &book.text("ImageUrl").unwrap_or_default()).await
    {
        set_cover(app, id, &fresh.asin, image).await;
    }
    app.changed();
    Ok((fresh, source))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_year() {
        for (text, expected) in [
            ("2020-05-04", Some("2020")),
            ("04.05.2020", Some("2020")),
            ("20-5", None),
            ("", None),
        ] {
            assert_eq!(year(text).as_deref(), expected, "{text}");
        }
    }
}
