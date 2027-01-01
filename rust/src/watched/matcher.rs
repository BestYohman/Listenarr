//! Which book of the library is in a folder, and which one of Audible's.

use crate::{
    App,
    catalog::{self, Book, audible},
    error::Result,
    import::audio::{self, Media},
    library::{self, Book as Own},
    matching::{self, Evidence, Facts, Reference},
};

use super::{
    folder::BookFolder,
    names::{Known, Reading, is_exactly, letters, readings},
};

/// So much shorter or longer than the book can the files be.
const SHORTEST: f64 = 0.8;
const LONGEST: f64 = 1.25;
/// Two recordings that are this close in length cannot be told apart by it.
const SAME_LENGTH: f64 = 0.02;
const MOST_GUESSES: usize = 4;

/// A book to compare with, wherever it comes from.
struct Candidate<'a> {
    title: &'a str,
    subtitle: Option<&'a str>,
    authors: Vec<String>,
    narrators: Vec<String>,
    series: Vec<(String, String)>,
    asin: Option<&'a str>,
    language: Option<&'a str>,
}

impl Candidate<'_> {
    fn fits(&self, name: &str) -> bool {
        let start = letters(self.title.split(':').next().unwrap_or_default());
        if start.is_empty() || !letters(name).contains(&start) {
            return false;
        }
        let number = self
            .series
            .iter()
            .map(|(_, number)| number.as_str())
            .find(|number| !number.is_empty());
        if is_exactly(
            name,
            &Known {
                title: self.title,
                subtitle: self.subtitle,
                authors: &self.authors,
                number,
            },
        ) {
            return true;
        }
        let reference = Reference::new(&Facts {
            title: self.title,
            subtitle: self.subtitle,
            authors: &self.authors,
            narrators: &self.narrators,
            series: self.series.clone(),
            asin: self.asin,
            language: self.language,
            ..Facts::default()
        });
        matching::judge(
            &reference,
            &Evidence {
                name,
                ..Evidence::default()
            },
        )
        .is_right()
    }
}

fn of_library(book: &Own) -> Candidate<'_> {
    let own = (
        book.series.clone().unwrap_or_default(),
        book.series_number.clone().unwrap_or_default(),
    );
    let all = book.memberships.iter().map(|series| {
        (
            series.name.clone().unwrap_or_default(),
            series.number.clone().unwrap_or_default(),
        )
    });
    Candidate {
        title: book.title(),
        subtitle: None,
        authors: book.authors.clone().unwrap_or_default(),
        narrators: book.narrators.clone().unwrap_or_default(),
        series: std::iter::once(own)
            .chain(all)
            .filter(|(name, _)| !name.is_empty())
            .collect(),
        asin: book.asin.as_deref(),
        language: book.language.as_deref(),
    }
}

fn of_shop(book: &Book) -> Candidate<'_> {
    Candidate {
        title: &book.title,
        subtitle: book.subtitle.as_deref(),
        authors: book
            .authors
            .iter()
            .map(|author| author.name.clone())
            .collect(),
        narrators: book
            .narrators
            .iter()
            .map(|narrator| narrator.name.clone())
            .collect(),
        series: book
            .series
            .iter()
            .map(|series| {
                (
                    series.name.clone(),
                    series.position.clone().unwrap_or_default(),
                )
            })
            .collect(),
        asin: Some(&book.asin),
        language: book.language.as_deref(),
    }
}

/// The names that the tags of a file make: "Author - Title".
fn tagged(tags: Option<&Media>) -> Vec<String> {
    let Some(tags) = tags else { return Vec::new() };
    let Some(author) = tags.author.as_deref() else {
        return Vec::new();
    };
    [&tags.album, &tags.title]
        .into_iter()
        .flatten()
        .map(|title| format!("{author} - {title}"))
        .collect()
}

/// The places of the books that fit a folder. The first of its names that fits any counts.
fn fits(folder: &BookFolder, tags: Option<&Media>, candidates: &[Candidate]) -> Vec<usize> {
    for name in folder.names.iter().cloned().chain(tagged(tags)) {
        let found: Vec<usize> = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| candidate.fits(&name))
            .map(|(place, _)| place)
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

pub fn in_library<'a>(folder: &BookFolder, tags: Option<&Media>, books: &'a [Own]) -> Vec<&'a Own> {
    let candidates: Vec<Candidate> = books.iter().map(of_library).collect();
    fits(folder, tags, &candidates)
        .into_iter()
        .map(|place| &books[place])
        .collect()
}

#[allow(clippy::cast_precision_loss)]
fn share(seconds: Option<f64>, minutes: Option<i64>) -> Option<f64> {
    Some(seconds? / 60.0 / minutes.filter(|minutes| *minutes > 0)? as f64)
}

/// Whether files of this length can be the book. An unknown length can be anything.
pub fn has_length(seconds: Option<f64>, minutes: Option<i64>) -> bool {
    share(seconds, minutes).is_none_or(|share| (SHORTEST..=LONGEST).contains(&share))
}

/// Who wrote what, as far as the tags and names say.
pub fn guesses(folder: &BookFolder, tags: Option<&Media>) -> Vec<Reading> {
    let tags = tagged(tags)
        .first()
        .and_then(|name| readings(name).into_iter().next());
    let all: Vec<Vec<Reading>> = folder.names.iter().map(|name| readings(name)).collect();
    let firsts = all.iter().filter_map(|found| found.first().cloned());
    let others = all.iter().flat_map(|found| found.iter().skip(1).cloned());
    let mut guesses: Vec<Reading> = Vec::new();
    for guess in tags.into_iter().chain(firsts).chain(others) {
        let is_known = guesses.iter().any(|known| {
            known.author.to_lowercase() == guess.author.to_lowercase()
                && known.title.to_lowercase() == guess.title.to_lowercase()
        });
        if !is_known
            && guess.author.chars().any(char::is_alphabetic)
            && guess.title.chars().any(char::is_alphanumeric)
        {
            guesses.push(guess);
        }
    }
    guesses.truncate(MOST_GUESSES);
    guesses
}

/// The tags of the first file, and how long all of them are together. No length when one cannot be read.
pub async fn read_audio(folder: &BookFolder) -> (Option<Media>, Option<f64>) {
    let all = audio::read_all(&folder.audio).await;
    let seconds = all
        .iter()
        .map(|media| media.as_ref().and_then(Media::seconds))
        .sum();
    (all.into_iter().flatten().next(), seconds)
}

#[derive(Debug)]
pub enum Answer {
    Book(Box<Book>),
    /// Nothing sure. Somebody has to choose.
    Unsure(String),
    /// Audible did not answer.
    Later(String),
}

fn same_reader(a: &Book, b: &Book) -> bool {
    let has = |book: &Book, name: &str| {
        book.narrators
            .iter()
            .any(|narrator| narrator.name.eq_ignore_ascii_case(name))
    };
    a.narrators.is_empty() && b.narrators.is_empty()
        || a.narrators.iter().any(|narrator| has(b, &narrator.name))
}

/// The recording whose length is the closest, when it is clear which one that is.
fn pick(books: Vec<Book>, seconds: Option<f64>, tags: Option<&Media>) -> Option<Book> {
    let off = |book: &Book| share(seconds, book.minutes).map_or(1.0, |share| (share - 1.0).abs());
    let best = books
        .iter()
        .min_by(|a, b| off(a).total_cmp(&off(b)))?
        .clone();
    let likely: Vec<&Book> = books
        .iter()
        .filter(|book| off(book) - off(&best) <= SAME_LENGTH)
        .collect();
    if likely.iter().all(|book| same_reader(book, &best)) {
        return Some(best);
    }
    let reader = tags?.narrator.as_deref()?.to_lowercase();
    let read: Vec<&&Book> = likely
        .iter()
        .filter(|book| {
            book.narrators
                .iter()
                .any(|narrator| reader.contains(&narrator.name.to_lowercase()))
        })
        .collect();
    let first = read.first()?;
    read.iter()
        .all(|book| same_reader(book, first))
        .then(|| (**first).clone())
}

/// Looks a folder up at Audible. Only a book that fits its name and its length is taken.
pub async fn at_audible(
    app: &App,
    folder: &BookFolder,
    tags: Option<&Media>,
    seconds: Option<f64>,
) -> Result<Answer> {
    let settings = crate::settings::Settings::load(&app.db).await?;
    let region = audible::region(&settings.default_search_region);
    let language = catalog::language(&settings.default_search_language);
    if let Some(asin) = tags
        .and_then(|tags| tags.asin.as_deref())
        .and_then(catalog::asin)
        && let Ok(Some((book, _))) = catalog::by_asin(app, &asin, &region).await
        && !fits(folder, tags, &[of_shop(&book)]).is_empty()
        && has_length(seconds, book.minutes)
    {
        return Ok(Answer::Book(Box::new(book)));
    }
    let mut has_other_length = false;
    for guess in guesses(folder, tags) {
        let short = guess
            .title
            .split([':', '(', '['])
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned();
        let short = if short.is_empty() {
            guess.title.clone()
        } else {
            short
        };
        let mut tries = vec![(guess.title.clone(), language.clone()), (short, None)];
        tries.dedup();
        for (title, language) in tries {
            let fields = [("title", title.as_str()), ("author", guess.author.as_str())];
            let mut found =
                match audible::search(&app.catalog, &fields, "Relevance", 1, 25, &region).await {
                    Ok((found, _)) => found,
                    Err(error) => {
                        return Ok(Answer::Later(format!(
                            "{} Listenarr will try again in 30 minutes.",
                            error.message()
                        )));
                    }
                };
            if let Some(language) = &language {
                found.retain(|book| {
                    book.language
                        .as_deref()
                        .and_then(catalog::language)
                        .is_none_or(|known| known == *language)
                });
            }
            found.retain(|book| !book.is_podcast());
            let fitting: Vec<Book> =
                fits(folder, tags, &found.iter().map(of_shop).collect::<Vec<_>>())
                    .into_iter()
                    .map(|place| found[place].clone())
                    .collect();
            let of_length: Vec<Book> = fitting
                .iter()
                .filter(|book| has_length(seconds, book.minutes))
                .cloned()
                .collect();
            has_other_length |= !fitting.is_empty() && of_length.is_empty();
            if !of_length.is_empty() {
                return Ok(pick(of_length, seconds, tags).map_or_else(
                    || Answer::Unsure("Audible has more than one recording of this book. Choose the right one.".into()),
                    |book| Answer::Book(Box::new(book)),
                ));
            }
        }
    }
    Ok(Answer::Unsure(
        if has_other_length {
            "The book was found, but its length is very different from these files. Some may be missing. Choose the book if it is right."
        } else {
            "No sure match on Audible. Choose the book."
        }
        .into(),
    ))
}

/// Books that are monitored and have no files.
pub async fn missing(app: &App) -> Result<Vec<Own>> {
    Ok(library::all(&app.db)
        .await?
        .into_iter()
        .filter(|book| book.wanted && book.file_count == 0)
        .collect())
}
